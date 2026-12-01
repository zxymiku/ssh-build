use crate::{Auth, Command, Event, Mode, Profile, Worker};
use base64::{Engine as _, engine::general_purpose::STANDARD_NO_PAD};
use libloading::Library;
use std::ffi::{c_char, c_int, c_long, c_uint, c_void};
use std::net::{TcpStream, ToSocketAddrs};
use std::ptr;
use std::sync::OnceLock;
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

#[cfg(not(windows))]
use std::os::fd::AsRawFd;
#[cfg(windows)]
use std::os::windows::io::AsRawSocket;

#[cfg(windows)]
type Socket = usize;
#[cfg(not(windows))]
type Socket = c_int;
pub(crate) type Raw = *mut c_void;
type Alloc = unsafe extern "C" fn(usize, *mut Raw) -> Raw;
type Free = unsafe extern "C" fn(Raw, *mut Raw);
type Realloc = unsafe extern "C" fn(Raw, usize, *mut Raw) -> Raw;
type PasswordChange = unsafe extern "C" fn(Raw, *mut *mut c_char, *mut c_int, *mut Raw);
pub(crate) const AGAIN: i32 = -37;
const HASH_SHA256: c_int = 3;
const OP_TIMEOUT: Duration = Duration::from_secs(8);

macro_rules! bindings {
    ($($field:ident : $name:literal => $signature:ty),+ $(,)?) => {
        pub(crate) struct Api { _library: Library, $(pub(crate) $field: $signature),+ }
        impl Api {
            fn load() -> Result<Self, String> {
                let library = open_library()?;
                // These signatures match the public libssh2 C ABI on Windows and Android.
                $(let $field = *unsafe { library.get::<$signature>(concat!($name, "\0").as_bytes()) }
                    .map_err(|_| format!("SSH 库缺少接口 {}。", $name))?;)+
                Ok(Self { _library: library, $($field),+ })
            }
        }
    };
}

bindings! {
    init: "libssh2_init" => unsafe extern "C" fn(c_int) -> c_int,
    session_init: "libssh2_session_init_ex" => unsafe extern "C" fn(Option<Alloc>, Option<Free>, Option<Realloc>, Raw) -> Raw,
    session_free: "libssh2_session_free" => unsafe extern "C" fn(Raw) -> c_int,
    session_disconnect: "libssh2_session_disconnect_ex" => unsafe extern "C" fn(Raw, c_int, *const c_char, *const c_char) -> c_int,
    handshake: "libssh2_session_handshake" => unsafe extern "C" fn(Raw, Socket) -> c_int,
    set_timeout: "libssh2_session_set_timeout" => unsafe extern "C" fn(Raw, c_long),
    set_blocking: "libssh2_session_set_blocking" => unsafe extern "C" fn(Raw, c_int),
    hostkey_hash: "libssh2_hostkey_hash" => unsafe extern "C" fn(Raw, c_int) -> *const u8,
    prefer: "libssh2_session_method_pref" => unsafe extern "C" fn(Raw, c_int, *const c_char) -> c_int,
    password: "libssh2_userauth_password_ex" => unsafe extern "C" fn(Raw, *const u8, c_uint, *const u8, c_uint, Option<PasswordChange>) -> c_int,
    private_key: "libssh2_userauth_publickey_frommemory" => unsafe extern "C" fn(Raw, *const u8, usize, *const u8, usize, *const u8, usize, *const u8) -> c_int,
    channel_open: "libssh2_channel_open_ex" => unsafe extern "C" fn(Raw, *const c_char, c_uint, c_uint, c_uint, *const c_char, c_uint) -> Raw,
    pty: "libssh2_channel_request_pty_ex" => unsafe extern "C" fn(Raw, *const c_char, c_uint, *const c_char, c_uint, c_int, c_int, c_int, c_int) -> c_int,
    process: "libssh2_channel_process_startup" => unsafe extern "C" fn(Raw, *const c_char, c_uint, *const c_char, c_uint) -> c_int,
    merge_stderr: "libssh2_channel_handle_extended_data2" => unsafe extern "C" fn(Raw, c_int) -> c_int,
    resize: "libssh2_channel_request_pty_size_ex" => unsafe extern "C" fn(Raw, c_int, c_int, c_int, c_int) -> c_int,
    read: "libssh2_channel_read_ex" => unsafe extern "C" fn(Raw, c_int, *mut u8, usize) -> isize,
    write: "libssh2_channel_write_ex" => unsafe extern "C" fn(Raw, c_int, *const u8, usize) -> isize,
    eof: "libssh2_channel_eof" => unsafe extern "C" fn(Raw) -> c_int,
    send_eof: "libssh2_channel_send_eof" => unsafe extern "C" fn(Raw) -> c_int,
    free_channel: "libssh2_channel_free" => unsafe extern "C" fn(Raw) -> c_int,
    direct: "libssh2_channel_direct_tcpip_ex" => unsafe extern "C" fn(Raw, *const c_char, c_int, *const c_char, c_int) -> Raw,
}

