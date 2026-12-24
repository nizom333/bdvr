//! Что видно в окошке: разбор вывода команды, рисование и перевод клавиш и мыши в байты. Без процессов.

use std::num::NonZeroU16;

use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{
    KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use vt100::{Callbacks, MouseProtocolEncoding, MouseProtocolMode, Parser, Screen};

use crate::keys;

/// Строк истории. Знак занимает 32 байта: при ширине в 200 знаков это не больше 32 МБ.
const HISTORY: usize = 5000;

/// Уже двух знаков широкому некуда встать, и `vt100` на нём падает.
const LEAST: NonZeroU16 = NonZeroU16::new(2).unwrap();

/// U+FE0F делает знак перед собой широким. Для знака в последнем столбце он пропускается: `vt100` 0.18.1
/// переносит такой знак на новую строку и, если экран при этом прокрутился, потом падает.
const WIDER: &[u8] = "\u{fe0f}".as_bytes();

/// Строк за один щелчок колеса.
const WHEEL: u8 = 3;

pub struct Picture {
    parser: Parser<Answers>,
    glue: Glue,
}

impl Picture {
    pub fn new(rows: u16, cols: u16) -> Self {
        let parser = Parser::new_with_callbacks(at_least(rows), at_least(cols), HISTORY, Answers::default());
        Self { parser, glue: Glue::default() }
    }

    /// Строки и столбцы.
    pub fn size(&self) -> (u16, u16) {
        let (rows, cols) = self.parser.screen().size();
        (rows.get(), cols.get())
    }

    /// `false` — размер тот же.
    pub fn resize(&mut self, rows: u16, cols: u16) -> bool {
        let new = (at_least(rows), at_least(cols));
        let changed = new != self.parser.screen().size();
        if changed {
            self.parser.set_size(new.0, new.1);
        }
        changed
    }

    /// Принимает вывод команды; возвращает, что ответил бы ей терминал.
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<u8> {
        let output = self.glue.pass(bytes);
        let mut rest = output.as_slice();
        while let Some(at) = rest.windows(WIDER.len()).position(|w| w == WIDER) {
            self.parser.process(&rest[..at]);
            let screen = self.parser.screen();
            if screen.cursor_position().1 < screen.size().1.get() {
                self.parser.process(WIDER);
            }
            rest = &rest[at + WIDER.len()..];
        }
        self.parser.process(rest);
        std::mem::take(&mut self.parser.callbacks_mut().0)
    }

    /// Рисует картинку в `area` и отдаёт место курсора, если он виден.
    pub fn draw(&self, area: Rect, buf: &mut Buffer) -> Option<Position> {
        let screen = self.parser.screen();
        let area = area.intersection(buf.area);
        let (rows, cols) = self.size();
        for y in 0..area.height {
            let mut half = false;
            for x in 0..area.width {
                let to = &mut buf[(area.x + x, area.y + y)];
                to.reset();
                let Some(cell) = screen.cell(y, x).filter(|_| y < rows && x < cols) else { continue };
                to.set_style(style(cell));
                // Широкому знаку на краю места нет: внешний терминал перенёс бы его на строку ниже.
                if !half && cell.has_contents() && !(cell.is_wide() && x + 1 >= area.width.min(cols)) {
                    to.set_symbol(&plain(cell.contents()));
                }
                half = !half && cell.is_wide();
            }
        }
        let (row, col) = screen.cursor_position();
        // После знака в последнем столбце курсор ждёт за краем.
        let col = col.min(cols - 1);
        let seen = !screen.hide_cursor() && screen.scrollback() == 0 && row < area.height && col < area.width;
        seen.then(|| Position::new(area.x + col, area.y + row))
    }

    /// Листает историю: `lines` больше нуля — к старому.
    pub fn scroll(&mut self, lines: isize) {
        let screen = self.parser.screen_mut();
        screen.set_scrollback(screen.scrollback().saturating_add_signed(lines));
    }

    /// Байты нажатой клавиши; история при этом возвращается к концу, как в любом терминале.
    pub fn key(&mut self, key: KeyEvent) -> Vec<u8> {
        if key.kind == KeyEventKind::Release {
            return Vec::new();
        }
        let bytes = typed(key, self.parser.screen().application_cursor()).unwrap_or_default();
        if !bytes.is_empty() {
            self.parser.screen_mut().set_scrollback(0);
        }
        bytes
    }

    /// Вставка. Управляющие знаки из текста убираются: `ESC[201~` закончил бы вставку раньше, и остаток
    /// команда приняла бы за нажатые клавиши.
    pub fn paste(&mut self, text: &str) -> Vec<u8> {
        let screen = self.parser.screen_mut();
        screen.set_scrollback(0);
        let text = text.replace("\r\n", "\r").replace('\n', "\r");
        let text: String = text.chars().filter(|c| !c.is_control() || matches!(c, '\r' | '\t')).collect();
        if screen.bracketed_paste() { format!("\x1b[200~{text}\x1b[201~") } else { text }.into_bytes()
    }

    /// Байты события мыши; `area` — где на внешнем экране нарисовано окошко. Колесо, о котором команда не
    /// просила, листает историю, а на запасном экране, где её нет, — нажимает стрелки.
    pub fn mouse(&mut self, event: MouseEvent, area: Rect) -> Vec<u8> {
        let inside = area.contains(Position::new(event.column, event.row));
        // Кнопку отпускают и за краем: без этого команда считала бы её нажатой.
        let follows = matches!(event.kind, MouseEventKind::Drag(_) | MouseEventKind::Up(_));
        if area.is_empty() || !inside && !follows {
            return Vec::new();
        }
        let screen = self.parser.screen_mut();
        let mode = screen.mouse_protocol_mode();
        if mode == MouseProtocolMode::None {
            let (lines, arrow) = match event.kind {
                MouseEventKind::ScrollUp => (isize::from(WHEEL), KeyCode::Up),
                MouseEventKind::ScrollDown => (-isize::from(WHEEL), KeyCode::Down),
                _ => return Vec::new(),
            };
            if !screen.alternate_screen() {
                self.scroll(lines);
                return Vec::new();
            }
            let arrow = typed(arrow.into(), screen.application_cursor()).unwrap_or_default();
            return arrow.repeat(WHEEL.into());
        }
        let (rows, cols) = screen.size();
        let x = event.column.clamp(area.x, area.right() - 1) - area.x;
        let y = event.row.clamp(area.y, area.bottom() - 1) - area.y;
        let at = (x.min(cols.get() - 1) + 1, y.min(rows.get() - 1) + 1);
        reported(event, at, mode, screen.mouse_protocol_encoding()).unwrap_or_default()
    }
}

fn at_least(n: u16) -> NonZeroU16 {
    NonZeroU16::new(n).map_or(LEAST, |n| n.max(LEAST))
}

fn style(cell: &vt100::Cell) -> Style {
    let marks = [
        (cell.bold(), Modifier::BOLD),
        (cell.dim(), Modifier::DIM),
        (cell.italic(), Modifier::ITALIC),
        (cell.underline(), Modifier::UNDERLINED),
        (cell.inverse(), Modifier::REVERSED),
    ];
    let marks = marks.into_iter().filter(|(on, _)| *on).map(|(_, mark)| mark).collect();
    Style::new().fg(color(cell.fgcolor())).bg(color(cell.bgcolor())).add_modifier(marks)
}

fn color(c: vt100::Color) -> Color {
    match c {
        vt100::Color::Default => Color::Reset,
        vt100::Color::Idx(i) => Color::Indexed(i),
        vt100::Color::Rgb(r, g, b) => Color::Rgb(r, g, b),
    }
}

/// Без знаков, меняющих направление письма: они перевернули бы и соседний текст внешнего экрана.
fn plain(text: &str) -> String {
    let turns = |c: char| matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    text.chars().filter(|c| !turns(*c)).collect()
}

/// Ответы на вопросы команды. Остальные просьбы — буфер обмена, заголовок, звонок — `vt100` отдаёт сюда же,
/// и без своих методов они пропадают.
#[derive(Default)]
struct Answers(Vec<u8>);

impl Callbacks for Answers {
    fn unhandled_csi(&mut self, screen: &mut Screen, i1: Option<u8>, i2: Option<u8>, params: &[&[u16]], c: char) {
        let first = params.first().and_then(|p| p.first()).copied().unwrap_or(0);
        let answer = match (i1, i2, c, first) {
            // По этому ответу программы узнают, что других — о возможностях, которых нет, — не будет.
            (None, None, 'c', 0) => "\x1b[?1;2c".to_owned(),
            (Some(b'>'), None, 'c', 0) => "\x1b[>0;0;0c".to_owned(),
            (None, None, 'n', 5) => "\x1b[0n".to_owned(),
            (None, None, 'n', 6) => {
                let (row, col) = screen.cursor_position();
                format!("\x1b[{};{}R", row + 1, (col + 1).min(screen.size().1.get()))
            }
            _ => return,
        };
        self.0.extend(answer.into_bytes());
    }
}

/// Составной эмодзи — семья, профессия, цвет кожи — занимает два столбца, и Claude Code считает так же, а
/// `vt100` дал бы каждой части своё место, и строка бы разъехалась. Остаётся первая часть.
#[derive(Default)]
struct Glue {
    /// Начало знака, разрезанного между двумя порциями вывода.
    cut: Vec<u8>,
    emoji: bool,
    joined: bool,
}

impl Glue {
    fn pass(&mut self, bytes: &[u8]) -> Vec<u8> {
        let mut all = std::mem::take(&mut self.cut);
        all.extend(bytes);
        let mut out = Vec::with_capacity(all.len());
        let mut chunks = all.utf8_chunks().peekable();
        while let Some(chunk) = chunks.next() {
            for c in chunk.valid().chars().filter(|c| self.keeps(*c)) {
                out.extend(c.encode_utf8(&mut [0; 4]).as_bytes());
            }
            let bad = chunk.invalid();
            let unfinished = std::str::from_utf8(bad).is_err_and(|e| e.error_len().is_none());
            if unfinished && chunks.peek().is_none() {
                self.cut = bad.to_vec();
            } else {
                out.extend(bad);
            }
        }
        out
    }

    fn keeps(&mut self, c: char) -> bool {
        let joined = std::mem::take(&mut self.joined);
        match c {
            '\u{200d}' if self.emoji => {
                self.joined = true;
                false
            }
            '\u{fe0f}' => true,
            // Цвет кожи и буквы флагов вроде шотландского.
            '\u{1f3fb}'..='\u{1f3ff}' | '\u{e0020}'..='\u{e007f}' if self.emoji => false,
            _ => {
                self.emoji = matches!(c, '\u{1f000}'..='\u{1faff}' | '\u{2190}'..='\u{21ff}' | '\u{2300}'..='\u{23ff}'
                    | '\u{2600}'..='\u{27bf}' | '\u{2b00}'..='\u{2bff}');
                !(joined && self.emoji)
            }
        }
    }
}

/// Что шлёт клавиша в xterm. `None` — ничего.
fn typed(key: KeyEvent, application: bool) -> Option<Vec<u8>> {
    let mods = key.modifiers;
    // Cmd+C и подобные — команды внешнего терминала, а не буквы.
    if mods.intersects(KeyModifiers::SUPER | KeyModifiers::HYPER) {
        return None;
    }
    let (shift, ctrl) = (mods.contains(KeyModifiers::SHIFT), mods.contains(KeyModifiers::CONTROL));
    let alt = mods.intersects(KeyModifiers::ALT | KeyModifiers::META);
    let code = 1 + u8::from(shift) + 2 * u8::from(alt) + 4 * u8::from(ctrl);
    let letter = |c: char| match (code, application) {
        (1, true) => format!("\x1bO{c}"),
        (1, false) => format!("\x1b[{c}"),
        _ => format!("\x1b[1;{code}{c}"),
    };
    let number = |n: u8| if code == 1 { format!("\x1b[{n}~") } else { format!("\x1b[{n};{code}~") };
    let escaped = |text: String| if alt { format!("\x1b{text}") } else { text };
    let text = match key.code {
        KeyCode::Char(c) if ctrl => escaped(control(c)?.to_string()),
        KeyCode::Char(c) => escaped(c.to_string()),
        // Своей последовательности у Shift+Enter в xterm нет; ESC и Enter — то, что шлёт Alt+Enter и что
        // Claude Code понимает как новую строку.
        KeyCode::Enter if shift => "\x1b\r".to_owned(),
        KeyCode::Enter => escaped("\r".to_owned()),
        KeyCode::Tab if shift => "\x1b[Z".to_owned(),
        KeyCode::BackTab => "\x1b[Z".to_owned(),
        KeyCode::Tab => escaped("\t".to_owned()),
        KeyCode::Backspace => escaped(if ctrl { "\x08" } else { "\x7f" }.to_owned()),
        KeyCode::Esc => escaped("\x1b".to_owned()),
        KeyCode::Up => letter('A'),
        KeyCode::Down => letter('B'),
        KeyCode::Right => letter('C'),
        KeyCode::Left => letter('D'),
        KeyCode::End => letter('F'),
        KeyCode::Home => letter('H'),
        KeyCode::Insert => number(2),
        KeyCode::Delete => number(3),
        KeyCode::PageUp => number(5),
        KeyCode::PageDown => number(6),
        KeyCode::F(n @ 1..=4) => {
            let c = char::from(b'O' + n);
            if code == 1 { format!("\x1bO{c}") } else { format!("\x1b[1;{code}{c}") }
        }
        KeyCode::F(n @ 5..=12) => number([15, 17, 18, 19, 20, 21, 23, 24][usize::from(n - 5)]),
        _ => return None,
    };
    Some(text.into_bytes())
}

/// Управляющий знак для Ctrl с буквой. Русская буква — та латинская, что на той же клавише.
fn control(c: char) -> Option<char> {
    let c = c.to_lowercase().next()?;
    let c = if c.is_ascii() { c } else { keys::latin(c) };
    let code = match c {
        'a'..='z' => c as u8 & 0x1f,
        ' ' | '@' | '2' => 0,
        '[' | '3' => 0x1b,
        '\\' | '4' => 0x1c,
        ']' | '5' => 0x1d,
        '^' | '6' => 0x1e,
        '_' | '/' | '7' | '-' => 0x1f,
        '?' | '8' => 0x7f,
        _ => return None,
    };
    Some(char::from(code))
}

/// Событие мыши так, как его просила команда. `at` — столбец и строка от единицы.
fn reported(
    event: MouseEvent,
    at: (u16, u16),
    mode: MouseProtocolMode,
    encoding: MouseProtocolEncoding,
) -> Option<Vec<u8>> {
    let number = |b| match b {
        MouseButton::Left => 0u8,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
    };
    let (button, up) = match event.kind {
        MouseEventKind::Down(b) => (number(b), false),
        MouseEventKind::Up(b) => (number(b), true),
        MouseEventKind::Drag(b) => (32 + number(b), false),
        MouseEventKind::Moved => (32 + 3, false),
        MouseEventKind::ScrollUp => (64, false),
        MouseEventKind::ScrollDown => (65, false),
        MouseEventKind::ScrollLeft => (66, false),
        MouseEventKind::ScrollRight => (67, false),
    };
    let wanted = match event.kind {
        MouseEventKind::Up(_) => mode != MouseProtocolMode::Press,
        MouseEventKind::Drag(_) => matches!(mode, MouseProtocolMode::ButtonMotion | MouseProtocolMode::AnyMotion),
        MouseEventKind::Moved => mode == MouseProtocolMode::AnyMotion,
        _ => true,
    };
    if !wanted {
        return None;
    }
    let held = |m, n| if event.modifiers.contains(m) { n } else { 0 };
    let mods = held(KeyModifiers::SHIFT, 4) + held(KeyModifiers::ALT, 8) + held(KeyModifiers::CONTROL, 16);
    if encoding == MouseProtocolEncoding::Sgr {
        let end = if up { 'm' } else { 'M' };
        return Some(format!("\x1b[<{};{};{}{end}", button + mods, at.0, at.1).into_bytes());
    }
    // Старые виды не говорят, какую кнопку отпустили.
    let button = if up { 3 } else { button } + mods;
    let mut out = b"\x1b[M".to_vec();
    for n in [u16::from(button), at.0, at.1] {
        // Дальше место в этот вид не помещается: xterm тогда молчит.
        if encoding == MouseProtocolEncoding::Utf8 {
            let c = char::from_u32(u32::from(n) + 32).filter(|c| *c <= '\u{7ff}')?;
            out.extend(c.encode_utf8(&mut [0; 4]).as_bytes());
        } else {
            out.push(u8::try_from(n + 32).ok()?);
        }
    }
    Some(out)
}
