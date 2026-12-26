//! Полоса из отрезков (по отрезку на задачу) и полоса хода.
use gpui::prelude::*;
use gpui::{Div, Hsla, div, px, relative};

use crate::theme::{radius, size};

pub fn segments(colors: impl IntoIterator<Item = Hsla>) -> Div {
    let all: Vec<Hsla> = colors.into_iter().collect();
    let last = all.len().saturating_sub(1);
    div().flex().w_full().gap(px(2.)).h(px(size::SEGMENT)).children(all.into_iter().enumerate().map(|(i, color)| {
        div()
            .flex_1()
            .h_full()
            .rounded(px(radius::BAR))
            .when(i == 0, |d| d.rounded_l(px(radius::END)))
            .when(i == last, |d| d.rounded_r(px(radius::END)))
            .bg(color)
    }))
}

/// `share` — сколько пройдено, от 0 до 1.
pub fn progress(share: f32, color: Hsla, track: Hsla) -> Div {
    let done = div().h_full().w(relative(share.clamp(0., 1.))).rounded_full().bg(color);
    div().w_full().h(px(size::PROGRESS)).rounded_full().bg(track).child(done)
}