pub(crate) fn open_library() -> Result<Library, String> {
    #[cfg(windows)]
    let result = {
        let path = std::env::current_exe()
            .map_err(|_| "无法确定程序目录。")?
            .with_file_name("libssh2-1.dll");
        // Restrict transitive lookup to the DLL folder and System32.
        unsafe { libloading::os::windows::Library::load_with_flags(path, 0x100 | 0x800) }
            .map(Library::from)
    };
    #[cfg(target_os = "android")]
    let result = unsafe { Library::new("libssh2.so") };
    #[cfg(all(not(windows), not(target_os = "android")))]
    let result = unsafe { Library::new("libssh2.so.1") };
    result.map_err(|_| "无法加载 SSH 运行库。请检查程序包中的 libssh2 及其依赖。".into())
}

fn api() -> Result<&'static Api, String> {
    static API: OnceLock<Result<Api, String>> = OnceLock::new();
    API.get_or_init(|| {
        let api = Api::load()?;
        check(unsafe { (api.init)(0) }, "初始化 SSH 库")?;
        Ok(api)
    })
    .as_ref()
    .map_err(Clone::clone)
}

fn check(code: c_int, operation: &str) -> Result<(), String> {
    if code >= 0 {
        Ok(())
    } else {
        Err(format!("{operation}失败（SSH {code}）。"))
    }
}

struct Session {
    api: &'static Api,
    raw: Raw,
    _stream: TcpStream,
    handshaken: bool,
}

impl Drop for Session {
    fn drop(&mut self) {
        unsafe {
            (self.api.set_blocking)(self.raw, 1);
            (self.api.set_timeout)(self.raw, 250);
            if self.handshaken {
                (self.api.session_disconnect)(
                    self.raw,
                    11,
                    c"Client disconnected".as_ptr(),
                    c"".as_ptr(),
                );
            }
            (self.api.session_free)(self.raw);
        }
    }
}

