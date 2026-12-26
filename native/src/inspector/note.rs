//! Мелкие куски, общие для карточек инспектора.
use gpui::prelude::*;
use gpui::{Div, SharedString, div, px};

use crate::theme::{Theme, radius, size};

/// Пометка под карточкой.
pub(super) fn note(words: impl Into<SharedString>, color: gpui::Hsla) -> Div {
    div().px(px(5.)).text_size(px(size::SMALL)).line_height(px(size::SMALL_LINE)).text_color(color).child(words.into())
}

/// Белая строка-карточка внутри цветной.
pub(super) fn white(c: &Theme) -> Div {
    div().rounded(px(radius::CARD)).bg(c.pop).text_color(c.ink)
}
