use crate::{Auth, Command, Event, FileAction, Mode, Profile, RemoteEntry, Worker};
use libloading::Library;
use std::ffi::{CStr, CString, c_char, c_int, c_long, c_void};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::ptr::{null_mut, slice_from_raw_parts_mut};
use std::sync::OnceLock;
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;
use zeroize::Zeroizing;

type Raw = *mut c_void;

#[repr(C)]
struct OptionInfo {
    name: *const c_char,
    id: c_int,
    kind: c_int,
    flags: u32,
}

macro_rules! curl_api {
    ($($name:ident: $symbol:literal => $signature:ty),+ $(,)?) => {
        struct Api { _library: Library, $($name: $signature),+ }
        impl Api {
            fn load() -> Result<Self, String> {
                #[cfg(windows)]
                let library = {
                    let path = std::env::current_exe().map_err(|_| "无法确定程序目录。")?.with_file_name("libcurl-4.dll");
                    unsafe { libloading::os::windows::Library::load_with_flags(path, 0x100 | 0x800) }.map(Library::from)
                };
                #[cfg(target_os = "android")]
                let library = unsafe { Library::new("libcurl.so") };
                #[cfg(all(not(windows), not(target_os = "android")))]
                let library = unsafe { Library::new("libcurl.so.4") };
                let library = library.map_err(|_| "无法加载 FTP/FTPS 运行库。")?;
                $(let $name = *unsafe { library.get::<$signature>(concat!($symbol, "\0").as_bytes()) }
                    .map_err(|_| format!("FTP 库缺少接口 {}。", $symbol))?;)+
                Ok(Self { _library: library, $($name),+ })
            }
        }
    };
}

curl_api! {
    global_init: "curl_global_init" => unsafe extern "C" fn(c_long) -> c_int,
    easy_init: "curl_easy_init" => unsafe extern "C" fn() -> Raw,
    cleanup: "curl_easy_cleanup" => unsafe extern "C" fn(Raw),
    reset: "curl_easy_reset" => unsafe extern "C" fn(Raw),
    option: "curl_easy_option_by_name" => unsafe extern "C" fn(*const c_char) -> *const OptionInfo,
    set: "curl_easy_setopt" => unsafe extern "C" fn(Raw, c_int, ...) -> c_int,
    perform: "curl_easy_perform" => unsafe extern "C" fn(Raw) -> c_int,
    list_append: "curl_slist_append" => unsafe extern "C" fn(Raw, *const c_char) -> Raw,
    list_free: "curl_slist_free_all" => unsafe extern "C" fn(Raw),
}

struct Session<'a> {
    api: &'static Api,
    raw: Raw,
    worker: &'a Worker,
    profile: Profile,
    mode: Mode,
    secret: Zeroizing<Vec<u8>>,
    ca: Option<PathBuf>,
}

impl Drop for Session<'_> {
    fn drop(&mut self) {
        unsafe {
            (self.api.cleanup)(self.raw);
        }
    }
}

pub(crate) fn run(
    worker: &Worker,
    profile: Profile,
    auth: Auth,
    mode: Mode,
    ca: Option<PathBuf>,
) -> Result<(), String> {
    static API: OnceLock<Result<Api, String>> = OnceLock::new();
    let api = API
        .get_or_init(|| {
            let api = Api::load()?;
            check(unsafe { (api.global_init)(3) }, "初始化 FTP 运行库")?;
            Ok(api)
        })
        .as_ref()
        .map_err(Clone::clone)?;
    let Auth::Password(mut secret) = auth else {
        return Err("FTP 与 FTPS 使用密码认证。".into());
    };
    if secret.contains(&0) {
        return Err("FTP 密码包含无效字符。".into());
    }
    secret.push(0);
    let raw = unsafe { (api.easy_init)() };
    if raw.is_null() {
        return Err("无法创建 FTP 会话。".into());
    }
    let session = Session {
        api,
        raw,
        worker,
        profile,
        mode,
        secret,
        ca,
    };
    session.request(
        ".",
        true,
        &mut Transfer::new(worker),
        Some(c"MLSD"),
        &[],
        false,
    )?;
    worker.send(Event::FilesReady {
        endpoint: session.profile.endpoint(),
    });
    while !worker.stopped() {
        match worker.inbound.recv_timeout(Duration::from_millis(150)) {
            Ok(Command::File(action)) => {
                let result = session.action(action);
                let (message, failed) =
                    result.map_or_else(|message| (message, true), |_| ("操作完成".into(), false));
                worker.send(Event::FileStatus { message, failed });
            }
            Err(RecvTimeoutError::Disconnected) => break,
            _ => {}
        }
    }
    Ok(())
}

