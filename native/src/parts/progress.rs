//! Полоса из отрезков (по отрезку на задачу) и полоса хода.
use gpui::prelude::*;
use gpui::{Div, Hsla, div, px, relative};

use crate::theme::{radius, size};

pub fn segments(colors: impl IntoIterator<Item = Hsla>) -> Div {
    shares(colors.into_iter().map(|color| (color, 1.)))
}

/// Отрезки разной длины: у каждого своя доля.
pub fn shares(parts: impl IntoIterator<Item = (Hsla, f32)>) -> Div {
    let all: Vec<(Hsla, f32)> = parts.into_iter().collect();
    let last = all.len().saturating_sub(1);
    div().flex().w_full().gap(px(2.)).h(px(size::SEGMENT)).children(all.into_iter().enumerate().map(
        |(i, (color, share))| {
            let mut part = div();
            part.style().flex_grow = Some(share);
            part.flex_basis(px(0.))
                .h_full()
                .rounded(px(radius::BAR))
                .when(i == 0, |d| d.rounded_l(px(radius::END)))
                .when(i == last, |d| d.rounded_r(px(radius::END)))
                .bg(color)
        },
    ))
}

/// `share` — сколько пройдено, от 0 до 1.
pub fn progress(share: f32, color: Hsla, track: Hsla) -> Div {
    let done = div().h_full().w(relative(share.clamp(0., 1.))).rounded_full().bg(color);
    div().w_full().h(px(size::PROGRESS)).rounded_full().bg(track).child(done)
}
