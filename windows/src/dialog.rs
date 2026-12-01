use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetActiveWindow, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

struct Response {
    value: Option<String>,
    input: HWND,
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

unsafe extern "system" fn dialog_proc(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match message {
            WM_COMMAND if matches!((w & 0xffff) as i32, IDOK | IDCANCEL) => {
                let response = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Response;
                if (w & 0xffff) as i32 == IDOK && !response.is_null() {
                    let input = (*response).input;
                    let length = GetWindowTextLengthW(input).clamp(0, 4096);
                    let mut buffer = vec![0; length as usize + 1];
                    let read = GetWindowTextW(input, buffer.as_mut_ptr(), length + 1).max(0);
                    (*response).value = Some(String::from_utf16_lossy(&buffer[..read as usize]));
                }
                DestroyWindow(hwnd);
                0
            }
            _ => DefWindowProcW(hwnd, message, w, l),
        }
    }
}

pub fn prompt(owner: HWND, title: &str, label: &str, initial: &str) -> Option<String> {
    unsafe {
        let module = GetModuleHandleW(null());
        let class_name = wide("SshBuildInputDialog");
        let class = WNDCLASSW {
            lpfnWndProc: Some(dialog_proc),
            hInstance: module,
            lpszClassName: class_name.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: (windows_sys::Win32::Graphics::Gdi::COLOR_WINDOW + 1) as _,
            ..Default::default()
        };
        RegisterClassW(&class);
        let owner_dpi = windows_sys::Win32::UI::HiDpi::GetDpiForWindow(owner).max(96) as i32;
        let dp = |value| value * owner_dpi / 96;
        let mut owner_rect = RECT::default();
        GetWindowRect(owner, &mut owner_rect);
        let width = dp(448);
        let height = dp(168);
        let dialog = CreateWindowExW(
            WS_EX_DLGMODALFRAME | WS_EX_CONTROLPARENT,
            class_name.as_ptr(),
            wide(title).as_ptr(),
            WS_POPUP | WS_CAPTION | WS_SYSMENU,
            (owner_rect.left + owner_rect.right - width) / 2,
            (owner_rect.top + owner_rect.bottom - height) / 2,
            width,
            height,
            owner,
            null_mut(),
            module,
            null(),
        );
        if dialog.is_null() {
            return None;
        }
        let control = |kind: &str, text: &str, id: i32, style, x, y, w, h| {
            let hwnd = CreateWindowExW(
                0,
                wide(kind).as_ptr(),
                wide(text).as_ptr(),
                WS_CHILD | WS_VISIBLE | style,
                dp(x),
                dp(y),
                dp(w),
                dp(h),
                dialog,
                id as usize as HMENU,
                module,
                null(),
            );
            let font = windows_sys::Win32::Graphics::Gdi::GetStockObject(
                windows_sys::Win32::Graphics::Gdi::DEFAULT_GUI_FONT,
            );
            SendMessageW(hwnd, WM_SETFONT, font as usize, 1);
            hwnd
        };
        control("STATIC", label, 0, 0, 16, 12, 408, 22);
        let input = control(
            "EDIT",
            initial,
            10,
            WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
            16,
            39,
            407,
            27,
        );
        control(
            "BUTTON",
            "确定",
            IDOK,
            WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
            260,
            81,
            76,
            34,
        );
        control("BUTTON", "取消", IDCANCEL, WS_TABSTOP, 345, 81, 76, 34);
        let mut response = Response { value: None, input };
        SetWindowLongPtrW(
            dialog,
            GWLP_USERDATA,
            (&mut response as *mut Response) as isize,
        );
        EnableWindow(owner, 0);
        ShowWindow(dialog, SW_SHOW);
        SetFocus(input);
        let mut msg = MSG::default();
        while IsWindow(dialog) != 0 {
            let status = GetMessageW(&mut msg, null_mut(), 0, 0);
            if status <= 0 {
                DestroyWindow(dialog);
                if status == 0 {
                    PostQuitMessage(msg.wParam as i32);
                }
                break;
            }
            if msg.message == WM_KEYDOWN && msg.hwnd == input && matches!(msg.wParam, 13 | 27) {
                SendMessageW(
                    dialog,
                    WM_COMMAND,
                    if msg.wParam == 13 {
                        IDOK as usize
                    } else {
                        IDCANCEL as usize
                    },
                    0,
                );
            } else if IsDialogMessageW(dialog, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        EnableWindow(owner, 1);
        SetActiveWindow(owner);
        response.value
    }
}