pub(crate) fn run(
    worker: &Worker,
    profile: Profile,
    auth: Auth,
    pin: Option<String>,
    size: (u16, u16),
    mode: Mode,
) -> Result<(), String> {
    let api = api()?;
    let endpoint = profile.endpoint();
    let deadline = Instant::now() + OP_TIMEOUT;
    let addresses = (profile.host.as_str(), profile.port)
        .to_socket_addrs()
        .map_err(|_| "无法解析主机名。")?;
    let mut stream = None;
    for address in addresses {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() || worker.stopped() {
            break;
        }
        if let Ok(socket) =
            TcpStream::connect_timeout(&address, remaining.min(Duration::from_secs(3)))
        {
            stream = Some(socket);
            break;
        }
    }
    if worker.stopped() {
        return Ok(());
    }
    let stream = stream.ok_or("无法建立 TCP 连接，请检查主机和端口。")?;
    #[cfg(windows)]
    let socket = stream.as_raw_socket() as Socket;
    #[cfg(not(windows))]
    let socket = stream.as_raw_fd();
    let raw = unsafe { (api.session_init)(None, None, None, ptr::null_mut()) };
    if raw.is_null() {
        return Err("无法创建 SSH 会话。".into());
    }
    let mut session = Session {
        api,
        raw,
        _stream: stream,
        handshaken: false,
    };
    unsafe { (api.set_timeout)(raw, OP_TIMEOUT.as_millis() as c_long) };
    let kex = c"curve25519-sha256,curve25519-sha256@libssh.org,ecdh-sha2-nistp256,ecdh-sha2-nistp384,ecdh-sha2-nistp521,diffie-hellman-group16-sha512,diffie-hellman-group18-sha512,diffie-hellman-group14-sha256,diffie-hellman-group-exchange-sha256";
    let host_keys = c"ssh-ed25519,ecdsa-sha2-nistp256,ecdsa-sha2-nistp384,ecdsa-sha2-nistp521,rsa-sha2-512,rsa-sha2-256";
    let cipher = c"chacha20-poly1305@openssh.com,aes256-gcm@openssh.com,aes128-gcm@openssh.com,aes256-ctr,aes192-ctr,aes128-ctr";
    let mac =
        c"hmac-sha2-256-etm@openssh.com,hmac-sha2-512-etm@openssh.com,hmac-sha2-256,hmac-sha2-512";
    for (kind, preferences) in [kex, host_keys, cipher, cipher, mac, mac]
        .into_iter()
        .enumerate()
    {
        check(
            unsafe { (api.prefer)(raw, kind as c_int, preferences.as_ptr()) },
            "配置 SSH 加密算法",
        )?;
    }
    check(unsafe { (api.handshake)(raw, socket) }, "SSH 握手")?;
    session.handshaken = true;

    let hash = unsafe { (api.hostkey_hash)(raw, HASH_SHA256) };
    if hash.is_null() {
        return Err("无法读取 SSH 主机公钥指纹。".into());
    }
    let digest = unsafe { std::slice::from_raw_parts(hash, 32) };
    let fingerprint = format!("SHA256:{}", STANDARD_NO_PAD.encode(digest));
    match pin {
        Some(expected) if expected != fingerprint => {
            return Err(format!(
                "{endpoint} 的主机指纹已变化，连接已拦截。\n记录：{expected}\n收到：{fingerprint}"
            ));
        }
        None => {
            worker.send(Event::Trust {
                endpoint: endpoint.clone(),
                fingerprint,
            });
            await_trust(worker)?;
        }
        Some(_) => {}
    }
    if worker.stopped() {
        return Ok(());
    }
    let user = profile.user.as_bytes();
    let result = match auth {
        Auth::Password(password) => {
            if password.len() > 64 * 1024 {
                return Err("SSH 密码过长。".into());
            }
            unsafe {
                (api.password)(
                    raw,
                    user.as_ptr(),
                    user.len() as c_uint,
                    password.as_ptr(),
                    password.len() as c_uint,
                    None,
                )
            }
        }
        Auth::PrivateKey { pem, passphrase } => {
            if pem.len() > 1024 * 1024 || passphrase.contains(&0) {
                return Err("私钥或密钥口令超出支持范围。".into());
            }
            let mut terminated = Zeroizing::new(Vec::with_capacity(passphrase.len() + 1));
            terminated.extend_from_slice(&passphrase);
            terminated.push(0);
            unsafe {
                (api.private_key)(
                    raw,
                    user.as_ptr(),
                    user.len(),
                    ptr::null(),
                    0,
                    pem.as_ptr(),
                    pem.len(),
                    terminated.as_ptr(),
                )
            }
        }
    };
    check(result, "SSH 认证")?;
    if worker.stopped() {
        return Ok(());
    }
    if matches!(mode, Mode::Sftp) {
        return crate::sftp::run(worker, raw, endpoint);
    }
    let channel = unsafe {
        (api.channel_open)(
            raw,
            c"session".as_ptr(),
            7,
            2 * 1024 * 1024,
            32 * 1024,
            ptr::null(),
            0,
        )
    };
    if channel.is_null() {
        return Err("服务器未能打开 SSH 通道。".into());
    }
    check(
        unsafe {
            (api.pty)(
                channel,
                c"dumb".as_ptr(),
                4,
                ptr::null(),
                0,
                size.0.max(1).into(),
                size.1.max(1).into(),
                0,
                0,
            )
        },
        "请求远端终端",
    )?;
    check(unsafe { (api.merge_stderr)(channel, 2) }, "合并远端输出")?;
    check(
        unsafe { (api.process)(channel, c"shell".as_ptr(), 5, ptr::null(), 0) },
        "启动远端 Shell",
    )?;
    unsafe { (api.set_blocking)(raw, 0) };
    worker.send(Event::Connected { endpoint });
    pump(worker, api, raw, channel)
}

