//! Общее у трёх вкладок: шапка с кнопками, плитки списка и строки.
use gpui::prelude::*;
use gpui::{Div, FontWeight, Role, SharedString, Stateful, div, px};

use crate::parts::{Icon, icon, named};
use crate::theme::{Theme, radius, size};

pub fn alert(c: &Theme, why: String) -> Stateful<Div> {
    named(div().id("clean-said"), Role::Alert, why.clone()).pb(px(8.)).text_color(c.youtx).child(why)
}

/// Крупный заголовок вкладки, пояснение под ним и кнопки справа.
pub fn head(c: &Theme, title: Option<String>, sub: &'static str) -> Div {
    let title =
        title.map(|title| div().text_size(px(22.)).line_height(px(27.)).font_weight(FontWeight::SEMIBOLD).child(title));
    let text = div().flex_1().min_w(px(240.)).children(title).child(div().pt(px(2.)).text_color(c.dim).child(sub));
    div().flex().flex_none().flex_wrap().items_center().gap(px(10.)).pb(px(14.)).child(text)
}

/// Плитка списка: крайние углы крупные, внутренние — мелкие.
pub fn tile(c: &Theme, at: usize, of: usize) -> Div {
    let corner = |end: bool| px(if end { radius::BLOCK } else { radius::JOINT });
    div()
        .flex()
        .flex_col()
        .flex_none()
        .rounded_tl(corner(at == 0))
        .rounded_tr(corner(at == 0))
        .rounded_bl(corner(at + 1 == of))
        .rounded_br(corner(at + 1 == of))
        .bg(c.tile)
}

pub fn badge(c: &Theme, glyph: Icon) -> Div {
    let tile = div().flex().flex_none().items_center().justify_center().size(px(26.));
    tile.rounded(px(radius::BUTTON_SMALL)).bg(c.win).child(icon(glyph, 14., c.ink))
}

/// Название и приглушённая строка под ним.
pub fn two(c: &Theme, title: impl Into<SharedString>, under: impl Into<SharedString>) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .child(div().truncate().font_weight(FontWeight::MEDIUM).child(title.into()))
        .child(div().text_size(px(size::SMALL)).line_height(px(size::SMALL_LINE)).text_color(c.dim).child(under.into()))
}
