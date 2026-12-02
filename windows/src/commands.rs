use crate::app::color;
use crate::command_store::{self, Store};
use std::cell::RefCell;
use std::path::Path;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{
    DRAWITEMSTRUCT, EM_SETLIMITTEXT, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED,
};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetFocus, IsWindowEnabled, SetActiveWindow, SetFocus, VK_DOWN, VK_ESCAPE,
    VK_RETURN, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const FILTER: i32 = 201;
const LIST: i32 = 202;
const LABEL: i32 = 203;
const COMMAND: i32 = 204;
const NEW: i32 = 205;
const SAVE: i32 = 206;
const DELETE: i32 = 207;
const INSERT: i32 = 208;
const CLOSE: i32 = 209;

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

fn text(window: HWND) -> String {
    unsafe {
        let mut value = vec![0; GetWindowTextLengthW(window).max(0) as usize + 1];
        let count = GetWindowTextW(window, value.as_mut_ptr(), value.len() as i32).max(0);
        String::from_utf16_lossy(&value[..count as usize])
    }
}

fn set_text(window: HWND, value: &str) {
    unsafe { SetWindowTextW(window, wide(value).as_ptr()) };
}

fn message(window: HWND, id: u32, w: usize, l: isize) -> isize {
    unsafe { SendMessageW(window, id, w, l) }
}

struct Palette {
    store: Store,
    display: Vec<usize>,
    editing: Option<usize>,
    result: Option<String>,
    can_insert: bool,
    window: HWND,
    query: HWND,
    list: HWND,
    label: HWND,
    command: HWND,
    delete: HWND,
    insert: HWND,
}

impl Palette {
    fn refresh(&mut self, prefer: Option<usize>) {
        self.display = command_store::matches(&self.store.entries, &text(self.query));
        message(self.list, LB_RESETCONTENT, 0, 0);
        for index in &self.display {
            let favorite = &self.store.entries[*index];
            let row = format!("{}    ·    {}", favorite.label, favorite.command);
            message(self.list, LB_ADDSTRING, 0, wide(&row).as_ptr() as isize);
        }
        let row =
            prefer.and_then(|index| self.display.iter().position(|visible| *visible == index));
        message(self.list, LB_SETCURSEL, row.unwrap_or(0), 0);
        self.select();
    }

    fn select(&mut self) {
        let row = message(self.list, LB_GETCURSEL, 0, 0) as usize;
        self.editing = self.display.get(row).copied();
        if let Some(index) = self.editing {
            let favorite = &self.store.entries[index];
            set_text(self.label, &favorite.label);
            set_text(self.command, &favorite.command);
        } else {
            set_text(self.label, "");
            set_text(self.command, "");
        }
        unsafe {
            EnableWindow(self.delete, self.editing.is_some().into());
            EnableWindow(
                self.insert,
                (self.can_insert && self.editing.is_some()).into(),
            );
        }
    }

    fn move_selection(&mut self, step: isize) {
        if self.display.is_empty() {
            return;
        }
        let row = message(self.list, LB_GETCURSEL, 0, 0);
        let next = (row + step).clamp(0, self.display.len() as isize - 1);
        message(self.list, LB_SETCURSEL, next as usize, 0);
        self.select();
    }

    fn action(&mut self, id: i32, notification: u32) -> Result<(), String> {
        match id {
            FILTER if notification == EN_CHANGE => self.refresh(self.editing),
            LIST if notification == LBN_SELCHANGE => self.select(),
            LIST if notification == LBN_DBLCLK => {
                self.select();
                self.insert();
            }
            NEW => {
                message(self.list, LB_SETCURSEL, usize::MAX, 0);
                self.select();
                unsafe { SetFocus(self.label) };
            }
            SAVE => {
                let index =
                    self.store
                        .save(self.editing, &text(self.label), &text(self.command))?;
                set_text(self.query, "");
                self.refresh(Some(index));
            }
            DELETE => {
                if let Some(index) = self.editing {
                    self.store.remove(index)?;
                    self.refresh(Some(index));
                }
            }
            INSERT => self.insert(),
            _ => {}
        }
        Ok(())
    }

    fn insert(&mut self) {
        if let Some(index) = self.editing.filter(|_| self.can_insert) {
            self.result = Some(self.store.entries[index].command.clone());
            unsafe { DestroyWindow(self.window) };
        }
    }
}

struct Theme {
    background: HBRUSH,
    field: HBRUSH,
    primary: HBRUSH,
    selected: HBRUSH,
    font: HFONT,
}

