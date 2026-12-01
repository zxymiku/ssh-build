use ssh_build_core::{
    Auth, Connection, Event, FileAction, Mode, Profile, RemoteEntry, Settings, Transcript,
    remote_child,
};
use std::cell::RefCell;
use std::io::Read;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::Dialogs::*;
use windows_sys::Win32::UI::Controls::{
    DRAWITEMSTRUCT, EM_GETFIRSTVISIBLELINE, EM_GETLINECOUNT, EM_LINESCROLL, EM_SETLIMITTEXT,
    EM_SETMARGINS, EM_SETSEL, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED,
};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

mod color {
    include!(concat!(env!("OUT_DIR"), "/colors.rs"));
}

const HOST: i32 = 101;
const PORT: i32 = 102;
const USER: i32 = 103;
const SECRET: i32 = 104;
const KEY: i32 = 105;
const CONNECT: i32 = 106;
const SAVE: i32 = 107;
const PROFILES: i32 = 108;
const SESSIONS: i32 = 109;
const TERMINAL: i32 = 110;
const INPUT: i32 = 111;
const SEND: i32 = 112;
const STOP: i32 = 113;
const INTERRUPT: i32 = 114;
const REMOVE: i32 = 115;
const PROTOCOL: i32 = 116;
const FILE_PATH: i32 = 117;
const FILE_LIST: i32 = 118;
const FILE_OPEN: i32 = 119;
const FILE_MKDIR: i32 = 120;
const FILE_UPLOAD: i32 = 121;
const FILE_DOWNLOAD: i32 = 122;
const FORWARD: i32 = 123;
const TIMER: usize = 1;
const MODES: [Mode; 5] = [
    Mode::Terminal,
    Mode::Sftp,
    Mode::Ftp,
    Mode::ExplicitFtps,
    Mode::ImplicitFtps,
];

struct Session {
    profile: Profile,
    connection: Option<Connection>,
    transcript: Transcript,
    status: String,
    ready: bool,
    error: bool,
    mode: Mode,
    entries: Vec<RemoteEntry>,
    path: String,
    busy: bool,
    forward_port: Option<u16>,
}

impl Session {
    fn files(&self) -> bool {
        !matches!(self.mode, Mode::Terminal)
    }
}

struct App {
    window: HWND,
    title: HWND,
    subtitle: HWND,
    session_title: HWND,
    labels: [HWND; 7],
    host: HWND,
    port: HWND,
    user: HWND,
    secret: HWND,
    key: HWND,
    profiles: HWND,
    sessions_list: HWND,
    terminal: HWND,
    input: HWND,
    connect: HWND,
    save: HWND,
    send: HWND,
    stop: HWND,
    interrupt: HWND,
    remove: HWND,
    forward: HWND,
    protocol: HWND,
    file_path: HWND,
    file_list: HWND,
    file_actions: [HWND; 4],
    fonts: [HFONT; 3],
    sidebar_brush: HBRUSH,
    terminal_brush: HBRUSH,
    surface_brush: HBRUSH,
    dpi: i32,
    sidebar: RECT,
    settings: Settings,
    settings_path: Result<PathBuf, String>,
    sessions: Vec<Session>,
    current: Option<usize>,
    terminal_size: (u16, u16),
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn set_text(hwnd: HWND, text: &str) {
    unsafe {
        SetWindowTextW(hwnd, wide(text).as_ptr());
    }
}

fn get_text(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        let mut text = vec![0; len as usize + 1];
        let copied = GetWindowTextW(hwnd, text.as_mut_ptr(), len + 1);
        String::from_utf16_lossy(&text[..copied as usize])
    }
}

fn send(hwnd: HWND, message: u32, w: usize, l: isize) -> isize {
    unsafe { SendMessageW(hwnd, message, w, l) }
}

fn message(hwnd: HWND, title: &str, body: &str, flags: u32) -> i32 {
    unsafe { MessageBoxW(hwnd, wide(body).as_ptr(), wide(title).as_ptr(), flags) }
}

fn choose_file(owner: HWND, suggested: &str, save: bool) -> Option<PathBuf> {
    let mut buf = [0u16; 32768];
    let proposal = wide(suggested);
    if proposal.len() < buf.len() {
        buf[..proposal.len()].copy_from_slice(&proposal);
    }
    let filter = wide("所有文件\0*.*\0");
    let mut config = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFile: buf.as_mut_ptr(),
        nMaxFile: buf.len() as u32,
        lpstrFilter: filter.as_ptr(),
        Flags: OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | if save { 0 } else { OFN_FILEMUSTEXIST },
        ..Default::default()
    };
    let chosen = unsafe {
        if save {
            GetSaveFileNameW(&mut config)
        } else {
            GetOpenFileNameW(&mut config)
        }
    };
    if chosen == 0 {
        return None;
    }
    use std::os::windows::ffi::OsStringExt;
    let len = buf.iter().position(|unit| *unit == 0).unwrap_or(buf.len());
    Some(std::ffi::OsString::from_wide(&buf[..len]).into())
}

