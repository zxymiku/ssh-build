mod forward;
mod ftp;
mod sftp;
mod ssh;
mod transcript;
#[cfg(windows)]
mod windows_runtime;

#[cfg(windows)]
pub use windows_runtime::verify_windows_runtime;

pub use transcript::Transcript;

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::thread;
use std::time::Duration;
use zeroize::Zeroizing;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Profile {
    pub host: String,
    pub port: u16,
    pub user: String,
    #[serde(default)]
    pub mode: Mode,
}

impl Profile {
    pub fn new(host: &str, port: &str, user: &str) -> Result<Self, String> {
        let host = host.trim();
        let host = if let Some(value) = host
            .strip_prefix('[')
            .and_then(|value| value.strip_suffix(']'))
        {
            if value.parse::<std::net::Ipv6Addr>().is_err() {
                return Err("方括号内须填写 IPv6 地址。".into());
            }
            value
        } else {
            host
        };
        let host = if let Ok(ip) = host.parse::<std::net::IpAddr>() {
            ip.to_string()
        } else {
            let host = host.strip_suffix('.').unwrap_or(host);
            let valid = host.len() <= 253
                && host.split('.').all(|label| {
                    !label.is_empty()
                        && label.len() <= 63
                        && !label.starts_with('-')
                        && !label.ends_with('-')
                        && label
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
                });
            if !valid {
                return Err("请输入有效的主机名或 IP 地址。".into());
            }
            host.to_ascii_lowercase()
        };
        let port = port
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|port| *port > 0)
            .ok_or("端口必须在 1–65535 之间。")?;
        let user = user.trim();
        if user.is_empty() || user.len() > 255 || user.chars().any(char::is_control) {
            return Err("请输入有效的 SSH 用户名。".into());
        }
        Ok(Self {
            host,
            port,
            user: user.into(),
            mode: Mode::Terminal,
        })
    }

    pub fn endpoint(&self) -> String {
        if self.host.contains(':') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }
}

// Android's Rust standard library does not implement File::lock.
#[cfg(target_os = "android")]
fn lock_settings(file: &std::fs::File) -> io::Result<()> {
    use std::ffi::c_int;
    use std::os::fd::AsRawFd;

    unsafe extern "C" {
        fn flock(fd: c_int, operation: c_int) -> c_int;
    }

    const LOCK_EX: c_int = 2;
    loop {
        // The open File owns the descriptor until the settings transaction returns.
        if unsafe { flock(file.as_raw_fd(), LOCK_EX) } == 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Settings {
    pub profiles: Vec<Profile>,
    pub trusted_hosts: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub windows_favorite_commands: Option<String>,
}

impl Settings {
    pub fn open(path: &Path) -> io::Result<Self> {
        match fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::other),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error),
        }
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let temp = path.with_extension(format!(
            "{}.{}.tmp",
            std::process::id(),
            NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
        ));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        let result = (|| {
            serde_json::to_writer_pretty(&mut file, self).map_err(io::Error::other)?;
            file.flush()?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temp, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result
    }

    pub fn update(
        path: &Path,
        change: impl FnOnce(&mut Self) -> io::Result<()>,
    ) -> io::Result<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path.with_extension("lock"))?;
        #[cfg(not(target_os = "android"))]
        lock.lock()?;
        #[cfg(target_os = "android")]
        lock_settings(&lock)?;
        let mut settings = Self::open(path)?;
        change(&mut settings)?;
        settings.save(path)?;
        Ok(settings)
    }

    pub fn trust(&mut self, endpoint: String, fingerprint: String) -> io::Result<()> {
        if let Some(existing) = self.trusted_hosts.get(&endpoint) {
            if existing != &fingerprint {
                return Err(io::Error::other("该主机的指纹已变化。"));
            }
        } else {
            self.trusted_hosts.insert(endpoint, fingerprint);
        }
        Ok(())
    }
}

pub enum Auth {
    Password(Zeroizing<Vec<u8>>),
    PrivateKey {
        pem: Zeroizing<Vec<u8>>,
        passphrase: Zeroizing<Vec<u8>>,
    },
}

impl Auth {
    pub fn password(bytes: Vec<u8>) -> Self {
        Self::Password(Zeroizing::new(bytes))
    }

