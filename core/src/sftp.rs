use crate::ssh::{Raw, open_library};
use crate::{Command, Event, FileAction, RemoteEntry, Worker};
use libloading::Library;
use std::ffi::{c_int, c_long, c_uint, c_ulong};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;
use std::ptr;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[repr(C)]
#[derive(Default)]
struct Attributes {
    flags: c_ulong,
    filesize: u64,
    uid: c_ulong,
    gid: c_ulong,
    permissions: c_ulong,
    accessed: c_ulong,
    modified: c_ulong,
}

macro_rules! sftp_api {
    ($($name:ident: $suffix:literal => $signature:ty),+ $(,)?) => {
        struct Api { _library: Library, $($name: $signature),+ }
        impl Api {
            fn load() -> Result<Self, String> {
                let library = open_library()?;
                $(let $name = *unsafe { library.get::<$signature>(concat!("libssh2_sftp_", $suffix, "\0").as_bytes()) }
                    .map_err(|_| format!("SSH 库缺少 SFTP 接口 {}。", $suffix))?;)+
                Ok(Self { _library: library, $($name),+ })
            }
        }
    };
}

sftp_api! {
    init: "init" => unsafe extern "C" fn(Raw) -> Raw,
    shutdown: "shutdown" => unsafe extern "C" fn(Raw) -> c_int,
    open: "open_ex" => unsafe extern "C" fn(Raw, *const u8, c_uint, c_ulong, c_long, c_int) -> Raw,
    close: "close_handle" => unsafe extern "C" fn(Raw) -> c_int,
    readdir: "readdir_ex" => unsafe extern "C" fn(Raw, *mut u8, usize, *mut u8, usize, *mut Attributes) -> c_int,
    read: "read" => unsafe extern "C" fn(Raw, *mut u8, usize) -> isize,
    write: "write" => unsafe extern "C" fn(Raw, *const u8, usize) -> isize,
    fstat: "fstat_ex" => unsafe extern "C" fn(Raw, *mut Attributes, c_int) -> c_int,
    status: "last_error" => unsafe extern "C" fn(Raw) -> c_ulong,
    mkdir: "mkdir_ex" => unsafe extern "C" fn(Raw, *const u8, c_uint, c_long) -> c_int,
    rmdir: "rmdir_ex" => unsafe extern "C" fn(Raw, *const u8, c_uint) -> c_int,
    unlink: "unlink_ex" => unsafe extern "C" fn(Raw, *const u8, c_uint) -> c_int,
    rename: "rename_ex" => unsafe extern "C" fn(Raw, *const u8, c_uint, *const u8, c_uint, c_long) -> c_int,
}

struct Sftp {
    api: &'static Api,
    raw: Raw,
}

impl Drop for Sftp {
    fn drop(&mut self) {
        unsafe {
            (self.api.shutdown)(self.raw);
        }
    }
}

struct Handle<'a> {
    session: &'a Sftp,
    raw: Raw,
}

impl Handle<'_> {
    fn finish(mut self) -> Result<(), String> {
        let status = unsafe { (self.session.api.close)(self.raw) };
        self.raw = ptr::null_mut();
        self.session.check(status as isize, "关闭文件")
    }
}

impl Drop for Handle<'_> {
    fn drop(&mut self) {
        if !self.raw.is_null() {
            unsafe {
                (self.session.api.close)(self.raw);
            }
        }
    }
}