impl App {
    fn new(window: HWND) -> Self {
        let control = |kind: &str, text: &str, id: i32, style: u32| unsafe {
            CreateWindowExW(
                0,
                wide(kind).as_ptr(),
                wide(text).as_ptr(),
                WS_CHILD | WS_VISIBLE | style,
                0,
                0,
                0,
                0,
                window,
                id as usize as HMENU,
                null_mut(),
                null(),
            )
        };
        let label = |text| control("STATIC", text, 0, 0);
        let edit = |text, id, flags| {
            control(
                "EDIT",
                text,
                id,
                WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32 | flags,
            )
        };
        let button = |text, id| control("BUTTON", text, id, WS_TABSTOP | BS_OWNERDRAW as u32);
        let list = |id| {
            control(
                "COMBOBOX",
                "",
                id,
                WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
            )
        };
        let settings_path = std::env::var_os("SSH_BUILD_DATA_DIR")
            .map(|value| Ok(PathBuf::from(value).join("settings.json")))
            .unwrap_or_else(ssh_build_core::windows_settings_path)
            .map_err(|e| e.to_string());
        let loaded = settings_path
            .as_ref()
            .map_err(Clone::clone)
            .and_then(|path| Settings::open(path).map_err(|e| e.to_string()));
        let status = if loaded.is_ok() {
            "未连接"
        } else {
            "配置无法读取，保存与信任写入已停用"
        };
        let settings_path = loaded.as_ref().err().cloned().map_or(settings_path, Err);
        let mut app = Self {
            window,
            title: label("SSH Build"),
            subtitle: label(status),
            session_title: label("SSH 终端"),
            labels: [
                label("快速连接"),
                label("主机或 IP"),
                label("端口"),
                label("用户名"),
                label("密码或密钥口令"),
                label("私钥文件路径（可选）"),
                label("已保存连接"),
            ],
            host: edit("", HOST, 0),
            port: edit("22", PORT, ES_NUMBER as u32),
            user: edit("", USER, 0),
            secret: edit("", SECRET, ES_PASSWORD as u32),
            key: edit("", KEY, 0),
            profiles: list(PROFILES),
            sessions_list: list(SESSIONS),
            terminal: control(
                "EDIT",
                "连接到主机后，远端 Shell 输出将在这里显示。",
                TERMINAL,
                WS_VSCROLL | ES_MULTILINE as u32 | ES_READONLY as u32 | ES_AUTOVSCROLL as u32,
            ),
            input: edit("", INPUT, 0),
            connect: button("连接", CONNECT),
            save: button("保存", SAVE),
            send: button("发送", SEND),
            stop: button("断开", STOP),
            interrupt: button("Ctrl+C", INTERRUPT),
            remove: button("删除", REMOVE),
            forward: button("SSH 本地转发", FORWARD),
            fonts: [null_mut(); 3],
            protocol: list(PROTOCOL),
            file_path: edit(".", FILE_PATH, 0),
            file_list: control(
                "LISTBOX",
                "",
                FILE_LIST,
                WS_TABSTOP
                    | WS_VSCROLL
                    | WS_BORDER
                    | LBS_NOTIFY as u32
                    | LBS_NOINTEGRALHEIGHT as u32,
            ),
            file_actions: [
                button("打开路径", FILE_OPEN),
                button("新建目录", FILE_MKDIR),
                button("上传", FILE_UPLOAD),
                button("下载", FILE_DOWNLOAD),
            ],
            sidebar_brush: unsafe { CreateSolidBrush(color::SURFACE_CONTAINER) },
            surface_brush: unsafe { CreateSolidBrush(color::SURFACE) },
            terminal_brush: unsafe { CreateSolidBrush(color::TERMINAL) },
            dpi: 96,
            sidebar: RECT::default(),
            settings: loaded.unwrap_or_default(),
            settings_path,
            sessions: Vec::new(),
            current: None,
            terminal_size: (80, 24),
        };
        app.update_fonts();
        app.reload_profiles();
        for mode in MODES {
            send(
                app.protocol,
                CB_ADDSTRING,
                0,
                wide(mode.label()).as_ptr() as isize,
            );
        }
        send(app.protocol, CB_SETCURSEL, 0, 0);
        app.sync_actions();
        let _ = send(app.input, EM_SETLIMITTEXT, 16 * 1024, 0);
        let _ = send(app.terminal, EM_SETLIMITTEXT, 512 * 1024, 0);
        app.layout();
        app
    }

    fn dp(&self, v: i32) -> i32 {
        v * self.dpi / 96
    }

