//! Линии шагов: пройденное, впереди, спуск к колонке эпика и черты остановок.
use gpui::{Bounds, Hsla, PathBuilder, Pixels, Window, px};

use super::row::{GAP, HIGH, Widths};
use crate::parts::draw::{self, at};
use crate::theme::Theme;

/// Где по высоте строки идёт линия шагов.
const LINE: f32 = 25.;

/// Что рисуется в клетках шагов кроме плитки.
pub(super) struct Rails {
    /// Сколько шагов пройдено.
    pub passed: u8,
    /// Клетка под плиткой: в ней ничего не рисуется.
    pub taken: Option<u8>,
    pub stops: [bool; 4],
    pub first: bool,
    pub last: bool,
    /// На сколько строк ниже этой кончается влитое.
    pub spine: isize,
}

fn stroke(window: &mut Window, color: Hsla, solid: bool, draw: impl FnOnce(&mut PathBuilder)) {
    let mut path = PathBuilder::stroke(px(2.));
    if !solid {
        path = path.dash_array(&[px(2.), px(2.)]);
    }
    draw(&mut path);
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

pub(super) fn paint(c: &Theme, w: Widths, rails: &Rails, area: Bounds<Pixels>, window: &mut Window) {
    let (x, y) = (f32::from(area.origin.x), f32::from(area.origin.y));
    let ink = |solid: bool| if solid { c.ink } else { c.dim.opacity(0.6) };
    for i in 0..3u8 {
        if rails.taken == Some(i) {
            continue;
        }
        let (left, wide) = w.cell(f32::from(i));
        let solid = i < rails.passed;
        // Линия перекрывает зазор слева, кроме первой клетки.
        let from = x + left - if i == 0 { 0. } else { GAP };
        stroke(window, ink(solid), solid, |p| {
            p.move_to(at((from, y + LINE)));
            p.line_to(at((x + left + wide, y + LINE)));
        });
        let dot = (x + left + wide / 2. - 4.5, y + LINE - 4.5);
        draw::plate(window, dot, (9., 9.), 4.5, if solid { c.ink } else { c.dim });
        if !solid {
            draw::plate(window, (dot.0 + 2., dot.1 + 2.), (5., 5.), 2.5, c.tile);
        }
    }
    let (left, wide) = w.cell(3.);
    let (from, middle) = (x + left - GAP, x + left + wide / 2.);
    let solid = rails.spine >= 0;
    stroke(window, ink(solid), solid, |p| {
        p.move_to(at((from, y + LINE)));
        if rails.first {
            // К колонке эпика.
            p.line_to(at((x + left + wide + 9., y + LINE)));
        } else {
            p.line_to(at((middle - 8., y + LINE)));
            p.curve_to(at((middle, y + LINE - 8.)), at((middle, y + LINE)));
            p.line_to(at((middle, y - GAP)));
        }
    });
    if !rails.last {
        let solid = rails.spine > 0;
        stroke(window, ink(solid), solid, |p| {
            p.move_to(at((middle, y + LINE)));
            p.line_to(at((middle, y + HIGH + GAP)));
        });
    }
    for (i, _) in rails.stops.iter().enumerate().filter(|(_, stop)| **stop) {
        let (left, _) = w.cell(i as f32);
        draw::plate(window, (x + left - GAP, y + 9.), (4., 32.), 2., c.you);
    }
}
