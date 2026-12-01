use std::collections::VecDeque;

const MAX_LINES: usize = 5000;
const MAX_COLUMNS: usize = 8192;
const MAX_CHARS: usize = 256 * 1024;

#[derive(Default)]
enum Escape {
    #[default]
    Text,
    Start,
    Csi(Vec<u8>),
    String(bool),
}

#[derive(Default)]
pub struct Transcript {
    lines: VecDeque<String>,
    saved_bytes: usize,
    current: Vec<char>,
    column: usize,
    escape: Escape,
}

impl Transcript {
    pub fn append(&mut self, text: &str) {
        for ch in text.chars() {
            match &mut self.escape {
                Escape::Start => {
                    self.escape = match ch {
                        '[' => Escape::Csi(Vec::new()),
                        ']' | 'P' | '^' | '_' | 'X' => Escape::String(false),
                        '\u{1b}' => Escape::Start,
                        _ => Escape::Text,
                    };
                    continue;
                }
                Escape::Csi(parameters) => {
                    if ('\u{40}'..='\u{7e}').contains(&ch) {
                        if ch == 'K' {
                            match parameters.as_slice() {
                                b"" | b"0" => self.current.truncate(self.column),
                                b"1" => {
                                    for cell in self.current.iter_mut().take(self.column + 1) {
                                        *cell = ' ';
                                    }
                                }
                                b"2" => self.current.clear(),
                                _ => {}
                            }
                        }
                        self.escape = Escape::Text;
                    } else if ch == '\u{1b}' {
                        self.escape = Escape::Start;
                    } else if ch.is_ascii() && parameters.len() < 32 {
                        parameters.push(ch as u8);
                    }
                    continue;
                }
                Escape::String(escaped) => {
                    if ch == '\u{7}' || ch == '\u{9c}' || (*escaped && ch == '\\') {
                        self.escape = Escape::Text;
                    } else {
                        *escaped = ch == '\u{1b}';
                    }
                    continue;
                }
                Escape::Text => {}
            }
            match ch {
                '\u{1b}' => self.escape = Escape::Start,
                '\u{9b}' => self.escape = Escape::Csi(Vec::new()),
                '\u{90}' | '\u{98}' | '\u{9d}' | '\u{9e}' | '\u{9f}' => {
                    self.escape = Escape::String(false)
                }
                '\r' => self.column = 0,
                '\n' => {
                    let line: String = self.current.drain(..).collect();
                    self.saved_bytes += line.len();
                    self.lines.push_back(line);
                    while self.lines.len() > MAX_LINES || self.saved_bytes > MAX_CHARS {
                        if let Some(line) = self.lines.pop_front() {
                            self.saved_bytes -= line.len();
                        }
                    }
                    self.column = 0;
                }
                '\u{8}' => self.column = self.column.saturating_sub(1),
                '\t' => {
                    let end = (self.column / 8 + 1) * 8;
                    self.column = end.min(MAX_COLUMNS);
                }
                ch if !ch.is_control() && self.column < MAX_COLUMNS => {
                    if self.column >= self.current.len() {
                        self.current.resize(self.column + 1, ' ');
                    }
                    self.current[self.column] = ch;
                    self.column += 1;
                }
                _ => {}
            }
        }
    }

    pub fn render(&self, newline: &str) -> String {
        let mut value = String::with_capacity(
            self.saved_bytes + self.lines.len() * newline.len() + self.current.len(),
        );
        for line in &self.lines {
            value.push_str(line);
            value.push_str(newline);
        }
        value.extend(&self.current);
        value
    }
}