impl Drop for Theme {
    fn drop(&mut self) {
        for handle in [
            self.background,
            self.field,
            self.primary,
            self.selected,
            self.font,
        ] {
            unsafe { DeleteObject(handle) };
        }
    }
}

impl Theme {
    fn button(&self, button: &DRAWITEMSTRUCT) {
        let active = button.itemState & ODS_DISABLED == 0;
        let focused = button.itemState & ODS_FOCUS != 0;
        let (brush, ink) = if !active {
            (self.background, color::ON_SURFACE_VARIANT)
        } else if button.itemState & ODS_SELECTED != 0 {
            (self.selected, color::ON_PRIMARY_CONTAINER)
        } else if button.CtlID as i32 == INSERT {
            (self.primary, color::ON_PRIMARY)
        } else {
            (self.field, color::ON_SURFACE)
        };
        let mut rect = button.rcItem;
        unsafe {
            FillRect(button.hDC, &rect, brush);
            SetBkMode(button.hDC, TRANSPARENT as i32);
            SetTextColor(button.hDC, ink);
            let previous = SelectObject(button.hDC, self.font);
            DrawTextW(
                button.hDC,
                wide(&text(button.hwndItem)).as_mut_ptr(),
                -1,
                &mut rect,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
            SelectObject(button.hDC, previous);
            if focused {
                InflateRect(&mut rect, -3, -3);
                DrawFocusRect(button.hDC, &rect);
            }
        }
    }
}

struct State {
    palette: RefCell<Palette>,
    theme: Theme,
}

unsafe extern "system" fn procedure(hwnd: HWND, event: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let pointer = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const State;
        if let Some(state) = pointer.as_ref() {
            match event {
                WM_COMMAND => {
                    let id = (w & 0xffff) as i32;
                    if id == CLOSE {
                        DestroyWindow(hwnd);
                    } else if let Ok(mut palette) = state.palette.try_borrow_mut() {
                        let result = palette.action(id, (w >> 16) as u32);
                        drop(palette);
                        if let Err(error) = result {
                            MessageBoxW(
                                hwnd,
                                wide(&error).as_ptr(),
                                wide("常用命令").as_ptr(),
                                MB_OK | MB_ICONERROR,
                            );
                        }
                    }
                    return 0;
                }
                WM_ERASEBKGND => {
                    let mut client = RECT::default();
                    GetClientRect(hwnd, &mut client);
                    FillRect(w as HDC, &client, state.theme.background);
                    return 1;
                }
                WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
                    let (background, brush) = if event == WM_CTLCOLORSTATIC {
                        (color::SURFACE, state.theme.background)
                    } else {
                        (color::SURFACE_HIGH, state.theme.field)
                    };
                    SetBkColor(w as HDC, background);
                    SetTextColor(w as HDC, color::ON_SURFACE);
                    return brush as LRESULT;
                }
                WM_DRAWITEM if l != 0 => {
                    state.theme.button(&*(l as *const DRAWITEMSTRUCT));
                    return 1;
                }
                WM_NCDESTROY => {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                }
                _ => {}
            }
        }
        DefWindowProcW(hwnd, event, w, l)
    }
}

