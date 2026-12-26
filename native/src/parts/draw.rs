//! Мелочи рисования, общие для схемы и шкалы.
use gpui::{
    App, Bounds, FontWeight, Hsla, PathBuilder, Pixels, ShapedLine, SharedString, TextAlign, TextRun, Window, font,
    point, px, quad, size,
};

use crate::scheme::Point;

pub fn at((x, y): Point) -> gpui::Point<Pixels> {
    point(px(x), px(y))
}

pub fn shape(window: &mut Window, points: &[Point], color: Hsla) {
    let mut path = PathBuilder::fill();
    path.add_polygon(&points.iter().map(|p| at(*p)).collect::<Vec<_>>(), true);
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

pub fn line(window: &mut Window, points: &[Point], width: f32, color: Hsla, dash: Option<[f32; 2]>) {
    let mut path = PathBuilder::stroke(px(width));
    if let Some(dash) = dash {
        path = path.dash_array(&dash.map(px));
    }
    for (i, p) in points.iter().enumerate() {
        if i == 0 { path.move_to(at(*p)) } else { path.line_to(at(*p)) }
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

pub fn text(window: &Window, words: impl Into<SharedString>, px_size: f32, bold: bool, color: Hsla) -> ShapedLine {
    let words: SharedString = words.into();
    let mut face = font(".SystemUIFont");
    face.weight = if bold { FontWeight::SEMIBOLD } else { FontWeight::NORMAL };
    let run =
        TextRun { len: words.len(), font: face, color, background_color: None, underline: None, strikethrough: None };
    window.text_system().shape_line(words, px(px_size), &[run], None)
}

pub fn put(line: &ShapedLine, (x, y): Point, height: f32, window: &mut Window, cx: &mut App) {
    // Не нарисовалась надпись — в следующем кадре нарисуется снова.
    let _ = line.paint(at((x, y)), px(height), TextAlign::Left, None, window, cx);
}

pub fn plate(window: &mut Window, (x, y): Point, (w, h): Point, radius: f32, color: Hsla) {
    let bounds = Bounds { origin: at((x, y)), size: size(px(w), px(h)) };
    window.paint_quad(quad(bounds, px(radius), color, px(0.), gpui::transparent_black(), Default::default()));
}
