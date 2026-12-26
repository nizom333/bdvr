//! Выбор из двух, которому мало слова: карточки с пояснением под каждой.
use bdvr::settings::Value;
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Role, div, px};

use super::seen::Seen;
use super::{Row, Settings};
use crate::parts::reach;
use crate::theme::{Theme, radius};

impl Settings {
    pub(super) fn cards(
        &self,
        row: &'static Row,
        all: &'static [(&'static str, &'static str, &'static str)],
        now: Option<&Seen>,
        c: &Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let shown = now.map(|n| bdvr::words::shown(&n.value)).unwrap_or_default();
        let locked = now.is_none_or(|n| n.locked.is_some());
        let cards = all.iter().map(|&(value, name, about)| {
            let on = value == shown;
            let (back, ink) = if on { (c.btn, c.btnt) } else { (c.tile, c.ink) };
            let label = format!("{}: {name}", row.title);
            reach(div().id((row.key, value.len() as u32)), Role::RadioButton, label, c.blue.opacity(0.7))
                .aria_selected(on)
                .flex_1()
                .min_w_0()
                .px(px(12.))
                .py(px(10.))
                .rounded(px(if on { radius::GROUP } else { radius::END }))
                .bg(back)
                .text_color(ink)
                .child(div().font_weight(FontWeight::SEMIBOLD).child(name))
                .child(div().pt(px(3.)).text_size(px(12.)).line_height(px(16.)).opacity(0.8).child(about))
                .when(!locked, |d| {
                    d.on_click(
                        cx.listener(move |this, _, _, cx| this.set(row, Some(Value::Text(value.into())), false, cx)),
                    )
                })
        });
        div().flex().gap(px(3.)).items_stretch().px(px(10.)).pb(px(10.)).children(cards)
    }
}