pub(crate) fn show(owner: HWND, path: &Path, can_insert: bool) -> Result<Option<String>, String> {
    let store = Store::open(path)?;
    unsafe {
        let instance = GetModuleHandleW(null());
        let class_name = wide("SshBuildCommandPalette");
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            lpszClassName: class_name.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        };
        RegisterClassW(&class);
        let dpi = GetDpiForWindow(owner).max(96) as i32;
        let dp = |value: i32| value * dpi / 96;
        let mut parent = RECT::default();
        GetWindowRect(owner, &mut parent);
        let width = dp(630);
        let height = dp(454);
        let window = CreateWindowExW(
            WS_EX_DLGMODALFRAME | WS_EX_CONTROLPARENT,
            class_name.as_ptr(),
            wide("常用命令").as_ptr(),
            WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN,
            (parent.left + parent.right - width) / 2,
            (parent.top + parent.bottom - height) / 2,
            width,
            height,
            owner,
            null_mut(),
            instance,
            null(),
        );
        if window.is_null() {
            return Err("无法打开常用命令窗口。".into());
        }
        for (attribute, ink) in [
            (DWMWA_CAPTION_COLOR, color::SURFACE),
            (DWMWA_TEXT_COLOR, color::ON_SURFACE),
        ] {
            DwmSetWindowAttribute(
                window,
                attribute as u32,
                (&ink as *const COLORREF).cast(),
                4,
            );
        }
        let font = CreateFontW(
            -dp(15),
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            u32::from(DEFAULT_CHARSET),
            0,
            0,
            5,
            0,
            wide("Segoe UI").as_ptr(),
        );
        let theme = Theme {
            background: CreateSolidBrush(color::SURFACE),
            field: CreateSolidBrush(color::SURFACE_HIGH),
            primary: CreateSolidBrush(color::PRIMARY),
            selected: CreateSolidBrush(color::PRIMARY_CONTAINER),
            font,
        };
        let control =
            |kind: &str, value: &str, id: i32, style: u32, bounds: (i32, i32, i32, i32)| {
                let (x, y, width, height) = bounds;
                let child = CreateWindowExW(
                    0,
                    wide(kind).as_ptr(),
                    wide(value).as_ptr(),
                    WS_VISIBLE | WS_CHILD | style,
                    dp(x),
                    dp(y),
                    dp(width),
                    dp(height),
                    window,
                    id as usize as HMENU,
                    instance,
                    null(),
                );
                message(child, WM_SETFONT, font as usize, 0);
                child
            };
        let edit = |id, y, limit| {
            let child = control(
                "EDIT",
                "",
                id,
                WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL as u32,
                (72, y, 522, 34),
            );
            message(child, EM_SETLIMITTEXT, limit, 0);
            child
        };
        let label = |value, y| control("STATIC", value, 0, 0, (18, y, 50, 24));
        label("搜索", 20);
        let query = edit(FILTER, 12, 256);
        let list = control(
            "LISTBOX",
            "",
            LIST,
            WS_TABSTOP | WS_BORDER | WS_VSCROLL | LBS_NOTIFY as u32 | LBS_NOINTEGRALHEIGHT as u32,
            (18, 58, 576, 202),
        );
        label("名称", 284);
        let name = edit(LABEL, 275, command_store::MAX_LABEL * 2);
        label("命令", 328);
        let command = edit(COMMAND, 319, command_store::MAX_COMMAND);

        let button = |value, id, x, w| {
            control(
                "BUTTON",
                value,
                id,
                WS_TABSTOP | BS_OWNERDRAW as u32,
                (x, 367, w, 34),
            )
        };
        button("新增", NEW, 18, 64);
        button("保存", SAVE, 90, 64);
        let delete = button("删除", DELETE, 162, 64);
        let insert = button("填入终端", INSERT, 404, 110);
        button("关闭", CLOSE, 522, 72);
        let state = Box::new(State {
            palette: RefCell::new(Palette {
                store,
                display: Vec::new(),
                editing: None,
                result: None,
                can_insert,
                window,
                query,
                list,
                label: name,
                command,
                delete,
                insert,
            }),
            theme,
        });
        SetWindowLongPtrW(window, GWLP_USERDATA, (&*state as *const State) as isize);
        state.palette.borrow_mut().refresh(None);
        let focus = GetFocus();
        EnableWindow(owner, 0);
        ShowWindow(window, SW_SHOW);
        SetFocus(query);
        let mut msg = MSG::default();
        while IsWindow(window) != 0 {
            let status = GetMessageW(&mut msg, null_mut(), 0, 0);
            if status <= 0 {
                DestroyWindow(window);
                if status == 0 {
                    PostQuitMessage(msg.wParam as i32);
                }
                break;
            }
            if msg.message == WM_KEYDOWN && IsChild(window, msg.hwnd) != 0 {
                let key = msg.wParam as u16;
                if key == VK_ESCAPE {
                    DestroyWindow(window);
                    continue;
                }
                if msg.hwnd == query && matches!(key, VK_UP | VK_DOWN) {
                    state
                        .palette
                        .borrow_mut()
                        .move_selection(if key == VK_UP { -1 } else { 1 });
                    continue;
                }
                if key == VK_RETURN {
                    let action = if msg.hwnd == query || msg.hwnd == list {
                        INSERT
                    } else if msg.hwnd == name || msg.hwnd == command {
                        SAVE
                    } else {
                        GetDlgCtrlID(msg.hwnd)
                    };
                    if matches!(action, NEW | SAVE | DELETE | INSERT | CLOSE)
                        && IsWindowEnabled(GetDlgItem(window, action)) != 0
                    {
                        message(window, WM_COMMAND, action as usize, 0);
                    }
                    continue;
                }
            }
            if IsDialogMessageW(window, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        EnableWindow(owner, 1);
        SetActiveWindow(owner);
        if IsWindow(focus) != 0 {
            SetFocus(focus);
        }
        let result = state.palette.borrow_mut().result.take();
        Ok(result)
    }
}