fn check(code: c_int, operation: &str) -> Result<(), String> {
    if code == 0 {
        return Ok(());
    }
    let detail = match code {
        7 => "无法连接到服务器",
        35 | 60 | 77 => "TLS 握手或证书验证失败",
        67 => "服务器拒绝认证",
        _ => "服务器或本地 I/O 返回错误",
    };
    Err(format!("{operation}失败（{detail}，curl {code}）。"))
}

impl Session<'_> {
    fn option(&self, name: &CStr) -> Result<c_int, String> {
        let info = unsafe { (self.api.option)(name.as_ptr()) };
        if info.is_null() {
            return Err(format!("FTP 运行库不支持 {}。", name.to_string_lossy()));
        }
        Ok(unsafe { (*info).id })
    }

    fn long(&self, name: &CStr, value: c_long) -> Result<(), String> {
        check(
            unsafe { (self.api.set)(self.raw, self.option(name)?, value) },
            "设置 FTP 会话",
        )
    }

    fn pointer(&self, name: &CStr, value: *const c_void) -> Result<(), String> {
        check(
            unsafe { (self.api.set)(self.raw, self.option(name)?, value) },
            "设置 FTP 会话",
        )
    }

    fn string(&self, name: &CStr, value: &CStr) -> Result<(), String> {
        self.pointer(name, value.as_ptr().cast())
    }

    fn request(
        &self,
        path: &str,
        directory: bool,
        transfer: &mut Transfer<'_>,
        command: Option<&CStr>,
        quote: &[CString],
        metadata_only: bool,
    ) -> Result<(), String> {
        validate(path)?;
        unsafe {
            (self.api.reset)(self.raw);
        }
        let scheme = if matches!(self.mode, Mode::ImplicitFtps) {
            c"ftps"
        } else {
            c"ftp"
        };
        let url = CString::new(format!(
            "{}://{}/{}{}",
            scheme.to_string_lossy(),
            self.profile.endpoint(),
            encode(path),
            if directory && !path.ends_with('/') {
                "/"
            } else {
                ""
            }
        ))
        .unwrap();
        self.string(c"PROTOCOLS_STR", scheme)?;
        self.string(c"URL", &url)?;
        self.string(c"PROXY", c"")?;
        self.string(
            c"USERNAME",
            &CString::new(self.profile.user.as_bytes()).map_err(|_| "无效用户名")?,
        )?;
        self.pointer(c"PASSWORD", self.secret.as_ptr().cast())?;
        self.long(
            c"USE_SSL",
            if matches!(self.mode, Mode::Ftp) { 0 } else { 3 },
        )?;
        self.long(c"FTP_SSL_CCC", 0)?;
        self.long(c"SSL_VERIFYPEER", 1)?;
        self.long(c"SSL_VERIFYHOST", 2)?;
        if let Some(path) = &self.ca {
            let path = path.to_str().ok_or("CA 路径无法转换为 UTF-8。")?;
            self.string(
                c"CAINFO",
                &CString::new(path).map_err(|_| "无效的证书路径")?,
            )?;
        }
        self.long(c"FTP_SKIP_PASV_IP", 1)?;
        self.long(c"FTP_USE_EPSV", 1)?;
        self.long(c"CONNECTTIMEOUT_MS", 8000)?;
        self.long(c"FTP_RESPONSE_TIMEOUT", 10)?;
        self.long(c"LOW_SPEED_LIMIT", 1)?;
        self.long(c"LOW_SPEED_TIME", 15)?;
        self.long(c"NOSIGNAL", 1)?;
        let list = Quote::new(self.api, quote)?;
        let mut error_buffer = [0u8; 256];
        let _reset = Reset {
            api: self.api,
            raw: self.raw,
        };
        self.pointer(c"ERRORBUFFER", error_buffer.as_mut_ptr().cast())?;
        let resource = (transfer as *mut Transfer<'_>).cast();
        self.pointer(c"WRITEDATA", resource)?;
        self.pointer(c"READDATA", resource)?;
        self.pointer(c"XFERINFODATA", resource)?;
        let code = unsafe {
            (self.api.set)(
                self.raw,
                self.option(c"WRITEFUNCTION")?,
                write as unsafe extern "C" fn(_, _, _, _) -> _,
            )
        };
        check(code, "设置 FTP 写入方法")?;
        let code = unsafe {
            (self.api.set)(
                self.raw,
                self.option(c"READFUNCTION")?,
                read as unsafe extern "C" fn(_, _, _, _) -> _,
            )
        };
        check(code, "设置 FTP 读取方法")?;
        let code = unsafe {
            (self.api.set)(
                self.raw,
                self.option(c"XFERINFOFUNCTION")?,
                progress as unsafe extern "C" fn(_, _, _, _, _) -> _,
            )
        };
        check(code, "设置 FTP 进度方法")?;
        self.long(c"NOPROGRESS", 0)?;
        if !list.raw.is_null() {
            self.pointer(c"QUOTE", list.raw)?;
        }
        if let Some(command) = command {
            self.string(c"CUSTOMREQUEST", command)?;
        }
        if metadata_only {
            self.long(c"NOBODY", 1)?;
        }
        if transfer.source.is_some() {
            self.long(c"UPLOAD", 1)?;
            let code = unsafe {
                (self.api.set)(
                    self.raw,
                    self.option(c"INFILESIZE_LARGE")?,
                    transfer.total as i64,
                )
            };
            check(code, "设置上传长度")?;
        }
        let code = unsafe { (self.api.perform)(self.raw) };
        if matches!(code, 35 | 60 | 77) {
            let end = error_buffer
                .iter()
                .position(|b| *b == 0)
                .unwrap_or(error_buffer.len());
            let detail: String = String::from_utf8_lossy(&error_buffer[..end])
                .chars()
                .filter(|c| !c.is_control())
                .collect();
            if !detail.is_empty() {
                return Err(format!("FTPS TLS 连接失败（curl {code}）：{detail}"));
            }
        }
        check(
            code,
            if matches!(self.mode, Mode::Ftp) {
                "FTP 请求"
            } else {
                "FTPS 请求"
            },
        )
    }

    fn action(&self, action: FileAction) -> Result<(), String> {
        match action {
            FileAction::List(path) => {
                let mut transfer = Transfer::new(self.worker);
                self.request(&path, true, &mut transfer, Some(c"MLSD"), &[], false)?;
                let mut entries = Vec::new();
                for line in transfer.data.split(|b| *b == b'\n') {
                    if let Some(entry) = parse_entry(line) {
                        entries.push(entry);
                    }
                    if entries.len() == 64 {
                        self.worker.send(Event::Directory {
                            path: path.clone(),
                            entries: std::mem::take(&mut entries),
                            done: false,
                        });
                    }
                }
                self.worker.send(Event::Directory {
                    path,
                    entries,
                    done: true,
                });
                Ok(())
            }
            FileAction::Mkdir(path) => self.quote(&[("MKD", &path)]),
            FileAction::Rename { source, target } => {
                self.quote(&[("RNFR", &source), ("RNTO", &target)])
            }
            FileAction::Remove { path, directory } => {
                self.quote(&[(if directory { "RMD" } else { "DELE" }, &path)])
            }
            FileAction::Download { remote, local } => self.download(&remote, &local),
            FileAction::Upload { local, remote } => self.upload(&local, &remote),
        }
    }

    fn quote(&self, commands: &[(&str, &str)]) -> Result<(), String> {
        let quote: Result<Vec<_>, _> = commands
            .iter()
            .map(|(command, path)| {
                validate(path)?;
                Ok::<_, String>(CString::new(format!("{command} {path}")).unwrap())
            })
            .collect();
        self.request(
            ".",
            true,
            &mut Transfer::new(self.worker),
            None,
            &quote?,
            true,
        )
    }

    fn download(&self, remote: &str, target: &Path) -> Result<(), String> {
        let filename = target.file_name().ok_or("选择一个本地目标文件。")?;
        let temporary = target.with_file_name(format!(
            ".{}.{}.part",
            filename.to_string_lossy(),
            crate::sftp::unique()
        ));
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(|error| error.to_string())?;
        let mut transfer = Transfer::new(self.worker);
        transfer.target = Some(file);
        let result = self
            .request(remote, false, &mut transfer, None, &[], false)
            .and_then(|_| {
                transfer
                    .target
                    .take()
                    .unwrap()
                    .sync_all()
                    .map_err(|e| e.to_string())?;
                fs::hard_link(&temporary, target)
                    .map_err(|e| format!("无法发布本地文件（{e}）。"))?;
                transfer.finish();
                Ok(())
            });
        drop(transfer);
        let _ = fs::remove_file(temporary);
        result
    }

    fn upload(&self, local: &Path, remote: &str) -> Result<(), String> {
        validate(remote)?;
        let file = File::open(local).map_err(|e| e.to_string())?;
        let meta = file.metadata().map_err(|e| e.to_string())?;
        if !meta.is_file() {
            return Err("只能上传普通文件。".into());
        }
        let temporary = format!("{remote}.{}.part", crate::sftp::unique());
        let mut transfer = Transfer::new(self.worker);
        transfer.total = meta.len();
        transfer.source = Some(file);
        let result = self
            .request(&temporary, false, &mut transfer, None, &[], false)
            .and_then(|_| self.quote(&[("RNFR", &temporary), ("RNTO", remote)]));
        if result.is_ok() {
            transfer.finish();
        } else if !self.worker.stopped() {
            let _ = self.quote(&[("DELE", &temporary)]);
        }
        result
    }
}