    fn update_fonts(&mut self) {
        self.dpi = (unsafe { GetDpiForWindow(self.window) } as i32).max(96);
        let make = |size, weight, face: &str| unsafe {
            CreateFontW(
                -self.dp(size),
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                1,
                0,
                0,
                5,
                0,
                wide(face).as_ptr(),
            )
        };
        let fonts = [
            make(15, 400, "Segoe UI"),
            make(26, 600, "Segoe UI"),
            make(14, 400, "Consolas"),
        ];
        for hwnd in self
            .labels
            .into_iter()
            .chain([
                self.subtitle,
                self.session_title,
                self.host,
                self.port,
                self.user,
                self.secret,
                self.key,
                self.profiles,
                self.sessions_list,
                self.connect,
                self.save,
                self.send,
                self.stop,
                self.interrupt,
                self.input,
                self.remove,
                self.forward,
                self.protocol,
                self.file_path,
                self.file_list,
            ])
            .chain(self.file_actions)
        {
            send(hwnd, WM_SETFONT, fonts[0] as usize, 1);
        }
        send(self.title, WM_SETFONT, fonts[1] as usize, 1);
        send(self.terminal, WM_SETFONT, fonts[2] as usize, 1);
        send(
            self.terminal,
            EM_SETMARGINS,
            (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize,
            (self.dp(12) << 16 | self.dp(12)) as isize,
        );
        for old_font in std::mem::replace(&mut self.fonts, fonts) {
            if !old_font.is_null() {
                unsafe {
                    DeleteObject(old_font);
                }
            }
        }
    }

    fn layout(&mut self) {
        let mut screen = RECT::default();
        unsafe {
            GetClientRect(self.window, &mut screen);
        }
        let width = screen.right * 96 / self.dpi;
        let height = screen.bottom * 96 / self.dpi;
        let margin = 24;
        let side_width = 292;
        let x = 40;
        let right = margin + side_width + 16;
        let right_width = (width - right - margin).max(300);
        let scale = |value| value * self.dpi / 96;
        let place = |hwnd, x, y, w, h| unsafe {
            MoveWindow(hwnd, scale(x), scale(y), scale(w), scale(h), 1)
        };
        place(self.title, margin, 17, 250, 36);
        place(self.subtitle, right, 25, right_width, 42);
        self.sidebar = RECT {
            left: self.dp(margin),
            top: self.dp(70),
            right: self.dp(margin + side_width),
            bottom: self.dp(576),
        };
        place(self.labels[0], x, 86, 220, 22);
        place(self.protocol, x + 153, 81, 105, 110);
        place(self.labels[1], x, 120, 182, 20);
        place(self.labels[2], x + 194, 120, 62, 20);
        place(self.host, x, 142, 182, 29);
        place(self.port, x + 194, 142, 66, 29);
        place(self.labels[3], x, 183, 260, 20);
        place(self.user, x, 205, 260, 29);
        place(self.labels[4], x, 246, 260, 20);
        place(self.secret, x, 268, 260, 29);
        place(self.labels[5], x, 309, 260, 20);
        place(self.key, x, 331, 260, 29);
        place(self.connect, x, 378, 160, 48);
        place(self.save, x + 170, 378, 90, 48);
        place(self.labels[6], x, 462, 260, 20);
        place(self.profiles, x, 485, 176, 180);
        place(self.remove, x + 187, 484, 73, 35);
        place(self.forward, x, 530, 260, 36);
        place(self.session_title, right, 73, 130, 23);
        place(self.sessions_list, right + 120, 67, right_width - 120, 200);
        let terminal_height = (height - 186).max(180);
        place(self.terminal, right, 108, right_width, terminal_height);
        let input_top = 118 + terminal_height;
        place(self.input, right, input_top + 4, right_width - 218, 35);
        place(self.send, right + right_width - 211, input_top, 62, 42);
        place(self.interrupt, right + right_width - 142, input_top, 67, 42);
        place(self.stop, right + right_width - 68, input_top, 68, 42);
        place(self.file_path, right, 109, right_width - 112, 32);
        place(
            self.file_actions[0],
            right + right_width - 103,
            106,
            103,
            38,
        );
        place(
            self.file_list,
            right,
            151,
            right_width,
            (terminal_height - 42).max(120),
        );
        for (index, offset) in [0, 107, 181].into_iter().enumerate() {
            place(
                self.file_actions[index + 1],
                right + offset,
                input_top,
                if index == 0 { 100 } else { 67 },
                42,
            );
        }
        self.terminal_size = (
            ((right_width - 24) / 8).max(1) as u16,
            (terminal_height / 18).max(1) as u16,
        );
        if let Some(session) = self.current_session()
            && let Some(connection) = &session.connection
        {
            connection.resize(self.terminal_size.0, self.terminal_size.1);
        }
        unsafe {
            InvalidateRect(self.window, null(), 1);
        }
    }

    fn current_session(&self) -> Option<&Session> {
        self.current.and_then(|i| self.sessions.get(i))
    }

    fn reload_profiles(&self) {
        send(self.profiles, CB_RESETCONTENT, 0, 0);
        for profile in &self.settings.profiles {
            let title = format!(
                "{} · {}@{}",
                profile.mode.label(),
                profile.user,
                profile.endpoint()
            );
            send(
                self.profiles,
                CB_ADDSTRING,
                0,
                wide(&title).as_ptr() as isize,
            );
        }
    }

    fn settings_update(
        &mut self,
        change: impl FnOnce(&mut Settings) -> std::io::Result<()>,
    ) -> Result<(), String> {
        let path = self.settings_path.as_ref().map_err(Clone::clone)?;
        self.settings = Settings::update(path, change).map_err(|e| e.to_string())?;
        Ok(())
    }

    fn profile(&self) -> Result<Profile, String> {
        let mut profile = Profile::new(
            &get_text(self.host),
            &get_text(self.port),
            &get_text(self.user),
        )?;
        profile.mode = self.selected_mode();
        Ok(profile)
    }

    fn auth(&self) -> Result<Auth, String> {
        let key = get_text(self.key);
        let secret = get_text(self.secret).into_bytes();
        set_text(self.secret, "");
        if key.trim().is_empty() {
            return Ok(Auth::password(secret));
        }
        let mut file = std::fs::File::open(key.trim())
            .map_err(|_| "无法打开私钥文件。")?
            .take(1024 * 1024 + 1);
        let mut pem = Vec::new();
        file.read_to_end(&mut pem)
            .map_err(|_| "无法读取私钥文件。")?;
        if pem.len() > 1024 * 1024 {
            return Err("私钥文件大于 1 MiB。".into());
        }
        Ok(Auth::private_key(pem, secret))
    }

    fn open(&mut self) -> Result<(), String> {
        let profile = self.profile()?;
        let location = self
            .settings_path
            .as_ref()
            .map_err(|_| "本地信任记录无法读取或写入。")?;
        self.settings = Settings::open(location).map_err(|_| "无法读取本地信任记录。")?;
        self.reload_profiles();
        let replacement = if self.sessions.len() >= 12 {
            Some(
                self.sessions
                    .iter()
                    .position(|session| session.connection.is_none())
                    .ok_or("最多同时保留 12 个会话，请先断开一个会话。")?,
            )
        } else {
            None
        };
        let pin = self
            .settings
            .trusted_hosts
            .get(&profile.endpoint())
            .cloned();
        let mode = profile.mode;
        if matches!(mode, Mode::Ftp)
            && message(
                self.window,
                "允许明文 FTP？",
                "此连接会以明文发送用户名、密码和文件。是否继续？",
                MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
            ) != IDYES
        {
            return Ok(());
        }
        let mut ca = None;
        let auth = if matches!(mode, Mode::ExplicitFtps | Mode::ImplicitFtps | Mode::Ftp) {
            let entered = get_text(self.key);
            if !entered.trim().is_empty() && !matches!(mode, Mode::Ftp) {
                ca = Some(PathBuf::from(entered.trim()));
            }
            let secret = get_text(self.secret).into_bytes();
            set_text(self.secret, "");
            Auth::password(secret)
        } else {
            self.auth()?
        };
        let connection =
            Connection::open_with_ca(profile.clone(), auth, pin, self.terminal_size, mode, ca)
                .map_err(|e| e.to_string())?;
        if let Some(index) = replacement {
            self.sessions.remove(index);
        }
        self.current = Some(self.sessions.len());
        self.sessions.push(Session {
            status: format!("正在连接 {}", profile.endpoint()),
            profile,
            connection: Some(connection),
            transcript: Transcript::default(),
            ready: false,
            error: false,
            mode,
            entries: Vec::new(),
            path: ".".into(),
            busy: false,
            forward_port: None,
        });
        send(self.sessions_list, CB_RESETCONTENT, 0, 0);
        for session in &self.sessions {
            let title = format!(
                "{} · {}@{}",
                session.mode.label(),
                session.profile.user,
                session.profile.endpoint()
            );
            send(
                self.sessions_list,
                CB_ADDSTRING,
                0,
                wide(&title).as_ptr() as isize,
            );
        }
        send(self.sessions_list, CB_SETCURSEL, self.current.unwrap(), 0);
        self.render_directory();
        self.render(true);
        Ok(())
    }

    fn selected_mode(&self) -> Mode {
        MODES
            .get(send(self.protocol, CB_GETCURSEL, 0, 0) as usize)
            .copied()
            .unwrap_or(Mode::Terminal)
    }

    fn command(&mut self, id: i32, notification: u32) -> Result<(), String> {
        match id {
            CONNECT => self.open()?,
            SAVE => {
                let profile = self.profile()?;
                self.settings_update(|settings| {
                    if !settings.profiles.contains(&profile) {
                        settings.profiles.push(profile);
                    }
                    Ok(())
                })?;
                self.reload_profiles();
                set_text(self.subtitle, "已保存连接配置");
            }
            REMOVE => {
                let index = send(self.profiles, CB_GETCURSEL, 0, 0) as usize;
                if let Some(profile) = self.settings.profiles.get(index).cloned() {
                    self.settings_update(|settings| {
                        settings.profiles.retain(|entry| entry != &profile);
                        Ok(())
                    })?;
                    self.reload_profiles();
                    set_text(self.subtitle, "已删除连接配置");
                }
            }
            PROFILES if notification == CBN_SELCHANGE => {
                if let Some(profile) =
                    self.settings
                        .profiles
                        .get(send(self.profiles, CB_GETCURSEL, 0, 0) as usize)
                {
                    set_text(self.host, &profile.host);
                    set_text(self.port, &profile.port.to_string());
                    set_text(self.user, &profile.user);
                    send(self.protocol, CB_SETCURSEL, profile.mode.index(), 0);
                    self.update_auth_field(profile.mode);
                    set_text(self.secret, "");
                    set_text(self.key, "");
                }
            }
            SESSIONS if notification == CBN_SELCHANGE => {
                let index = send(self.sessions_list, CB_GETCURSEL, 0, 0) as usize;
                if index < self.sessions.len() {
                    self.current = Some(index);
                    set_text(self.input, "");
                    self.render_directory();
                    self.render(true);
                }
            }
            PROTOCOL if notification == CBN_SELCHANGE => {
                let mode = self.selected_mode();
                if matches!(get_text(self.port).as_str(), "21" | "22" | "990" | "") {
                    set_text(
                        self.port,
                        match mode {
                            Mode::Ftp | Mode::ExplicitFtps => "21",
                            Mode::ImplicitFtps => "990",
                            _ => "22",
                        },
                    );
                }
                set_text(self.key, "");
                self.update_auth_field(mode);
            }
            SEND | INTERRUPT => {
                let input = if id == INTERRUPT {
                    vec![3]
                } else {
                    let mut bytes = get_text(self.input).into_bytes();
                    bytes.push(b'\r');
                    bytes
                };
                let Some(connection) = self
                    .current_session()
                    .filter(|s| s.ready)
                    .and_then(|s| s.connection.as_ref())
                else {
                    return Ok(());
                };
                if !connection.input(input) {
                    return Err("远端输入队列繁忙，请重试。".into());
                }
                if id == SEND {
                    set_text(self.input, "");
                }
            }
            STOP => {
                if let Some(index) = self.current {
                    let session = &mut self.sessions[index];
                    session.connection = None;
                    session.status = "已断开".into();
                    session.ready = false;
                    session.forward_port = None;
                    self.render(false);
                }
            }
            FILE_LIST if notification == LBN_DBLCLK => self.file_command(FILE_LIST)?,
            FILE_OPEN | FILE_MKDIR | FILE_UPLOAD | FILE_DOWNLOAD => self.file_command(id)?,
            FORWARD => {
                let Some(session) = self.current_session().filter(|s| s.ready && !s.files()) else {
                    return Ok(());
                };
                let Some(connection) = &session.connection else {
                    return Ok(());
                };
                if session.forward_port.is_some() {
                    if !connection.stop_forward() {
                        return Err("转发命令队列繁忙。".into());
                    }
                } else if let Some(value) = crate::dialog::prompt(
                    self.window,
                    "SSH 本地转发",
                    "填写本地端口、目标主机及目标端口，以空格分隔。",
                    "8080 127.0.0.1 80",
                ) {
                    let mut fields = value.split_whitespace();
                    let local = fields
                        .next()
                        .and_then(|value| value.parse::<u16>().ok())
                        .ok_or("本地端口无效。")?;
                    let host = fields.next().ok_or("请输入目标主机。")?;
                    let port = fields.next().ok_or("请输入目标端口。")?;
                    if fields.next().is_some() {
                        return Err("请输入本地端口、目标主机及目标端口。".into());
                    }
                    connection.start_forward(local, host, port)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn update_auth_field(&self, mode: Mode) {
        let ssh = matches!(mode, Mode::Terminal | Mode::Sftp);
        set_text(
            self.labels[4],
            if ssh {
                "密码或密钥口令"
            } else {
                "密码"
            },
        );
        let title = match mode {
            Mode::Terminal | Mode::Sftp => "私钥文件路径（可选）",
            Mode::Ftp => "明文 FTP",
            _ => "私有 CA 路径（可选）",
        };
        set_text(self.labels[5], title);
        unsafe {
            windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow(
                self.key,
                (!matches!(mode, Mode::Ftp)).into(),
            );
        }
    }

    fn file_command(&mut self, id: i32) -> Result<(), String> {
        let Some(index) = self.current else {
            return Ok(());
        };
        let session = &self.sessions[index];
        if !session.files() || !session.ready || session.busy {
            return Ok(());
        }
        let selected = || -> Result<&RemoteEntry, String> {
            let selected = send(self.file_list, LB_GETCURSEL, 0, 0) as usize;
            session
                .entries
                .get(selected)
                .filter(|entry| entry.readable_name)
                .ok_or_else(|| "请选择一个可识别的远端条目。".into())
        };
        let action = match id {
            FILE_OPEN => FileAction::List(get_text(self.file_path)),
            FILE_LIST => {
                let entry = selected()?;
                if entry.kind != "directory" {
                    return Ok(());
                }
                FileAction::List(remote_child(&session.path, &entry.name)?)
            }
            FILE_MKDIR => {
                let Some(name) = crate::dialog::prompt(self.window, "新建远端目录", "目录名称", "")
                else {
                    return Ok(());
                };
                FileAction::Mkdir(remote_child(&session.path, &name)?)
            }
            FILE_UPLOAD => {
                let Some(local) = choose_file(self.window, "", false) else {
                    return Ok(());
                };
                let filename = local
                    .file_name()
                    .and_then(|name| name.to_str())
                    .ok_or("文件名无法转换成 UTF-8。")?;
                if !matches!(session.mode, Mode::Sftp)
                    && message(
                        self.window,
                        "确认远端目标",
                        "FTP 服务端可能替换同名文件。是否上传？",
                        MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
                    ) != IDYES
                {
                    return Ok(());
                }
                FileAction::Upload {
                    remote: remote_child(&session.path, filename)?,
                    local,
                }
            }
            FILE_DOWNLOAD => {
                let entry = selected()?;
                if entry.kind != "file" {
                    return Err("请选择一个普通文件。".into());
                }
                let Some(local) = choose_file(self.window, "", true) else {
                    return Ok(());
                };
                FileAction::Download {
                    remote: remote_child(&session.path, &entry.name)?,
                    local,
                }
            }
            _ => return Ok(()),
        };
        self.submit_file(index, action)
    }

    fn submit_file(&mut self, index: usize, action: FileAction) -> Result<(), String> {
        let list_path = match &action {
            FileAction::List(path) => Some(path.to_owned()),
            _ => None,
        };
        let session = &mut self.sessions[index];
        let sent = session
            .connection
            .as_ref()
            .is_some_and(|connection| connection.file(action));
        if !sent {
            return Err("文件操作队列繁忙。".into());
        }
        session.busy = true;
        session.error = false;
        session.status = "正在处理远端文件".into();
        if let Some(path) = list_path {
            session.path = path;
            session.entries.clear();
            if self.current == Some(index) {
                self.render_directory();
            }
        }
        self.sync_actions();
        Ok(())
    }

    fn render_directory(&self) {
        let Some(session) = self.current_session().filter(|session| session.files()) else {
            return;
        };
        set_text(self.file_path, &session.path);
        send(self.file_list, LB_RESETCONTENT, 0, 0);
        for entry in &session.entries {
            self.add_file_entry(entry);
        }
    }

    fn add_file_entry(&self, entry: &RemoteEntry) {
        let kind = match entry.kind {
            "directory" => "目录",
            "symlink" => "链接",
            "file" => "文件",
            _ => "未知",
        };
        let size = entry
            .size
            .map_or_else(String::new, |size| format!(" · {size} B"));
        let label = format!("{kind}    {}{size}", entry.name);
        send(
            self.file_list,
            LB_ADDSTRING,
            0,
            wide(&label).as_ptr() as isize,
        );
    }

    fn poll(&mut self) {
        let mut dirty = false;
        for index in 0..self.sessions.len() {
            for _ in 0..8 {
                let Some(event) = self.sessions[index]
                    .connection
                    .as_ref()
                    .and_then(Connection::poll)
                else {
                    break;
                };
                match event {
                    Event::Trust {
                        endpoint,
                        fingerprint,
                    } => {
                        let body = format!(
                            "{endpoint}\n\n{fingerprint}\n\n请与服务器管理员核对指纹。确认一致后，选择“是”保存信任并继续。是否信任此主机？"
                        );
                        let accepted = message(
                            self.window,
                            "核对 SSH 主机指纹",
                            &body,
                            MB_ICONWARNING | MB_YESNO | MB_DEFBUTTON2,
                        ) == IDYES;
                        let stored = accepted
                            && self
                                .settings_update(|settings| settings.trust(endpoint, fingerprint))
                                .is_ok();
                        if accepted && !stored {
                            message(
                                self.window,
                                "信任记录无法保存",
                                "连接已停止。请检查本地配置文件。",
                                MB_ICONERROR,
                            );
                        }
                        if let Some(connection) = &self.sessions[index].connection {
                            connection.trust(stored);
                        }
                    }
                    Event::Connected { endpoint } => {
                        self.sessions[index].ready = true;
                        self.sessions[index].status = format!("已连接 · {endpoint}");
                        if self.current == Some(index) {
                            unsafe {
                                SetFocus(self.input);
                            }
                        }
                    }
                    Event::Output { text } => {
                        self.sessions[index].transcript.append(&text);
                        dirty |= self.current == Some(index);
                    }
                    Event::Error { message } => {
                        self.sessions[index].error = true;
                        self.sessions[index].status = "连接失败".into();
                        self.sessions[index]
                            .transcript
                            .append(&format!("\r\n{message}\r\n"));
                        dirty |= self.current == Some(index);
                    }
                    Event::Closed => {
                        let session = &mut self.sessions[index];
                        session.connection = None;
                        session.ready = false;
                        session.forward_port = None;
                        if !session.error {
                            session.status = "远端会话已关闭".into();
                        }
                    }
                    Event::FilesReady { endpoint } => {
                        self.sessions[index].ready = true;
                        self.sessions[index].status = format!("已连接 · {endpoint}");
                        let _ = self.submit_file(index, FileAction::List(".".into()));
                    }
                    Event::Directory { entries, .. } => {
                        for entry in entries
                            .into_iter()
                            .take(50_000usize.saturating_sub(self.sessions[index].entries.len()))
                        {
                            if self.current == Some(index) {
                                self.add_file_entry(&entry);
                            }
                            self.sessions[index].entries.push(entry);
                        }
                    }
                    Event::Transfer { bytes, total, .. } => {
                        self.sessions[index].status = total.map_or_else(
                            || format!("已传输 {bytes} B"),
                            |total| format!("已传输 {bytes} / {total} B"),
                        );
                    }
                    Event::FileStatus { message, failed } => {
                        self.sessions[index].status = message;
                        self.sessions[index].error = failed;
                        self.sessions[index].busy = false;
                    }
                    Event::ForwardStatus {
                        local_port,
                        message,
                        failed,
                    } => {
                        self.sessions[index].status = message;
                        self.sessions[index].error = failed;
                        if !failed || local_port.is_some() {
                            self.sessions[index].forward_port = local_port;
                        }
                    }
                }
            }
        }
        if !self.sessions.is_empty() {
            self.render(dirty);
        }
    }

    fn render(&self, content: bool) {
        if let Some(session) = self.current_session() {
            if get_text(self.subtitle) != session.status {
                set_text(self.subtitle, &session.status);
            }
            if content {
                let old_lines = send(self.terminal, EM_GETLINECOUNT, 0, 0);
                let first_line = send(self.terminal, EM_GETFIRSTVISIBLELINE, 0, 0);
                let follow = first_line + self.terminal_size.1 as isize >= old_lines - 2;
                set_text(self.terminal, &session.transcript.render("\r\n"));
                if follow {
                    send(self.terminal, EM_SETSEL, usize::MAX, -1);
                    send(self.terminal, WM_VSCROLL, SB_BOTTOM as usize, 0);
                } else {
                    send(self.terminal, EM_LINESCROLL, 0, first_line);
                }
            }
        }
        self.sync_actions();
    }

    fn sync_actions(&self) {
        let session = self.current_session();
        let files = session.is_some_and(Session::files);
        let enabled = session.is_some_and(|s| s.ready);
        let active = session.is_some_and(|s| s.connection.is_some());
        let forward_label = if session.is_some_and(|s| s.forward_port.is_some()) {
            "停止 SSH 本地转发"
        } else {
            "SSH 本地转发"
        };
        if get_text(self.forward) != forward_label {
            set_text(self.forward, forward_label);
        }
        let title = if files { "远端文件" } else { "SSH 终端" };
        if get_text(self.session_title) != title {
            set_text(self.session_title, title);
        }
        unsafe {
            for hwnd in [self.input, self.send, self.interrupt, self.terminal] {
                ShowWindow(hwnd, if files { SW_HIDE } else { SW_SHOW });
                if hwnd != self.terminal {
                    windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow(
                        hwnd,
                        (enabled && !files).into(),
                    );
                }
            }
            for hwnd in self
                .file_actions
                .into_iter()
                .chain([self.file_path, self.file_list])
            {
                ShowWindow(hwnd, if files { SW_SHOW } else { SW_HIDE });
                windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow(
                    hwnd,
                    (files && enabled && !session.is_some_and(|s| s.busy)).into(),
                );
            }
            windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow(self.stop, active.into());
            windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow(
                self.forward,
                (enabled && !files).into(),
            );
        }
    }

    fn brush(&self, target: HWND, dc: HDC) -> HBRUSH {
        let sidebar = self.labels.contains(&target) || target == self.profiles;
        let (background, foreground, brush) = if target == self.terminal {
            (color::TERMINAL, color::ON_TERMINAL, self.terminal_brush)
        } else if target == self.subtitle && self.current_session().is_some_and(|s| s.error) {
            (color::SURFACE, color::ERROR, self.surface_brush)
        } else if sidebar {
            (
                color::SURFACE_CONTAINER,
                color::ON_SURFACE_VARIANT,
                self.sidebar_brush,
            )
        } else {
            (color::SURFACE, color::ON_SURFACE, self.surface_brush)
        };
        unsafe {
            SetBkColor(dc, background);
            SetTextColor(dc, foreground);
        }
        brush
    }

    fn draw_button(&self, item: &DRAWITEMSTRUCT) {
        let primary = matches!(item.CtlID as i32, CONNECT | SEND);
        let disabled = item.itemState & ODS_DISABLED != 0;
        let selected = item.itemState & ODS_SELECTED != 0;
        let focus = item.itemState & ODS_FOCUS != 0;
        let dc = item.hDC;
        unsafe {
            FillRect(
                dc,
                &item.rcItem,
                if matches!(item.CtlID as i32, CONNECT | SAVE | REMOVE) {
                    self.sidebar_brush
                } else {
                    self.surface_brush
                },
            );
            let background = if disabled {
                color::SURFACE_CONTAINER
            } else if primary && !selected {
                color::PRIMARY
            } else {
                color::SURFACE
            };
            let foreground = if disabled {
                color::ON_SURFACE_VARIANT
            } else if primary && !selected {
                color::ON_PRIMARY
            } else {
                color::PRIMARY
            };
            let brush = CreateSolidBrush(background);
            let pen = CreatePen(
                PS_SOLID,
                self.dp(if focus { 2 } else { 1 }),
                if primary && !disabled {
                    color::PRIMARY
                } else {
                    color::OUTLINE
                },
            );
            let old_brush = SelectObject(dc, brush);
            let old_pen = SelectObject(dc, pen);
            let rect = item.rcItem;
            let diameter = rect.bottom - rect.top;
            RoundRect(
                dc,
                rect.left + 1,
                rect.top + 1,
                rect.right - 1,
                rect.bottom - 1,
                diameter,
                diameter,
            );
            SelectObject(dc, old_brush);
            SelectObject(dc, old_pen);
            DeleteObject(brush);
            DeleteObject(pen);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, foreground);
            let old_font = SelectObject(dc, self.fonts[0]);
            let mut rect = rect;
            let mut text = wide(&get_text(item.hwndItem));
            DrawTextW(
                dc,
                text.as_mut_ptr(),
                -1,
                &mut rect,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
            SelectObject(dc, old_font);
            if focus {
                let mut mark = item.rcItem;
                InflateRect(&mut mark, -5, -5);
                DrawFocusRect(dc, &mark);
            }
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        unsafe {
            for resource in self.fonts.into_iter().chain([
                self.sidebar_brush,
                self.surface_brush,
                self.terminal_brush,
            ]) {
                DeleteObject(resource);
            }
        }
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, event: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let pointer = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut RefCell<App>;
        match event {
            WM_SIZE | WM_DPICHANGED | WM_COMMAND | WM_TIMER | WM_CTLCOLORSTATIC
            | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_DRAWITEM | WM_PAINT
                if !pointer.is_null() =>
            {
                if let Ok(mut app) = (*pointer).try_borrow_mut() {
                    match event {
                        WM_SIZE => app.layout(),
                        WM_DPICHANGED => {
                            let rect = &*(l as *const RECT);
                            SetWindowPos(
                                hwnd,
                                null_mut(),
                                rect.left,
                                rect.top,
                                rect.right - rect.left,
                                rect.bottom - rect.top,
                                SWP_NOZORDER | SWP_NOACTIVATE,
                            );
                            app.update_fonts();
                            app.layout();
                        }
                        WM_COMMAND => {
                            if let Err(error) = app.command((w & 0xffff) as i32, (w >> 16) as u32) {
                                message(hwnd, "无法完成操作", &error, MB_ICONERROR);
                            }
                        }
                        WM_TIMER => app.poll(),
                        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
                            return app.brush(l as HWND, w as HDC) as isize;
                        }
                        WM_DRAWITEM => {
                            app.draw_button(&*(l as *const DRAWITEMSTRUCT));
                            return 1;
                        }
                        WM_PAINT => {
                            let mut paint = PAINTSTRUCT::default();
                            let dc = BeginPaint(hwnd, &mut paint);
                            let mut client = RECT::default();
                            GetClientRect(hwnd, &mut client);
                            FillRect(dc, &client, app.surface_brush);
                            let brush = SelectObject(dc, app.sidebar_brush);
                            let pen = SelectObject(dc, GetStockObject(NULL_PEN));
                            let r = app.sidebar;
                            RoundRect(dc, r.left, r.top, r.right, r.bottom, app.dp(32), app.dp(32));
                            SelectObject(dc, brush);
                            SelectObject(dc, pen);
                            EndPaint(hwnd, &paint);
                        }
                        _ => {}
                    }
                    return 0;
                }
            }
            WM_GETMINMAXINFO => {
                let info = &mut *(l as *mut MINMAXINFO);
                let dpi = (GetDpiForWindow(hwnd) as i32).max(96);
                info.ptMinTrackSize = POINT {
                    x: 720 * dpi / 96,
                    y: 628 * dpi / 96,
                };
                return 0;
            }
            WM_CLOSE if !pointer.is_null() && (*pointer).try_borrow().is_err() => return 0,
            WM_DESTROY => {
                KillTimer(hwnd, TIMER);
                PostQuitMessage(0);
                return 0;
            }
            _ => {}
        }
        DefWindowProcW(hwnd, event, w, l)
    }
}

pub fn run() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(null());
        let class = wide("SshBuildWorkspace");
        let style = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszMenuName: null(),
            ..Default::default()
        };
        if RegisterClassW(&style) == 0 {
            return;
        }
        let hwnd = CreateWindowExW(
            WS_EX_CONTROLPARENT,
            class.as_ptr(),
            wide("SSH Build").as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1050,
            700,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            return;
        }
        let app = Box::new(RefCell::new(App::new(hwnd)));
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, (&*app as *const RefCell<App>) as isize);
        SetTimer(hwnd, TIMER, 40, None);
        ShowWindow(hwnd, SW_SHOW);
        SetFocus(app.borrow().host);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            let input = app.borrow().input;
            if msg.message == WM_KEYDOWN && msg.wParam == 13 && msg.hwnd == input {
                SendMessageW(hwnd, WM_COMMAND, SEND as usize, 0);
            } else if IsDialogMessageW(hwnd, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        drop(app);
    }
}
