//! Ячейки терминала: где стоит строка, чем закрашена и какими знаками.
use bdvr::pane::picture::{Line, Look, Paint};
use gpui::{
    App, Bounds, FontStyle, FontWeight, Hsla, Pixels, ShapedLine, TextRun, UnderlineStyle, Window, fill, font, point,
    px, rgb, size,
};

use crate::theme::tty;

pub const FONT: f32 = 12.5;
pub const HIGH: f32 = 19.;
/// Пустая строка ниже обычной, первая строка с подложкой выше: так выглядит терминал окна (`Terminal.vue`).
const BLANK: f32 = 7.;
const BAR: f32 = 25.;
/// Насколько подложка строки во всю ширину выходит за знаки.
const BLEED: f32 = 8.;
const MONO: &str = "Menlo";

fn colour(paint: Paint) -> Option<Hsla> {
    Some(match paint {
        Paint::Default => return None,
        Paint::Rgb(r, g, b) => rgb(u32::from_be_bytes([0, r, g, b])).into(),
        Paint::Index(n @ 0..16) => rgb(tty::ANSI[usize::from(n)]).into(),
        Paint::Index(n @ 232..) => {
            let grey = 8 + (n - 232) * 10;
            rgb(u32::from_be_bytes([0, grey, grey, grey])).into()
        }
        Paint::Index(n) => {
            const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
            let level = |step: u8| LEVELS[usize::from((n - 16) / step % 6)];
            rgb(u32::from_be_bytes([0, level(36), level(6), level(1)])).into()
        }
    })
}

/// Цвет знака и подложки.
fn inks(look: Look) -> (Hsla, Option<Hsla>) {
    let ink = colour(look.fg);
    let back = colour(look.bg);
    let plain = rgb(if look.dim { tty::DIM } else { tty::TEXT }).into();
    match look.inverse {
        true => (back.unwrap_or_else(|| rgb(tty::BACK).into()), Some(ink.unwrap_or(plain))),
        false => (ink.unwrap_or(plain), back),
    }
}

pub fn advance(window: &mut Window) -> f32 {
    let text = window.text_system().clone();
    let id = text.resolve_font(&font(MONO));
    text.advance(id, px(FONT), 'm').map_or(FONT * 0.6, |a| f32::from(a.width))
}

/// Сколько ячеек занимает строка.
pub fn width(line: &Line) -> usize {
    line.iter().map(|run| run.sign.map_or_else(|| run.text.chars().count(), usize::from)).sum()
}

/// Что стоит в каждой ячейке: за широким знаком — пустые.
pub fn cells(line: &Line) -> Vec<String> {
    let mut all = Vec::new();
    for run in line {
        match run.sign {
            Some(wide) => {
                all.push(run.text.clone());
                all.extend((1..wide).map(|_| String::new()));
            }
            None => all.extend(run.text.chars().map(String::from)),
        }
    }
    all
}

fn barred(line: &Line, cols: usize) -> Option<Hsla> {
    let back = line.iter().find_map(|run| inks(run.look).1)?;
    (width(line) >= cols).then_some(back)
}

/// Высоты строк сверху вниз.
pub fn heights(lines: &[Line], cursor: Option<(u16, u16)>, cols: usize) -> Vec<f32> {
    let first = lines.iter().position(|line| barred(line, cols).is_some());
    let blank = |line: &Line| line.iter().all(|r| inks(r.look).1.is_none() && r.text.trim().is_empty());
    let high = |(row, line): (usize, &Line)| match () {
        () if Some(row) == first => BAR,
        () if blank(line) && cursor.is_none_or(|c| usize::from(c.0) != row) => BLANK,
        () => HIGH,
    };
    lines.iter().enumerate().map(high).collect()
}

/// Строка, готовая к рисованию: набранный текст и подложки в ячейках.
pub struct Row {
    texts: Vec<(usize, ShapedLine)>,
    backs: Vec<(usize, usize, Hsla)>,
    bar: Option<Hsla>,
}

pub fn shape(line: &Line, cols: usize, cell: f32, window: &mut Window) -> Row {
    let system = window.text_system().clone();
    let (mut texts, mut backs, mut at) = (Vec::new(), Vec::new(), 0);
    for run in line {
        let wide = run.sign.map_or_else(|| run.text.chars().count(), usize::from);
        let (ink, back) = inks(run.look);
        if let Some(back) = back {
            backs.push((at, wide, back));
        }
        if !run.text.trim().is_empty() {
            let mut face = font(MONO);
            if run.look.bold {
                face.weight = FontWeight::BOLD;
            }
            if run.look.italic {
                face.style = FontStyle::Italic;
            }
            let underline = run.look.underline.then(|| UnderlineStyle { thickness: px(1.), ..Default::default() });
            let style = TextRun {
                len: run.text.len(),
                font: face,
                color: ink,
                background_color: None,
                underline,
                strikethrough: None,
            };
            // Широкий знак набирается сам по себе, прочие — по одному в ячейку.
            let force = run.sign.is_none().then(|| px(cell));
            texts.push((at, system.shape_line(run.text.clone().into(), px(FONT), &[style], force)));
        }
        at += wide;
    }
    Row { texts, backs, bar: barred(line, cols) }
}

impl Row {
    pub fn paint(&self, area: Bounds<Pixels>, cell: f32, window: &mut Window, cx: &mut App) {
        let x = |col: usize| area.origin.x + px(col as f32 * cell);
        let high = area.size.height;
        if let Some(bar) = self.bar {
            let wide = area.size.width + px(2. * BLEED);
            let whole = Bounds::new(point(area.origin.x - px(BLEED), area.origin.y), size(wide, high));
            window.paint_quad(fill(whole, bar).corner_radii(px(5.)));
        }
        for &(col, wide, back) in &self.backs {
            // Строка во всю ширину уже залита подложкой.
            if self.bar != Some(back) {
                let over = Bounds::new(point(x(col), area.origin.y), size(px(wide as f32 * cell), high));
                window.paint_quad(fill(over, back));
            }
        }
        for (col, text) in &self.texts {
            // Шрифт не загрузился — строка останется пустой, окно из-за неё не падает.
            let _ = text.paint(point(x(*col), area.origin.y), high, gpui::TextAlign::Left, None, window, cx);
        }
    }
}
