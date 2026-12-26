//! Метка: короткое слово или число на цветной плашке.
use gpui::prelude::*;
use gpui::{Div, FontWeight, Hsla, SharedString, div, px};

use super::{Icon, icon};
use crate::theme::{radius, size};

/// `colors` — пара «фон, текст» из темы.
pub fn badge(words: impl Into<SharedString>, glyph: Option<Icon>, (back, ink): (Hsla, Hsla)) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(4.))
        .h(px(size::BADGE))
        .min_w(px(size::BADGE))
        .px(px(5.))
        .rounded(px(radius::BADGE))
        .bg(back)
        .text_color(ink)
        .text_size(px(size::SMALL))
        .font_weight(FontWeight::SEMIBOLD)
        .children(glyph.map(|g| icon(g, 12., ink)))
        .child(words.into())
}
