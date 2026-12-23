//! Цвета экрана. Код рисует только цветами темы `terminal`; выбранная тема заменяет их уже на
//! готовом кадре, поэтому новому месту на экране знать о темах не нужно.

use ratatui::buffer::Buffer;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Span;
use ratatui::widgets::{HighlightSpacing, List};

/// Ждёт человека, предупреждение, поле ввода.
pub const WARN: Color = Color::Yellow;
/// Идёт работа; значения настроек и код.
pub const WORK: Color = Color::Cyan;
pub const OK: Color = Color::Green;
pub const BAD: Color = Color::Red;
/// Заголовки разделов.
pub const HEAD: Color = Color::LightBlue;

/// Имена для `ui.theme`, первая — по умолчанию.
pub const NAMES: &[&str] = &["terminal", "nord", "gruvbox", "solarized", "dracula"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    pub warn: Color,
    pub work: Color,
    pub ok: Color,
    pub bad: Color,
    pub head: Color,
    /// Рамки и линии.
    pub line: Color,
    /// Выбранная строка: фон и текст.
    pub selected: (Color, Color),
}

/// Выбранная строка у терминала со своими цветами: светлое на сером. Каков его фон, программа не знает,
/// поэтому задаёт оба цвета: такая пара читается и на тёмном, и на светлом.
const SELECTED: (Color, Color) = (Color::Indexed(239), Color::Indexed(255));

/// Список с курсором: фон строки и черта слева — по ней строку видно и без цвета.
pub fn chosen(list: List) -> List {
    let style = Style::new().reversed().bold();
    list.highlight_style(style).highlight_symbol("▌").highlight_spacing(HighlightSpacing::Always)
}

const fn rgb(hex: u32) -> Color {
    let [_, r, g, b] = hex.to_be_bytes();
    Color::Rgb(r, g, b)
}

/// Значения для тёмного фона из тем bdv (`beads-viewer/internal/theme/theme.go`); цвета «идёт»
/// там нет, взят бирюзовый той же палитры.
const fn theme([warn, work, ok, bad, head, line, back, text]: [u32; 8]) -> Theme {
    Theme {
        warn: rgb(warn),
        work: rgb(work),
        ok: rgb(ok),
        bad: rgb(bad),
        head: rgb(head),
        line: rgb(line),
        selected: (rgb(back), rgb(text)),
    }
}

const NORD: Theme = theme([0xEBCB8B, 0x88C0D0, 0xA3BE8C, 0xBF616A, 0x81A1C1, 0x4C566A, 0x3B4252, 0xECEFF4]);
const GRUVBOX: Theme = theme([0xFABD2F, 0x8EC07C, 0xB8BB26, 0xFB4934, 0x83A598, 0x504945, 0x3C3836, 0xFBF1C7]);
const SOLARIZED: Theme = theme([0xB58900, 0x2AA198, 0x859900, 0xDC322F, 0x268BD2, 0x586E75, 0x073642, 0xEEE8D5]);
const DRACULA: Theme = theme([0xF1FA8C, 0x8BE9FD, 0x50FA7B, 0xFF5555, 0xBD93F9, 0x6272A4, 0x44475A, 0xF8F8F2]);

/// `None` — цвета терминала: заменять нечего, кроме строки под курсором.
pub fn find(name: &str) -> Option<Theme> {
    match name {
        "nord" => Some(NORD),
        "gruvbox" => Some(GRUVBOX),
        "solarized" => Some(SOLARIZED),
        "dracula" => Some(DRACULA),
        _ => None,
    }
}

/// Образцы цветов темы. Цвета терминала названы номерами палитры: выбранная тема их не заменит.
pub fn samples(name: &str) -> Vec<Span<'static>> {
    let colors = find(name).map_or([3, 6, 2, 1, 12].map(Color::Indexed), |t| [t.warn, t.work, t.ok, t.bad, t.head]);
    colors.into_iter().map(|color| Span::styled("■", color)).collect()
}

/// Перекрашивает нарисованный кадр в тему `name`.
pub fn paint(buffer: &mut Buffer, name: &str) {
    let theme = find(name);
    let swap = theme.map(|t| [(WARN, t.warn), (WORK, t.work), (OK, t.ok), (BAD, t.bad), (HEAD, t.head)]);
    let themed = |color: Color| swap.iter().flatten().find(|s| s.0 == color).map_or(color, |s| s.1);
    let (back, text) = theme.map_or(SELECTED, |t| t.selected);
    for cell in &mut buffer.content {
        (cell.fg, cell.bg) = (themed(cell.fg), themed(cell.bg));
        // Бледные линии — это рамки и черты таблиц.
        if let Some(theme) = theme
            && cell.fg == Color::Reset
            && cell.modifier.contains(Modifier::DIM)
            && is_line(cell.symbol())
        {
            cell.fg = theme.line;
            cell.modifier.remove(Modifier::DIM);
        }
        // Перевёрнуты только строки под курсором списка. Знак сохраняет свой цвет, а бледное на сером
        // не прочесть.
        if cell.modifier.contains(Modifier::REVERSED) {
            cell.modifier.remove(Modifier::REVERSED | Modifier::DIM);
            cell.bg = back;
            if cell.fg == Color::Reset {
                cell.fg = text;
            }
        }
    }
}

fn is_line(symbol: &str) -> bool {
    symbol.chars().next().is_some_and(|c| ('\u{2500}'..='\u{257F}').contains(&c))
}
