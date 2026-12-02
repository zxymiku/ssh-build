use crate::app::color;
use std::num::NonZeroU16;
use std::ptr::null;
use vt100::{Color, Parser, Screen};
use windows_sys::Win32::Foundation::{COLORREF, GlobalFree, HWND, RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::Memory::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

const MAX_INPUT: usize = 64 * 1024;
const SCROLLBACK_LINES: usize = 2048;
const CF_UNICODETEXT: u32 = 13;

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct Point(u16, u16);

fn nonzero(value: u16) -> NonZeroU16 {
    NonZeroU16::new(value).unwrap_or(NonZeroU16::MIN)
}

fn grid_size(screen: &Screen) -> (u16, u16) {
    let (rows, columns) = screen.size();
    (rows.get(), columns.get())
}

#[derive(Default)]
struct Replies(Vec<u8>);

impl vt100::Callbacks for Replies {
    fn unhandled_csi(
        &mut self,
        screen: &mut Screen,
        prefix: Option<u8>,
        intermediate: Option<u8>,
        params: &[&[u16]],
        action: char,
    ) {
        // Answer basic terminal queries locally. Clipboard and window actions are ignored.
        if intermediate.is_some() || self.0.len() >= 4096 {
            return;
        }
        match (prefix, params.first().copied().unwrap_or(&[]), action) {
            (None, [5], 'n') => self.0.extend_from_slice(b"\x1b[0n"),
            (None, [6], 'n') => {
                let (row, col) = screen.cursor_position();
                let col = col.min(screen.size().1.get() - 1);
                self.0
                    .extend_from_slice(format!("\x1b[{};{}R", row + 1, col + 1).as_bytes());
            }
            (None, [] | [0], 'c') => self.0.extend_from_slice(b"\x1b[?1;2c"),
            (Some(b'>'), [] | [0], 'c') => self.0.extend_from_slice(b"\x1b[>0;0;0c"),
            _ => {}
        }
    }
}

pub(crate) struct Terminal {
    parser: Parser<Replies>,
    pending: Vec<u8>,
    selection: Option<(Point, Point)>,
    anchor: Option<Point>,
}

impl Terminal {
    pub(crate) fn new((columns, rows): (u16, u16)) -> Self {
        Self {
            parser: Parser::new_with_callbacks(
                nonzero(rows),
                nonzero(columns),
                SCROLLBACK_LINES,
                Replies::default(),
            ),
            pending: Vec::new(),
            selection: None,
            anchor: None,
        }
    }

    pub(crate) fn screen(&self) -> &Screen {
        self.parser.screen()
    }

    pub(crate) fn process(&mut self, data: &[u8]) {
        self.parser.process(data);
        let replies = &mut self.parser.callbacks_mut().0;
        if replies.len() <= MAX_INPUT.saturating_sub(self.pending.len()) {
            self.pending.append(replies);
        } else {
            replies.clear();
        }
        self.selection = None;
        self.anchor = None;
    }

    pub(crate) fn resize(&mut self, (columns, rows): (u16, u16)) {
        if grid_size(self.screen()) != (rows, columns) {
            self.parser.set_size(nonzero(rows), nonzero(columns));
            self.selection = None;
            self.anchor = None;
        }
    }

    pub(crate) fn queue(&mut self, data: &[u8]) -> bool {
        if data.len() > MAX_INPUT.saturating_sub(self.pending.len()) {
            return false;
        }
        self.pending.extend_from_slice(data);
        self.parser.screen_mut().set_scrollback(0);
        self.selection = None;
        self.anchor = None;
        true
    }

    pub(crate) fn flush(&mut self, connection: &ssh_build_core::Connection) {
        if !self.pending.is_empty() && connection.input(self.pending.clone()) {
            self.pending.clear();
        }
    }

    pub(crate) fn clear_input(&mut self) {
        self.pending.clear();
    }

    pub(crate) fn scroll(&mut self, lines: isize) {
        let next = self.screen().scrollback().saturating_add_signed(lines);
        self.parser.screen_mut().set_scrollback(next);
        self.selection = None;
        self.anchor = None;
    }

    pub(crate) fn begin_selection(&mut self, point: Point) {
        self.anchor = Some(point);
        self.selection = None;
    }

    pub(crate) fn extend_selection(&mut self, point: Point) {
        if let Some(anchor) = self.anchor {
            self.selection = (anchor != point).then_some((anchor.min(point), anchor.max(point)));
        }
    }

    pub(crate) fn end_selection(&mut self) {
        self.anchor = None;
    }

    pub(crate) fn selected_text(&self) -> Option<String> {
        let (start, end) = self.selection?;
        let screen = self.screen();
        let (_, columns) = grid_size(screen);
        let mut result = String::new();
        for row in start.0..=end.0 {
            let first = if row == start.0 { start.1 } else { 0 };
            let last = if row == end.0 { end.1 } else { columns - 1 };
            let mut line = String::new();
            for col in first..=last {
                if let Some(cell) = screen.cell(row, col) {
                    if cell.is_wide_continuation() {
                        if col == first && col > 0 {
                            if let Some(wide) = screen.cell(row, col - 1) {
                                line.push_str(wide.contents());
                            }
                        }
                    } else if cell.has_contents() {
                        line.push_str(cell.contents());
                    } else {
                        line.push(' ');
                    }
                }
            }
            if row != end.0 && !screen.row_wrapped(row) {
                result.push_str(line.trim_end_matches(' '));
                result.push_str("\r\n");
            } else {
                result.push_str(&line);
            }
        }
        Some(result)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Metrics {
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) inset: i32,
    leading: i32,
}

impl Default for Metrics {
    fn default() -> Self {
        Self {
            width: 8,
            height: 18,
            inset: 12,
            leading: 1,
        }
    }
}

impl Metrics {
    pub(crate) fn measure(window: HWND, font: HFONT, inset: i32, leading: i32) -> Self {
        unsafe {
            let dc = GetDC(window);
            if dc.is_null() {
                return Self::default();
            }
            let old = SelectObject(dc, font);
            let mut size = SIZE::default();
            let mut tm = TEXTMETRICW::default();
            GetTextExtentPoint32W(dc, [u16::from(b'M')].as_ptr(), 1, &mut size);
            GetTextMetricsW(dc, &mut tm);
            SelectObject(dc, old);
            ReleaseDC(window, dc);
            Self {
                width: size.cx.max(1),
                height: (tm.tmHeight + leading * 2).max(1),
                inset,
                leading,
            }
        }
    }

    pub(crate) fn size(self, width: i32, height: i32) -> (u16, u16) {
        (
            ((width - self.inset * 2) / self.width).clamp(2, 320) as u16,
            ((height - self.inset * 2) / self.height).clamp(2, 160) as u16,
        )
    }

    pub(crate) fn point(self, lparam: isize, screen: &Screen) -> Point {
        let (rows, columns) = grid_size(screen);
        let x = (lparam as i16) as i32;
        let y = ((lparam >> 16) as i16) as i32;
        Point(
            ((y - self.inset) / self.height).clamp(0, i32::from(rows - 1)) as u16,
            ((x - self.inset) / self.width).clamp(0, i32::from(columns - 1)) as u16,
        )
    }

    pub(crate) fn cursor(self, screen: &Screen) -> (i32, i32) {
        let (row, col) = screen.cursor_position();
        (
            self.inset + i32::from(col.min(screen.size().1.get() - 1)) * self.width,
            self.inset + i32::from(row) * self.height,
        )
    }

    fn rect(self, row: u16, start: u16, end: u16) -> RECT {
        let top = self.inset + i32::from(row) * self.height;
        RECT {
            left: self.inset + i32::from(start) * self.width,
            top,
            right: self.inset + i32::from(end) * self.width,
            bottom: top + self.height,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Ink {
    foreground: COLORREF,
    background: COLORREF,
    bold: bool,
    underline: bool,
}

impl Default for Ink {
    fn default() -> Self {
        Self {
            foreground: color::ON_TERMINAL,
            background: color::TERMINAL,
            bold: false,
            underline: false,
        }
    }
}

impl Ink {
    fn for_cell(cell: &vt100::Cell, selected: bool) -> Self {
        let mut foreground = colorref(cell.fgcolor(), color::ON_TERMINAL);
        let mut background = colorref(cell.bgcolor(), color::TERMINAL);
        if cell.inverse() {
            std::mem::swap(&mut foreground, &mut background);
        }
        if selected {
            foreground = color::ON_PRIMARY_CONTAINER;
            background = color::PRIMARY_CONTAINER;
        }
        Self {
            foreground,
            background,
            bold: cell.bold(),
            underline: cell.underline(),
        }
    }
}

fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    u32::from(r) | u32::from(g) << 8 | u32::from(b) << 16
}

fn colorref(ink: Color, default: COLORREF) -> COLORREF {
    const ANSI: [(u8, u8, u8); 16] = [
        (27, 35, 50),
        (245, 139, 139),
        (137, 213, 169),
        (230, 187, 110),
        (126, 169, 245),
        (201, 156, 233),
        (112, 203, 208),
        (210, 224, 236),
        (105, 121, 146),
        (255, 176, 176),
        (166, 240, 190),
        (255, 223, 155),
        (174, 195, 255),
        (227, 184, 251),
        (160, 243, 244),
        (245, 248, 253),
    ];
    match ink {
        Color::Default => default,
        Color::Rgb(r, g, b) => rgb(r, g, b),
        Color::Idx(i @ 0..=15) => {
            let (r, g, b) = ANSI[usize::from(i)];
            rgb(r, g, b)
        }
        Color::Idx(i @ 16..=231) => {
            let n = i - 16;
            let level = |x| if x == 0 { 0 } else { 55 + 40 * x };
            rgb(level(n / 36), level(n / 6 % 6), level(n % 6))
        }
        Color::Idx(i) => {
            let gray = 8 + 10 * (i - 232);
            rgb(gray, gray, gray)
        }
    }
}

fn fill(dc: HDC, rect: &RECT, background: COLORREF) {
    unsafe {
        SetBkColor(dc, background);
        ExtTextOutW(dc, 0, 0, ETO_OPAQUE, rect, null(), 0, null());
    }
}

pub(crate) fn paint(
    dc: HDC,
    bounds: &RECT,
    terminal: &Terminal,
    metrics: Metrics,
    fonts: [HFONT; 2],
    cursor: bool,
) {
    fill(dc, bounds, color::TERMINAL);
    let screen = terminal.screen();
    let (rows, columns) = grid_size(screen);
    let mut glyphs = Vec::new();
    let mut advances = Vec::new();
    let old_font = unsafe { SelectObject(dc, fonts[0]) };
    let mut bold = false;
    unsafe { SetBkMode(dc, TRANSPARENT as i32) };
    for row in 0..rows {
        if metrics.rect(row, 0, 1).top >= bounds.bottom {
            break;
        }
        let style_at = |col| {
            let point = Point(row, col);
            let selected = terminal
                .selection
                .is_some_and(|(a, b)| a <= point && point <= b);
            Ink::for_cell(
                screen.cell(row, col).expect("point within terminal"),
                selected,
            )
        };
        let mut start = 0;
        // Fill backgrounds first so wide glyphs can span two cells.
        while start < columns {
            let bg = style_at(start).background;
            let mut end = start + 1;
            while end < columns && style_at(end).background == bg {
                end += 1;
            }
            if bg != color::TERMINAL {
                fill(dc, &metrics.rect(row, start, end), bg);
            }
            start = end;
        }
        start = 0;
        while start < columns {
            let Some(cell) = screen.cell(row, start) else {
                start += 1;
                continue;
            };
            if cell.is_wide_continuation() {
                start += 1;
                continue;
            }
            let ink = style_at(start);
            glyphs.clear();
            advances.clear();
            let mut end = start;
            while end < columns {
                let Some(cell) = screen.cell(row, end) else {
                    break;
                };
                let contents = if cell.has_contents() {
                    cell.contents()
                } else {
                    " "
                };
                if end != start
                    && (!contents.is_ascii() || cell.is_wide_continuation() || style_at(end) != ink)
                {
                    break;
                }
                glyphs.extend(contents.encode_utf16());
                end = (end + if cell.is_wide() { 2 } else { 1 }).min(columns);
                if !contents.is_ascii() {
                    break;
                }
                advances.push(metrics.width);
            }
            if ink.bold != bold {
                bold = ink.bold;
                unsafe { SelectObject(dc, fonts[usize::from(bold)]) };
            }
            let rect = metrics.rect(row, start, end);
            unsafe {
                SetTextColor(dc, ink.foreground);
                ExtTextOutW(
                    dc,
                    rect.left,
                    rect.top + metrics.leading,
                    ETO_CLIPPED,
                    &rect,
                    glyphs.as_ptr(),
                    glyphs.len() as u32,
                    if advances.len() == glyphs.len() {
                        advances.as_ptr()
                    } else {
                        null()
                    },
                );
            }
            if ink.underline {
                fill(
                    dc,
                    &RECT {
                        top: rect.bottom - metrics.leading.max(1),
                        ..rect
                    },
                    ink.foreground,
                );
            }
            start = end;
        }
    }
    unsafe { SelectObject(dc, old_font) };
    if cursor && !screen.hide_cursor() && screen.scrollback() == 0 {
        let (x, y) = metrics.cursor(screen);
        fill(
            dc,
            &RECT {
                left: x,
                top: y + metrics.height - 2,
                right: x + metrics.width,
                bottom: y + metrics.height,
            },
            color::PRIMARY,
        );
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Modifiers {
    pub(crate) ctrl: bool,
    pub(crate) shift: bool,
    pub(crate) alt: bool,
}

impl Modifiers {
    pub(crate) fn current() -> Self {
        unsafe {
            Self {
                ctrl: GetKeyState(i32::from(VK_CONTROL)) < 0,
                shift: GetKeyState(i32::from(VK_SHIFT)) < 0,
                alt: GetKeyState(i32::from(VK_MENU)) < 0,
            }
        }
    }
}

pub(crate) fn key_bytes(key: u16, mods: Modifiers, application_cursor: bool) -> Option<Vec<u8>> {
    let modifier = 1 + u8::from(mods.shift) + 2 * u8::from(mods.alt) + 4 * u8::from(mods.ctrl);
    let final_byte = match key {
        VK_UP => 'A',
        VK_DOWN => 'B',
        VK_RIGHT => 'C',
        VK_LEFT => 'D',
        VK_HOME => 'H',
        VK_END => 'F',
        VK_F1 => 'P',
        VK_F2 => 'Q',
        VK_F3 => 'R',
        VK_F4 if !mods.alt => 'S',
        _ => '\0',
    };
    if final_byte != '\0' {
        return Some(if modifier != 1 {
            format!("\x1b[1;{modifier}{final_byte}").into_bytes()
        } else if application_cursor || (VK_F1..=VK_F4).contains(&key) {
            format!("\x1bO{final_byte}").into_bytes()
        } else {
            format!("\x1b[{final_byte}").into_bytes()
        });
    }
    let numeric = match key {
        VK_INSERT => 2,
        VK_DELETE => 3,
        VK_PRIOR => 5,
        VK_NEXT => 6,
        VK_F5 => 15,
        VK_F6 => 17,
        VK_F7 => 18,
        VK_F8 => 19,
        VK_F9 => 20,
        VK_F10 => 21,
        VK_F11 => 23,
        VK_F12 => 24,
        VK_TAB if !mods.ctrl && !mods.alt => {
            return Some(if mods.shift {
                b"\x1b[Z".to_vec()
            } else {
                b"\t".to_vec()
            });
        }
        _ => return None,
    };
    Some(if modifier == 1 {
        format!("\x1b[{numeric}~").into_bytes()
    } else {
        format!("\x1b[{numeric};{modifier}~").into_bytes()
    })
}

pub(crate) fn paste_bytes(text: &str, bracketed: bool) -> Option<Vec<u8>> {
    let mut bytes = if bracketed {
        b"\x1b[200~".to_vec()
    } else {
        Vec::new()
    };
    let suffix: &[u8] = if bracketed { b"\x1b[201~" } else { b"" };
    let mut text = text.chars().peekable();
    while let Some(ch) = text.next() {
        let ch = match ch {
            '\r' | '\n' => {
                if ch == '\r' && text.peek() == Some(&'\n') {
                    text.next();
                }
                if bracketed { '\n' } else { '\r' }
            }
            '\t' => '\t',
            ch if ch.is_control() => continue,
            ch => ch,
        };
        let mut utf8 = [0; 4];
        let data = ch.encode_utf8(&mut utf8).as_bytes();
        if bytes.len() + data.len() + suffix.len() > MAX_INPUT {
            return None;
        }
        bytes.extend_from_slice(data);
    }
    bytes.extend_from_slice(suffix);
    Some(bytes)
}

struct Clipboard;
impl Clipboard {
    fn open(owner: HWND) -> Option<Self> {
        (unsafe { OpenClipboard(owner) } != 0).then_some(Self)
    }
}
impl Drop for Clipboard {
    fn drop(&mut self) {
        unsafe { CloseClipboard() };
    }
}

pub(crate) fn read_clipboard(owner: HWND) -> Option<String> {
    let _clipboard = Clipboard::open(owner)?;
    unsafe {
        let handle = GetClipboardData(CF_UNICODETEXT);
        if handle.is_null() {
            return None;
        }
        let size = (GlobalSize(handle) / 2).min(MAX_INPUT + 1);
        let data = GlobalLock(handle).cast::<u16>();
        if data.is_null() {
            return None;
        }
        let units = std::slice::from_raw_parts(data, size);
        let end = units.iter().position(|u| *u == 0).unwrap_or(units.len());
        let text = String::from_utf16_lossy(&units[..end]);
        GlobalUnlock(handle);
        Some(text)
    }
}

pub(crate) fn write_clipboard(owner: HWND, text: &str) -> bool {
    let Some(_clipboard) = Clipboard::open(owner) else {
        return false;
    };
    let units: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        let handle = GlobalAlloc(GMEM_MOVEABLE, units.len() * 2);
        if handle.is_null() {
            return false;
        }
        let data = GlobalLock(handle).cast::<u16>();
        if data.is_null() {
            GlobalFree(handle);
            return false;
        }
        std::ptr::copy_nonoverlapping(units.as_ptr(), data, units.len());
        GlobalUnlock(handle);
        if EmptyClipboard() == 0 || SetClipboardData(CF_UNICODETEXT, handle).is_null() {
            GlobalFree(handle);
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigation_keys_follow_the_server_mode() {
        let mut terminal = Terminal::new((80, 24));
        let mut plain = Modifiers {
            ctrl: false,
            shift: false,
            alt: false,
        };
        assert_eq!(
            key_bytes(VK_UP, plain, terminal.screen().application_cursor()).unwrap(),
            b"\x1b[A"
        );
        terminal.process(b"\x1b[?1h");
        assert_eq!(
            key_bytes(VK_UP, plain, terminal.screen().application_cursor()).unwrap(),
            b"\x1bOA"
        );
        assert_eq!(key_bytes(VK_TAB, plain, false).unwrap(), b"\t");
        plain.ctrl = true;
        assert_eq!(key_bytes(VK_LEFT, plain, true).unwrap(), b"\x1b[1;5D");
    }

    #[test]
    fn remote_screen_restores_after_fullscreen_application() {
        let mut terminal = Terminal::new((80, 24));
        terminal.process(b"shell $ \x1b[?1049h\x1b[2J\x1b[3;5H\x1b[31m");
        terminal.process("编辑".as_bytes());
        let screen = terminal.screen();
        assert!(screen.alternate_screen());
        assert_eq!(screen.cell(2, 4).unwrap().contents(), "编");
        assert_eq!(screen.cell(2, 4).unwrap().fgcolor(), Color::Idx(1));
        terminal.process(b"\x1b[?1049l");
        assert!(!terminal.screen().alternate_screen());
        assert!(terminal.screen().contents().starts_with("shell $ "));
    }

    #[test]
    fn paste_respects_bracketed_mode_and_protocol_controls() {
        assert!(paste_bytes(&"x".repeat(MAX_INPUT + 1), false).is_none());
        assert_eq!(
            paste_bytes("one\r\ntwo\nthree", false).unwrap(),
            b"one\rtwo\rthree"
        );
        assert_eq!(
            paste_bytes("x\x1b[201~\ny", true).unwrap(),
            b"\x1b[200~x[201~\ny\x1b[201~"
        );
    }
}
