use ssh_build_core::{
    Auth, Connection, Event, FileAction, Mode, Profile, RemoteEntry, Settings, Transcript,
    remote_child, verify_windows_runtime,
};
use std::cell::{Cell, RefCell};
use std::io::Read;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::rc::Rc;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemServices::{SS_CENTER, SS_CENTERIMAGE};
use windows_sys::Win32::UI::Controls::Dialogs::*;
use windows_sys::Win32::UI::Controls::{
    DRAWITEMSTRUCT, EM_GETFIRSTVISIBLELINE, EM_GETLINECOUNT, EM_LINESCROLL, EM_SETCUEBANNER,
    EM_SETLIMITTEXT, EM_SETMARGINS, EM_SETSEL, ODS_COMBOBOXEDIT, ODS_DISABLED, ODS_FOCUS,
    ODS_SELECTED,
};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, GetDpiForWindow,
    SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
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
    logo: HWND,
    title: HWND,
    subtitle: HWND,
    empty_title: HWND,
    empty_hint: HWND,
    saved_hint: HWND,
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
    workspace: RECT,
    field_brush: HBRUSH,
    accent_brush: HBRUSH,
    status_ink: Rc<Cell<COLORREF>>,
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
                WS_TABSTOP
                    | WS_VSCROLL
                    | CBS_DROPDOWNLIST as u32
                    | CBS_OWNERDRAWFIXED as u32
                    | CBS_HASSTRINGS as u32,
            )
        };
        let rows = |id| {
            control(
                "LISTBOX",
                "",
                id,
                WS_TABSTOP
                    | WS_VSCROLL
                    | LBS_NOTIFY as u32
                    | LBS_NOINTEGRALHEIGHT as u32
                    | LBS_OWNERDRAWFIXED as u32
                    | LBS_HASSTRINGS as u32,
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
            logo: control("STATIC", ">_", 0, SS_CENTER | SS_CENTERIMAGE),
            title: label("SSH Build"),
            subtitle: label(status),
            empty_title: control("STATIC", "暂无会话", 0, SS_CENTER | SS_CENTERIMAGE),
            empty_hint: control(
                "STATIC",
                "填写连接信息，或选择已保存的主机。",
                0,
                SS_CENTER | SS_CENTERIMAGE,
            ),
            saved_hint: label("暂无已保存的主机"),
            session_title: label("工作区"),
            labels: [
                label("新建连接"),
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
            profiles: rows(PROFILES),
            sessions_list: list(SESSIONS),
            terminal: control(
                "EDIT",
                "",
                TERMINAL,
                WS_VSCROLL | ES_MULTILINE as u32 | ES_READONLY as u32 | ES_AUTOVSCROLL as u32,
            ),
            input: edit("", INPUT, 0),
            connect: button("连接", CONNECT),
            save: button("保存配置", SAVE),
            send: button("发送", SEND),
            stop: button("断开", STOP),
            interrupt: button("Ctrl+C", INTERRUPT),
            remove: button("删除", REMOVE),
            forward: button("端口转发", FORWARD),
            fonts: [null_mut(); 3],
            protocol: list(PROTOCOL),
            file_path: edit(".", FILE_PATH, 0),
            file_list: rows(FILE_LIST),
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
            workspace: RECT::default(),
            field_brush: unsafe { CreateSolidBrush(color::SURFACE_HIGH) },
            accent_brush: unsafe { CreateSolidBrush(color::PRIMARY_CONTAINER) },
            status_ink: Rc::new(Cell::new(color::ON_SURFACE_VARIANT)),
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
        send(
            app.input,
            EM_SETCUEBANNER,
            0,
            wide("输入命令").as_ptr() as isize,
        );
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
                self.empty_hint,
                self.saved_hint,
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
        for title in [
            self.title,
            self.logo,
            self.labels[0],
            self.session_title,
            self.empty_title,
        ] {
            send(title, WM_SETFONT, fonts[1] as usize, 1);
        }
        for combo in [self.protocol, self.sessions_list] {
            send(combo, CB_SETITEMHEIGHT, usize::MAX, self.dp(28) as isize);
            send(combo, CB_SETITEMHEIGHT, 0, self.dp(32) as isize);
        }
        for list in [self.profiles, self.file_list] {
            send(list, LB_SETITEMHEIGHT, 0, self.dp(32) as isize);
        }
        for edit in [
            self.host,
            self.port,
            self.user,
            self.secret,
            self.key,
            self.input,
            self.file_path,
        ] {
            let pad = self.dp(8);
            send(
                edit,
                EM_SETMARGINS,
                (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize,
                (pad << 16 | pad) as isize,
            );
        }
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
        let mut client = RECT::default();
        unsafe { GetClientRect(self.window, &mut client) };
        let width = client.right * 96 / self.dpi;
        let height = client.bottom * 96 / self.dpi;
        let left = 20;
        let top = 72;
        let side = (width / 3).clamp(284, 324);
        let right = left + side + 16;
        let x = left + 16;
        let col = side - 32;
        let work_x = right + 16;
        let work_w = (width - work_x - 36).max(1);
        let footer = (height - 72).max(330);
        let body_top = 195;
        let body_height = footer - body_top - 12;
        let dpi = self.dpi;
        let scale = |value| value * dpi / 96;
        let place = |hwnd, x, y, w: i32, h: i32| unsafe {
            MoveWindow(
                hwnd,
                scale(x),
                scale(y),
                scale(w.max(1)),
                scale(h.max(1)),
                0,
            )
        };

        place(self.logo, left, 18, 40, 36);
        place(self.title, left + 52, 21, 250, 34);
        self.sidebar = RECT {
            left: self.dp(left),
            top: self.dp(top),
            right: self.dp(left + side),
            bottom: self.dp(height - 20),
        };
        self.workspace = RECT {
            left: self.dp(right),
            top: self.dp(top),
            right: self.dp(width - 20),
            bottom: self.dp(height - 20),
        };

        place(self.labels[0], x, 91, col - 122, 33);
        place(self.protocol, x + col - 112, 90, 112, 224);
        let host_width = col - 82;
        place(self.labels[1], x, 139, host_width, 21);
        place(self.labels[2], x + host_width + 10, 139, 72, 21);
        place(self.host, x, 161, host_width, 33);
        place(self.port, x + host_width + 10, 161, 72, 33);
        let field_step = if height < 630 { 60 } else { 68 };
        for (label, field, y) in [
            (self.labels[3], self.user, 207),
            (self.labels[4], self.secret, 207 + field_step),
            (self.labels[5], self.key, 207 + field_step * 2),
        ] {
            place(label, x, y, col, 20);
            place(field, x, y + 22, col, 33);
        }
        let actions_top = 213 + field_step * 3;
        let list_top = actions_top + 102;
        place(self.connect, x, actions_top, col - 100, 42);
        place(self.save, x + col - 90, actions_top, 90, 42);
        place(self.labels[6], x, actions_top + 66, col - 84, 24);
        place(self.remove, x + col - 70, actions_top + 57, 70, 34);
        place(self.profiles, x, list_top, col, height - list_top - 36);
        place(self.saved_hint, x + 12, list_top + 10, col - 24, 24);

        place(self.session_title, work_x, 90, work_w - 194, 35);
        place(self.forward, work_x + work_w - 184, 89, 106, 37);
        place(self.stop, work_x + work_w - 68, 89, 68, 37);
        place(self.subtitle, work_x, 127, work_w, 22);
        place(self.sessions_list, work_x, 154, work_w, 215);

        place(
            self.empty_title,
            work_x,
            body_top + body_height / 2 - 46,
            work_w,
            38,
        );
        place(
            self.empty_hint,
            work_x,
            body_top + body_height / 2,
            work_w,
            32,
        );
        place(self.terminal, work_x, body_top, work_w, body_height);
        place(self.input, work_x, footer + 3, work_w - 156, 35);
        place(self.send, work_x + work_w - 146, footer, 66, 41);
        place(self.interrupt, work_x + work_w - 72, footer, 72, 41);

        place(self.file_path, work_x, body_top + 2, work_w - 110, 34);
        place(
            self.file_actions[0],
            work_x + work_w - 100,
            body_top,
            100,
            38,
        );
        place(
            self.file_list,
            work_x,
            body_top + 48,
            work_w,
            body_height - 48,
        );
        for (index, offset) in [0, 106, 188].into_iter().enumerate() {
            place(
                self.file_actions[index + 1],
                work_x + offset,
                footer,
                if index == 0 { 96 } else { 72 },
                41,
            );
        }

        let size = (
            ((work_w - 24) / 8).max(1) as u16,
            (body_height / 18).max(1) as u16,
        );
        if self.terminal_size != size {
            self.terminal_size = size;
            if let Some(connection) = self.current_session().and_then(|s| s.connection.as_ref()) {
                connection.resize(size.0, size.1);
            }
        }
        unsafe {
            RedrawWindow(
                self.window,
                null(),
                null_mut(),
                RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
            );
        }
    }

    fn current_session(&self) -> Option<&Session> {
        self.current.and_then(|i| self.sessions.get(i))
    }

    fn reload_profiles(&self) {
        send(self.profiles, LB_RESETCONTENT, 0, 0);
        for profile in &self.settings.profiles {
            let title = format!(
                "{} · {}@{}",
                profile.mode.label(),
                profile.user,
                profile.endpoint()
            );
            send(
                self.profiles,
                LB_ADDSTRING,
                0,
                wide(&title).as_ptr() as isize,
            );
        }
        unsafe {
            ShowWindow(
                self.saved_hint,
                if self.settings.profiles.is_empty() {
                    SW_SHOW
                } else {
                    SW_HIDE
                },
            );
            EnableWindow(self.remove, 0);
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
        verify_windows_runtime(profile.mode)?;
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
                let index = send(self.profiles, LB_GETCURSEL, 0, 0) as usize;
                if let Some(profile) = self.settings.profiles.get(index).cloned() {
                    self.settings_update(|settings| {
                        settings.profiles.retain(|entry| entry != &profile);
                        Ok(())
                    })?;
                    self.reload_profiles();
                    set_text(self.subtitle, "已删除连接配置");
                }
            }
            PROFILES if notification == LBN_SELCHANGE => {
                if let Some(profile) =
                    self.settings
                        .profiles
                        .get(send(self.profiles, LB_GETCURSEL, 0, 0) as usize)
                {
                    unsafe { EnableWindow(self.remove, 1) };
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
        let mut changed = false;
        for index in 0..self.sessions.len() {
            for _ in 0..8 {
                let Some(event) = self.sessions[index]
                    .connection
                    .as_ref()
                    .and_then(Connection::poll)
                else {
                    break;
                };
                changed |= self.current == Some(index);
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
        if changed {
            self.render(dirty);
        }
    }

    fn render(&self, content: bool) {
        if let Some(session) = self.current_session() {
            let ink = if session.error {
                color::ERROR
            } else if session.ready {
                color::SUCCESS
            } else {
                color::ON_SURFACE_VARIANT
            };
            if self.status_ink.replace(ink) != ink {
                unsafe { InvalidateRect(self.subtitle, null(), 1) };
            }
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
            "停止转发"
        } else {
            "端口转发"
        };
        if get_text(self.forward) != forward_label {
            set_text(self.forward, forward_label);
        }
        let title = if files {
            "远端文件"
        } else if session.is_some() {
            "SSH 终端"
        } else {
            "工作区"
        };
        if get_text(self.session_title) != title {
            set_text(self.session_title, title);
        }
        unsafe {
            for hwnd in [self.empty_title, self.empty_hint] {
                ShowWindow(hwnd, if session.is_none() { SW_SHOW } else { SW_HIDE });
            }
            ShowWindow(
                self.sessions_list,
                if session.is_some() { SW_SHOW } else { SW_HIDE },
            );
            for hwnd in [self.input, self.send, self.interrupt, self.terminal] {
                ShowWindow(
                    hwnd,
                    if session.is_none() || files {
                        SW_HIDE
                    } else {
                        SW_SHOW
                    },
                );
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
            ShowWindow(self.stop, if session.is_some() { SW_SHOW } else { SW_HIDE });
            ShowWindow(
                self.forward,
                if session.is_some() && !files {
                    SW_SHOW
                } else {
                    SW_HIDE
                },
            );
            EnableWindow(self.stop, active.into());
            windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow(
                self.forward,
                (enabled && !files).into(),
            );
        }
    }

    fn paint_workspace(&self, dc: HDC) {
        unsafe {
            let mut client = RECT::default();
            GetClientRect(self.window, &mut client);
            FillRect(dc, &client, self.surface_brush);
        }
        self.paint_panel(dc, self.sidebar);
        self.paint_panel(dc, self.workspace);
    }

    fn paint_panel(&self, dc: HDC, rect: RECT) {
        unsafe {
            let pen = CreatePen(PS_SOLID, 1, color::DIVIDER);
            let old_brush = SelectObject(dc, self.sidebar_brush);
            let old_pen = SelectObject(dc, pen);
            RoundRect(
                dc,
                rect.left,
                rect.top,
                rect.right,
                rect.bottom,
                self.dp(28),
                self.dp(28),
            );
            SelectObject(dc, old_brush);
            SelectObject(dc, old_pen);
            DeleteObject(pen);
        }
    }

    fn draw_caption(&self, dc: HDC, value: &str, mut rect: RECT, ink: COLORREF, align: u32) {
        unsafe {
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, ink);
            let old_font = SelectObject(dc, self.fonts[0]);
            DrawTextW(
                dc,
                wide(value).as_mut_ptr(),
                -1,
                &mut rect,
                align | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
            );
            SelectObject(dc, old_font);
        }
    }

    fn draw_choice(&self, item: &DRAWITEMSTRUCT) {
        let combo = matches!(item.CtlID as i32, PROTOCOL | SESSIONS);
        let selected = item.itemState & ODS_SELECTED != 0 && item.itemState & ODS_COMBOBOXEDIT == 0;
        let rect = item.rcItem;
        unsafe {
            FillRect(
                item.hDC,
                &rect,
                if selected {
                    self.accent_brush
                } else {
                    self.field_brush
                },
            );
        }
        if item.itemID == u32::MAX {
            return;
        }
        let index = item.itemID as usize;
        let (text_len, text) = if combo {
            (CB_GETLBTEXTLEN, CB_GETLBTEXT)
        } else {
            (LB_GETTEXTLEN, LB_GETTEXT)
        };
        let len = send(item.hwndItem, text_len, index, 0);
        if len < 0 {
            return;
        }
        let mut value = vec![0u16; len as usize + 1];
        let len = send(item.hwndItem, text, index, value.as_mut_ptr() as isize);
        if len < 0 {
            return;
        }
        let mut text_rect = rect;
        text_rect.left += self.dp(12);
        text_rect.right -= self.dp(8);
        self.draw_caption(
            item.hDC,
            &String::from_utf16_lossy(&value[..len as usize]),
            text_rect,
            if selected {
                color::ON_PRIMARY_CONTAINER
            } else {
                color::ON_SURFACE
            },
            DT_LEFT,
        );
        if item.itemState & ODS_FOCUS != 0 {
            unsafe { DrawFocusRect(item.hDC, &rect) };
        }
    }

    fn draw_button(&self, item: &DRAWITEMSTRUCT) {
        let primary = matches!(item.CtlID as i32, CONNECT | SEND | FILE_UPLOAD);
        let disabled = item.itemState & ODS_DISABLED != 0;
        let pressed = item.itemState & ODS_SELECTED != 0;
        let focus = item.itemState & ODS_FOCUS != 0;
        let (background, foreground) = if disabled {
            (color::SURFACE_CONTAINER, color::ON_SURFACE_VARIANT)
        } else if pressed {
            (color::PRIMARY_CONTAINER, color::ON_PRIMARY_CONTAINER)
        } else if primary {
            (color::PRIMARY, color::ON_PRIMARY)
        } else {
            (color::SURFACE_HIGH, color::ON_SURFACE)
        };
        let dc = item.hDC;
        let rect = item.rcItem;
        unsafe {
            FillRect(dc, &rect, self.sidebar_brush);
            let brush = CreateSolidBrush(background);
            let pen = CreatePen(
                PS_SOLID,
                self.dp(if focus { 2 } else { 1 }),
                if focus || (primary && !disabled) {
                    color::PRIMARY
                } else {
                    color::DIVIDER
                },
            );
            let old_brush = SelectObject(dc, brush);
            let old_pen = SelectObject(dc, pen);
            let radius = self.dp(20);
            RoundRect(
                dc,
                rect.left + 1,
                rect.top + 1,
                rect.right - 1,
                rect.bottom - 1,
                radius,
                radius,
            );
            SelectObject(dc, old_brush);
            SelectObject(dc, old_pen);
            DeleteObject(brush);
            DeleteObject(pen);
        }
        self.draw_caption(dc, &get_text(item.hwndItem), rect, foreground, DT_CENTER);
    }
}

impl Drop for App {
    fn drop(&mut self) {
        unsafe {
            for resource in self.fonts.into_iter().chain([
                self.sidebar_brush,
                self.surface_brush,
                self.field_brush,
                self.accent_brush,
                self.terminal_brush,
            ]) {
                DeleteObject(resource);
            }
        }
    }
}

struct WindowState {
    app: RefCell<App>,
    palette: ControlPalette,
}

struct ControlPalette {
    title: HWND,
    logo: HWND,
    subtitle: HWND,
    terminal: HWND,
    saved_hint: HWND,
    fields: [HWND; 11],
    captions: [HWND; 7],
    status_ink: Rc<Cell<COLORREF>>,
    terminal_brush: HBRUSH,
    surface_brush: HBRUSH,
    accent_brush: HBRUSH,
    field_brush: HBRUSH,
    sidebar_brush: HBRUSH,
}

impl ControlPalette {
    fn new(app: &App) -> Self {
        Self {
            title: app.title,
            logo: app.logo,
            subtitle: app.subtitle,
            terminal: app.terminal,
            saved_hint: app.saved_hint,
            fields: [
                app.host,
                app.port,
                app.user,
                app.secret,
                app.key,
                app.file_path,
                app.input,
                app.profiles,
                app.file_list,
                app.sessions_list,
                app.protocol,
            ],
            captions: [
                app.empty_hint,
                app.labels[1],
                app.labels[2],
                app.labels[3],
                app.labels[4],
                app.labels[5],
                app.labels[6],
            ],
            status_ink: Rc::clone(&app.status_ink),
            terminal_brush: app.terminal_brush,
            surface_brush: app.surface_brush,
            accent_brush: app.accent_brush,
            field_brush: app.field_brush,
            sidebar_brush: app.sidebar_brush,
        }
    }

    fn brush(&self, target: HWND, dc: HDC) -> HBRUSH {
        let (background, foreground, brush) = if target == self.terminal {
            (color::TERMINAL, color::ON_TERMINAL, self.terminal_brush)
        } else if target == self.title {
            (color::SURFACE, color::ON_SURFACE, self.surface_brush)
        } else if target == self.logo {
            (
                color::PRIMARY_CONTAINER,
                color::ON_PRIMARY_CONTAINER,
                self.accent_brush,
            )
        } else if target == self.saved_hint || self.fields.contains(&target) {
            (color::SURFACE_HIGH, color::ON_SURFACE, self.field_brush)
        } else {
            let foreground = if target == self.subtitle {
                self.status_ink.get()
            } else if self.captions.contains(&target) {
                color::ON_SURFACE_VARIANT
            } else {
                color::ON_SURFACE
            };
            (color::SURFACE_CONTAINER, foreground, self.sidebar_brush)
        };
        unsafe {
            SetBkColor(dc, background);
            SetTextColor(dc, foreground);
        }
        brush
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, event: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let pointer = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const WindowState;
        match event {
            // Native controls may request their colors while a command is updating their text.
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX if !pointer.is_null() => {
                return (*pointer).palette.brush(l as HWND, w as HDC) as isize;
            }
            WM_SIZE | WM_DPICHANGED | WM_COMMAND | WM_TIMER | WM_DRAWITEM | WM_PAINT
            | WM_PRINTCLIENT
                if !pointer.is_null() =>
            {
                if let Ok(mut app) = (*pointer).app.try_borrow_mut() {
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
                            let result = app.command((w & 0xffff) as i32, (w >> 16) as u32);
                            drop(app);
                            if let Err(error) = result {
                                message(hwnd, "无法完成操作", &error, MB_ICONERROR);
                            }
                        }
                        WM_TIMER => app.poll(),
                        WM_DRAWITEM => {
                            let item = &*(l as *const DRAWITEMSTRUCT);
                            if matches!(
                                item.CtlID as i32,
                                PROFILES | FILE_LIST | PROTOCOL | SESSIONS
                            ) {
                                app.draw_choice(item);
                            } else {
                                app.draw_button(item);
                            }
                            return 1;
                        }
                        WM_PAINT => {
                            let mut paint = PAINTSTRUCT::default();
                            let dc = BeginPaint(hwnd, &mut paint);
                            app.paint_workspace(dc);
                            EndPaint(hwnd, &paint);
                        }
                        WM_PRINTCLIENT => app.paint_workspace(w as HDC),
                        _ => {}
                    }
                    return 0;
                }
            }
            WM_GETMINMAXINFO => {
                let info = &mut *(l as *mut MINMAXINFO);
                let dpi = (GetDpiForWindow(hwnd) as i32).max(96);
                info.ptMinTrackSize = POINT {
                    x: 776 * dpi / 96,
                    y: 630 * dpi / 96,
                };
                return 0;
            }
            WM_CLOSE if !pointer.is_null() && (*pointer).app.try_borrow().is_err() => return 0,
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
        let dpi = GetDpiForSystem().max(96) as i32;
        let mut area = RECT::default();
        let (mut width, mut height) = (1140 * dpi / 96, 760 * dpi / 96);
        if SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut area as *mut RECT).cast(), 0) != 0 {
            width = width.min(area.right - area.left);
            height = height.min(area.bottom - area.top);
        }
        let hwnd = CreateWindowExW(
            WS_EX_CONTROLPARENT,
            class.as_ptr(),
            wide("SSH Build").as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            width,
            height,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            return;
        }
        for (attribute, value) in [
            (DWMWA_CAPTION_COLOR, color::SURFACE),
            (DWMWA_TEXT_COLOR, color::ON_SURFACE),
        ] {
            DwmSetWindowAttribute(
                hwnd,
                attribute as u32,
                (&value as *const COLORREF).cast(),
                std::mem::size_of::<COLORREF>() as u32,
            );
        }
        let app = App::new(hwnd);
        let state = Box::new(WindowState {
            palette: ControlPalette::new(&app),
            app: RefCell::new(app),
        });
        SetWindowLongPtrW(
            hwnd,
            GWLP_USERDATA,
            (&*state as *const WindowState) as isize,
        );
        SetTimer(hwnd, TIMER, 40, None);
        ShowWindow(hwnd, SW_SHOW);
        RedrawWindow(
            hwnd,
            null(),
            null_mut(),
            RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
        );
        SetFocus(state.app.borrow().host);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            let input = state.app.borrow().input;
            if msg.message == WM_KEYDOWN && msg.wParam == 13 && msg.hwnd == input {
                SendMessageW(hwnd, WM_COMMAND, SEND as usize, 0);
            } else if IsDialogMessageW(hwnd, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        drop(state);
    }
}