    pub fn private_key(pem: Vec<u8>, passphrase: Vec<u8>) -> Self {
        Self::PrivateKey {
            pem: Zeroizing::new(pem),
            passphrase: Zeroizing::new(passphrase),
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Trust {
        endpoint: String,
        fingerprint: String,
    },
    Connected {
        endpoint: String,
    },
    Output {
        text: String,
    },
    Error {
        message: String,
    },
    Closed,
    FilesReady {
        endpoint: String,
    },
    Directory {
        path: String,
        entries: Vec<RemoteEntry>,
        done: bool,
    },
    FileStatus {
        message: String,
        failed: bool,
    },
    Transfer {
        bytes: u64,
        total: Option<u64>,
        done: bool,
    },
    ForwardStatus {
        message: String,
        local_port: Option<u16>,
        failed: bool,
    },
}

#[derive(Clone, Debug, Serialize)]
pub struct RemoteEntry {
    pub name: String,
    pub kind: &'static str,
    pub size: Option<u64>,
    pub modified: Option<u64>,
    pub permissions: Option<u32>,
    pub readable_name: bool,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Terminal,
    Sftp,
    Ftp,
    ExplicitFtps,
    ImplicitFtps,
}

impl Mode {
    pub fn from_index(index: i32) -> Self {
        match index {
            1 => Self::Sftp,
            2 => Self::Ftp,
            3 => Self::ExplicitFtps,
            4 => Self::ImplicitFtps,
            _ => Self::Terminal,
        }
    }

    pub fn index(self) -> usize {
        match self {
            Self::Terminal => 0,
            Self::Sftp => 1,
            Self::Ftp => 2,
            Self::ExplicitFtps => 3,
            Self::ImplicitFtps => 4,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Terminal => "SSH",
            Self::Sftp => "SFTP",
            Self::Ftp => "FTP",
            Self::ExplicitFtps => "显式 FTPS",
            Self::ImplicitFtps => "隐式 FTPS",
        }
    }
}

pub enum FileAction {
    List(String),
    Mkdir(String),
    Download { remote: String, local: PathBuf },
    Upload { local: PathBuf, remote: String },
    Rename { source: String, target: String },
    Remove { path: String, directory: bool },
}

pub fn remote_child(parent: &str, name: &str) -> Result<String, String> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains('/')
        || name.chars().any(char::is_control)
    {
        return Err("远端文件名无效。".into());
    }
    Ok(format!("{}/{name}", parent.trim_end_matches('/')))
}

pub(crate) enum Command {
    Trust(bool),
    Input(Vec<u8>),
    Resize(u16, u16),
    File(FileAction),
    StartForward { local: u16, target: Profile },
    StopForward,
}

pub struct Connection {
    commands: SyncSender<Command>,
    events: Receiver<Event>,
    stop: Arc<AtomicBool>,
}

impl Connection {
    pub fn open(
        profile: Profile,
        auth: Auth,
        pin: Option<String>,
        size: (u16, u16),
    ) -> io::Result<Self> {
        Self::open_mode(profile, auth, pin, size, Mode::Terminal)
    }

    pub fn open_mode(
        profile: Profile,
        auth: Auth,
        pin: Option<String>,
        size: (u16, u16),
        mode: Mode,
    ) -> io::Result<Self> {
        Self::open_with_ca(profile, auth, pin, size, mode, None)
    }

    pub fn open_with_ca(
        profile: Profile,
        auth: Auth,
        pin: Option<String>,
        size: (u16, u16),
        mode: Mode,
        ca: Option<PathBuf>,
    ) -> io::Result<Self> {
        let (commands, inbound) = mpsc::sync_channel(32);
        let (outbound, events) = mpsc::sync_channel(32);
        let stop = Arc::new(AtomicBool::new(false));
        let worker = Worker {
            inbound,
            outbound,
            stop: Arc::clone(&stop),
        };
        thread::Builder::new()
            .name("ssh-session".into())
            .spawn(move || {
                let result = match mode {
                    Mode::Terminal | Mode::Sftp => {
                        ssh::run(&worker, profile, auth, pin, size, mode)
                    }
                    Mode::Ftp | Mode::ExplicitFtps | Mode::ImplicitFtps => {
                        ftp::run(&worker, profile, auth, mode, ca)
                    }
                };
                if let Err(message) = result {
                    worker.send(Event::Error { message });
                }
                worker.send(Event::Closed);
            })?;
        Ok(Self {
            commands,
            events,
            stop,
        })
    }

    pub fn trust(&self, accepted: bool) -> bool {
        self.commands.try_send(Command::Trust(accepted)).is_ok()
    }
    pub fn input(&self, bytes: Vec<u8>) -> bool {
        bytes.len() <= 64 * 1024 && self.commands.try_send(Command::Input(bytes)).is_ok()
    }
    pub fn resize(&self, columns: u16, rows: u16) -> bool {
        self.commands
            .try_send(Command::Resize(columns, rows))
            .is_ok()
    }
    pub fn poll(&self) -> Option<Event> {
        self.events.try_recv().ok()
    }
    pub fn file(&self, action: FileAction) -> bool {
        self.commands.try_send(Command::File(action)).is_ok()
    }
    pub fn start_forward(&self, local: u16, host: &str, port: &str) -> Result<(), String> {
        let target = Profile::new(host, port, "forward")?;
        self.commands
            .try_send(Command::StartForward { local, target })
            .map_err(|_| "会话不可用或命令队列繁忙。".into())
    }
    pub fn stop_forward(&self) -> bool {
        self.commands.try_send(Command::StopForward).is_ok()
    }
    pub fn disconnect(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.disconnect();
    }
}

pub(crate) struct Worker {
    inbound: Receiver<Command>,
    outbound: SyncSender<Event>,
    stop: Arc<AtomicBool>,
}

impl Worker {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    fn send(&self, mut event: Event) {
        while !self.stopped() {
            match self.outbound.try_send(event) {
                Ok(()) | Err(TrySendError::Disconnected(_)) => break,
                Err(TrySendError::Full(pending)) => {
                    event = pending;
                    thread::sleep(Duration::from_millis(10));
                }
            }
        }
    }
}

#[cfg(windows)]
pub fn windows_settings_path() -> io::Result<PathBuf> {
    let folder = std::env::var_os("LOCALAPPDATA")
        .ok_or_else(|| io::Error::other("LOCALAPPDATA unavailable"))?;
    Ok(PathBuf::from(folder)
        .join("SSH Build")
        .join("settings.json"))
}