struct Quote {
    api: &'static Api,
    raw: Raw,
}

struct Reset {
    api: &'static Api,
    raw: Raw,
}

impl Drop for Reset {
    fn drop(&mut self) {
        unsafe {
            (self.api.reset)(self.raw);
        }
    }
}

impl Quote {
    fn new(api: &'static Api, commands: &[CString]) -> Result<Self, String> {
        let mut quote = Self {
            api,
            raw: null_mut(),
        };
        for command in commands {
            let next = unsafe { (api.list_append)(quote.raw, command.as_ptr()) };
            if next.is_null() {
                return Err("无法建立 FTP 文件操作。".into());
            }
            quote.raw = next;
        }
        Ok(quote)
    }
}

impl Drop for Quote {
    fn drop(&mut self) {
        unsafe {
            (self.api.list_free)(self.raw);
        }
    }
}

struct Transfer<'a> {
    worker: &'a Worker,
    data: Vec<u8>,
    source: Option<File>,
    target: Option<File>,
    last: u64,
    total: u64,
    done: u64,
}

impl<'a> Transfer<'a> {
    fn new(worker: &'a Worker) -> Self {
        Self {
            worker,
            data: Vec::new(),
            source: None,
            target: None,
            last: 0,
            total: 0,
            done: 0,
        }
    }
    fn finish(&self) {
        self.worker.send(Event::Transfer {
            bytes: self.done,
            total: Some(self.total),
            done: true,
        });
    }
}