fn await_trust(worker: &Worker) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(120);
    while !worker.stopped() && Instant::now() < deadline {
        match worker.inbound.recv_timeout(Duration::from_millis(75)) {
            Ok(Command::Trust(true)) => return Ok(()),
            Ok(Command::Trust(false)) | Err(RecvTimeoutError::Disconnected) => {
                return Err("已取消主机指纹确认。".into());
            }
            _ => {}
        }
    }
    Err("主机指纹确认超时。".into())
}

fn pump(worker: &Worker, api: &'static Api, raw: Raw, channel: Raw) -> Result<(), String> {
    let mut buffer = [0; 8192];
    let mut pending = Vec::new();
    let mut tunnel = None;
    while !worker.stopped() {
        if let Some(forward) = &mut tunnel {
            crate::forward::tick(forward, worker, api, raw);
        }
        let count = unsafe { (api.read)(channel, 0, buffer.as_mut_ptr(), buffer.len()) };
        if count > 0 {
            pending.extend_from_slice(&buffer[..count as usize]);
            let valid_length = match std::str::from_utf8(&pending) {
                Err(error) if error.error_len().is_none() => error.valid_up_to(),
                _ => utf8_complete_prefix(&pending),
            };
            if valid_length > 0 {
                let text = String::from_utf8_lossy(&pending[..valid_length]).into_owned();
                pending.drain(..valid_length);
                worker.send(Event::Output { text });
            }
        } else if count < 0 && count != AGAIN as isize {
            return check(count as c_int, "读取远端终端");
        } else if unsafe { (api.eof)(channel) } != 0 {
            if !pending.is_empty() {
                worker.send(Event::Output {
                    text: String::from_utf8_lossy(&pending).into_owned(),
                });
            }
            return Ok(());
        }
        let delay = if count > 0 { 0 } else { 25 };
        match worker.inbound.recv_timeout(Duration::from_millis(delay)) {
            Ok(Command::Input(bytes)) => {
                let mut sent = 0;
                retry(
                    worker,
                    || {
                        let remaining = &bytes[sent..];
                        if remaining.is_empty() {
                            return 0;
                        }
                        let n =
                            unsafe { (api.write)(channel, 0, remaining.as_ptr(), remaining.len()) };
                        if n > 0 {
                            sent += n as usize;
                        }
                        if n < 0 {
                            n as c_int
                        } else if sent < bytes.len() {
                            AGAIN
                        } else {
                            0
                        }
                    },
                    "写入远端终端",
                )?;
            }
            Ok(Command::Resize(cols, rows)) => retry(
                worker,
                || unsafe { (api.resize)(channel, cols.max(1).into(), rows.max(1).into(), 0, 0) },
                "更新远端终端尺寸",
            )?,
            Ok(Command::StartForward { local, target }) => {
                if tunnel.is_some() {
                    worker.send(Event::ForwardStatus {
                        message: "此会话已有本地转发。".into(),
                        local_port: None,
                        failed: true,
                    });
                } else if let Ok(forward) = crate::forward::Forward::bind(worker, local, target) {
                    tunnel = Some(forward);
                }
            }
            Ok(Command::StopForward) => {
                tunnel.take();
                worker.send(Event::ForwardStatus {
                    message: "已停止本地转发".into(),
                    local_port: None,
                    failed: false,
                });
            }
            Ok(Command::Trust(_) | Command::File(_)) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
    Ok(())
}

fn utf8_complete_prefix(bytes: &[u8]) -> usize {
    let mut offset = 0;
    while let Err(error) = std::str::from_utf8(&bytes[offset..]) {
        offset += error.valid_up_to();
        match error.error_len() {
            Some(length) => offset += length,
            None => return offset,
        }
    }
    bytes.len()
}

fn retry(
    worker: &Worker,
    mut operation: impl FnMut() -> c_int,
    description: &str,
) -> Result<(), String> {
    let deadline = Instant::now() + OP_TIMEOUT;
    while !worker.stopped() {
        let code = operation();
        if code != AGAIN {
            return check(code, description);
        }
        if Instant::now() >= deadline {
            return Err(format!("{description}超时。"));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}