pub(crate) fn run(worker: &Worker, session: Raw, endpoint: String) -> Result<(), String> {
    static API: OnceLock<Result<Api, String>> = OnceLock::new();
    let api = API.get_or_init(Api::load).as_ref().map_err(Clone::clone)?;
    let raw = unsafe { (api.init)(session) };
    if raw.is_null() {
        return Err("服务器未开启 SFTP 子系统。".into());
    }
    let sftp = Sftp { api, raw };
    worker.send(Event::FilesReady { endpoint });
    while !worker.stopped() {
        match worker.inbound.recv_timeout(Duration::from_millis(150)) {
            Ok(Command::File(action)) => {
                let result = sftp.action(worker, action);
                match result {
                    Ok(()) => worker.send(Event::FileStatus {
                        message: "操作完成".into(),
                        failed: false,
                    }),
                    Err(message) => worker.send(Event::FileStatus {
                        message,
                        failed: true,
                    }),
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
            _ => {}
        }
    }
    Ok(())
}

fn validate(path: &str) -> Result<(), String> {
    if path.is_empty() || path.len() > 4096 || path.contains('\0') {
        Err("远端路径为空或超出支持范围。".into())
    } else {
        Ok(())
    }
}

impl Sftp {
    fn error(&self, operation: &str) -> String {
        let status = unsafe { (self.api.status)(self.raw) };
        format!("{operation}失败（SFTP 状态 {status}）。")
    }

    fn check(&self, code: isize, operation: &str) -> Result<(), String> {
        if code < 0 {
            Err(self.error(operation))
        } else {
            Ok(())
        }
    }

    fn open(&self, path: &str, flags: c_ulong, kind: c_int) -> Result<Handle<'_>, String> {
        validate(path)?;
        let handle = unsafe {
            (self.api.open)(
                self.raw,
                path.as_ptr(),
                path.len() as c_uint,
                flags,
                0o600,
                kind,
            )
        };
        if handle.is_null() {
            Err(self.error("打开路径"))
        } else {
            Ok(Handle {
                session: self,
                raw: handle,
            })
        }
    }

    fn action(&self, worker: &Worker, action: FileAction) -> Result<(), String> {
        match action {
            FileAction::List(path) => self.list(worker, &path),
            FileAction::Mkdir(path) => {
                validate(&path)?;
                self.check(
                    unsafe {
                        (self.api.mkdir)(self.raw, path.as_ptr(), path.len() as c_uint, 0o755)
                    } as isize,
                    "新建目录",
                )
            }
            FileAction::Rename { source, target } => self.rename(&source, &target),
            FileAction::Remove { path, directory } => {
                validate(&path)?;
                let remove = if directory {
                    self.api.rmdir
                } else {
                    self.api.unlink
                };
                self.check(
                    unsafe { remove(self.raw, path.as_ptr(), path.len() as c_uint) } as isize,
                    "删除",
                )
            }
            FileAction::Download { remote, local } => self.download(worker, &remote, &local),
            FileAction::Upload { local, remote } => self.upload(worker, &local, &remote),
        }
    }

    fn list(&self, worker: &Worker, path: &str) -> Result<(), String> {
        let handle = self.open(path, 0, 1)?;
        let mut buffer = [0; 4096];
        let mut entries = Vec::new();
        while !worker.stopped() {
            let mut attr = Attributes::default();
            let count = unsafe {
                (self.api.readdir)(
                    handle.raw,
                    buffer.as_mut_ptr(),
                    buffer.len(),
                    ptr::null_mut(),
                    0,
                    &mut attr,
                )
            };
            self.check(count as isize, "读取目录")?;
            if count == 0 {
                break;
            }
            let bytes = &buffer[..count as usize];
            if bytes == b"." || bytes == b".." {
                continue;
            }
            let readable_name = std::str::from_utf8(bytes).is_ok()
                && !bytes.iter().any(|b| *b < 32 || *b == 127 || *b == b'/');
            let name: String = String::from_utf8_lossy(bytes)
                .chars()
                .map(|c| if c.is_control() { '�' } else { c })
                .collect();
            // C unsigned long is 32-bit on Windows and 64-bit on Android arm64.
            #[allow(clippy::unnecessary_cast)]
            let permissions = (attr.flags & 4 != 0).then_some(attr.permissions as u32);
            let kind = match permissions.map(|mode| mode & 0o170000) {
                Some(0o040000) => "directory",
                Some(0o100000) => "file",
                Some(0o120000) => "symlink",
                _ => "unknown",
            };
            entries.push(RemoteEntry {
                name,
                kind,
                size: (attr.flags & 1 != 0).then_some(attr.filesize),
                modified: (attr.flags & 8 != 0).then_some(attr.modified as u64),
                permissions,
                readable_name,
            });
            if entries.len() == 64 {
                worker.send(Event::Directory {
                    path: path.into(),
                    entries: std::mem::take(&mut entries),
                    done: false,
                });
            }
        }
        handle.finish()?;
        worker.send(Event::Directory {
            path: path.into(),
            entries,
            done: true,
        });
        Ok(())
    }

    fn rename(&self, source: &str, target: &str) -> Result<(), String> {
        validate(source)?;
        validate(target)?;
        self.check(
            unsafe {
                (self.api.rename)(
                    self.raw,
                    source.as_ptr(),
                    source.len() as c_uint,
                    target.as_ptr(),
                    target.len() as c_uint,
                    0,
                )
            } as isize,
            "提交目标路径",
        )
    }

    fn download(&self, worker: &Worker, remote: &str, local: &Path) -> Result<(), String> {
        let handle = self.open(remote, 1, 0)?;
        let mut attr = Attributes::default();
        let total =
            if unsafe { (self.api.fstat)(handle.raw, &mut attr, 0) } == 0 && attr.flags & 1 != 0 {
                Some(attr.filesize)
            } else {
                None
            };
        let name = local.file_name().ok_or("本地目标必须是文件。")?;
        let temporary =
            local.with_file_name(format!(".{}.{}.part", name.to_string_lossy(), unique()));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(|e| e.to_string())?;
        let result = (|| {
            let mut buffer = [0; 64 * 1024];
            let mut progress = Progress::new(worker, total);
            loop {
                if worker.stopped() {
                    return Err("传输已取消。".into());
                }
                let n = unsafe { (self.api.read)(handle.raw, buffer.as_mut_ptr(), buffer.len()) };
                self.check(n, "读取远端文件")?;
                if n == 0 {
                    break;
                }
                file.write_all(&buffer[..n as usize])
                    .map_err(|e| e.to_string())?;
                progress.add(n as usize);
            }
            handle.finish()?;
            if total.is_some_and(|size| size != progress.bytes) {
                return Err("传输中远端文件长度发生变化。".into());
            }
            file.sync_all().map_err(|e| e.to_string())?;
            drop(file);
            fs::hard_link(&temporary, local).map_err(|e| format!("无法发布本地文件（{e}）。"))?;
            progress.finish();
            Ok(())
        })();
        let _ = fs::remove_file(temporary);
        result
    }

    fn upload(&self, worker: &Worker, local: &Path, remote: &str) -> Result<(), String> {
        validate(remote)?;
        let mut file = File::open(local).map_err(|e| e.to_string())?;
        let meta = file.metadata().map_err(|e| e.to_string())?;
        if !meta.is_file() {
            return Err("只能上传普通文件。".into());
        }
        let temporary = format!("{remote}.{}.part", unique());
        let handle = self.open(&temporary, 2 | 8 | 32, 0)?;
        let result = (|| {
            let mut buffer = [0; 64 * 1024];
            let mut progress = Progress::new(worker, Some(meta.len()));
            loop {
                if worker.stopped() {
                    return Err("传输已取消。".into());
                }
                let n = file.read(&mut buffer).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                let mut chunk = &buffer[..n];
                while !chunk.is_empty() {
                    let count =
                        unsafe { (self.api.write)(handle.raw, chunk.as_ptr(), chunk.len()) };
                    if count <= 0 {
                        return Err(self.error("写入远端文件"));
                    }
                    chunk = &chunk[count as usize..];
                }
                progress.add(n);
            }
            handle.finish()?;
            if progress.bytes != meta.len() {
                return Err("传输中本地文件长度发生变化。".into());
            }
            self.rename(&temporary, remote)?;
            progress.finish();
            Ok(())
        })();
        if result.is_err() {
            unsafe {
                (self.api.unlink)(self.raw, temporary.as_ptr(), temporary.len() as c_uint);
            }
        }
        result
    }
}

struct Progress<'a> {
    worker: &'a Worker,
    bytes: u64,
    last: u64,
    total: Option<u64>,
}

impl<'a> Progress<'a> {
    fn new(worker: &'a Worker, total: Option<u64>) -> Self {
        Self {
            worker,
            bytes: 0,
            last: 0,
            total,
        }
    }
    fn add(&mut self, n: usize) {
        self.bytes += n as u64;
        if self.bytes - self.last >= 256 * 1024 {
            self.last = self.bytes;
            self.worker.send(Event::Transfer {
                bytes: self.bytes,
                total: self.total,
                done: false,
            });
        }
    }
    fn finish(&self) {
        self.worker.send(Event::Transfer {
            bytes: self.bytes,
            total: self.total,
            done: true,
        });
    }
}

pub(crate) fn unique() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!(
        "ssh-build-{time:x}-{:x}",
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}