unsafe extern "C" fn write(ptr: *const u8, size: usize, count: usize, data: Raw) -> usize {
    let length = size.saturating_mul(count);
    if length == 0 || length > isize::MAX as usize {
        return 0;
    }
    let transfer = unsafe { &mut *data.cast::<Transfer<'_>>() };
    let bytes = unsafe { std::slice::from_raw_parts(ptr, length) };
    if let Some(file) = &mut transfer.target {
        if file.write_all(bytes).is_err() {
            return 0;
        }
    } else {
        if transfer.data.len().saturating_add(length) > 16 * 1024 * 1024 {
            return 0;
        }
        transfer.data.extend_from_slice(bytes);
    }
    length
}

unsafe extern "C" fn read(ptr: *mut u8, size: usize, count: usize, data: Raw) -> usize {
    const ABORT: usize = 0x1000_0000;
    let length = size.saturating_mul(count);
    if length == 0 || length > isize::MAX as usize {
        return 0;
    }
    let transfer = unsafe { &mut *data.cast::<Transfer<'_>>() };
    if transfer.worker.stopped() {
        return ABORT;
    }
    let bytes = unsafe { &mut *slice_from_raw_parts_mut(ptr, length) };
    transfer
        .source
        .as_mut()
        .map_or(0, |file| file.read(bytes).unwrap_or(ABORT))
}

unsafe extern "C" fn progress(
    data: Raw,
    d_total: i64,
    d_now: i64,
    u_total: i64,
    u_now: i64,
) -> c_int {
    let transfer = unsafe { &mut *data.cast::<Transfer<'_>>() };
    if transfer.worker.stopped() {
        return 1;
    }
    if transfer.source.is_some() || transfer.target.is_some() {
        transfer.total = d_total.max(u_total).max(transfer.total as i64) as u64;
        transfer.done = d_now.max(u_now) as u64;
        if transfer.done.saturating_sub(transfer.last) >= 256 * 1024 {
            transfer.last = transfer.done;
            transfer.worker.send(Event::Transfer {
                bytes: transfer.done,
                total: (transfer.total > 0).then_some(transfer.total),
                done: false,
            });
        }
    }
    0
}

fn validate(path: &str) -> Result<(), String> {
    if path.is_empty() || path.len() > 4096 || path.chars().any(char::is_control) {
        Err("FTP 路径为空或包含无效字符。".into())
    } else {
        Ok(())
    }
}

fn encode(path: &str) -> String {
    let mut out = String::new();
    for (idx, byte) in path.bytes().enumerate() {
        if byte.is_ascii_alphanumeric()
            || matches!(byte, b'-' | b'_' | b'.' | b'~')
            || (byte == b'/' && idx > 0)
        {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn parse_entry(line: &[u8]) -> Option<RemoteEntry> {
    let split = line.iter().position(|byte| *byte == b' ')?;
    let facts = std::str::from_utf8(&line[..split]).ok()?;
    let name = &line[split + 1..];
    let name = name.strip_suffix(b"\r").unwrap_or(name);
    if name.is_empty() || matches!(name, b"." | b"..") {
        return None;
    }
    let mut kind = "unknown";
    let mut size = None;
    for fact in facts.split(';') {
        if let Some((key, value)) = fact.split_once('=') {
            if key.eq_ignore_ascii_case("type") {
                kind = match value.to_ascii_lowercase().as_str() {
                    "dir" => "directory",
                    "file" => "file",
                    "pdir" | "cdir" => return None,
                    _ => "unknown",
                };
            } else if key.eq_ignore_ascii_case("size") {
                size = value.parse().ok();
            }
        }
    }
    let readable_name = std::str::from_utf8(name).is_ok()
        && !name.iter().any(|b| *b < 32 || *b == 127 || *b == b'/');
    let name = String::from_utf8_lossy(name)
        .chars()
        .map(|c| if c.is_control() { '�' } else { c })
        .collect();
    Some(RemoteEntry {
        name,
        kind,
        size,
        modified: None,
        permissions: None,
        readable_name,
    })
}
