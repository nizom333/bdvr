//! Полоса выбранной задачи внизу: в узком окне вместо инспектора. У вопроса — оранжевая, с «Ответить».
use bdvr::list::Mark;
use gpui::prelude::*;
use gpui::{App, Div, FontWeight, SharedString, div, px};

use crate::parts::{Button, Shared, tone_of};
use crate::scheme::colors;
use crate::theme::{Theme, radius};
use crate::words;

/// Сколько места полоса берёт снизу вместе с полями.
pub const HIGH: f32 = 56.;

pub fn bar(shared: &Shared, c: Theme, cx: &App) -> Option<Div> {
    let state = shared.state.read(cx);
    let row = state.row()?;
    let card = state.card();
    let ask = card.filter(|k| !k.sent).and_then(|k| k.ask.as_ref());
    let asking = !card.is_some_and(|k| k.sent) && (ask.is_some() || (row.mark == Mark::Yours && row.asks));
    let said = ask.map_or_else(|| row.words.clone(), |a| a.title.clone());
    let (back, ink) = colors(&c, tone_of(row));
    let number = div()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .size(px(28.))
        .rounded(px(7.))
        .bg(back)
        .text_color(ink)
        .font_weight(FontWeight::SEMIBOLD)
        .child(row.number.clone());
    let text = div()
        .flex_1()
        .min_w_0()
        .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(row.title.clone()))
        .child(div().truncate().child(said));
    let to = shared.state.clone();
    let open =
        Button::new("bar-open", shared, if asking { words::ANSWER } else { words::OPEN }).on_click(move |_, _, cx| {
            to.update(cx, |state, cx| {
                state.show_inspector();
                cx.notify();
            });
        });
    let spoken = SharedString::from(format!("{}: {}", words::STRIP, row.title));
    let strip = div()
        .flex()
        .items_center()
        .gap(px(9.))
        .h_full()
        .px(px(9.))
        .rounded(px(radius::BLOCK))
        .bg(if asking { c.you } else { c.side })
        .text_color(if asking { c.yout } else { c.ink })
        .line_height(px(17.))
        .child(number)
        .child(text)
        .child(div().flex_none().child(if asking { open.primary() } else { open }));
    Some(div().flex_none().h(px(HIGH)).px(px(14.)).py(px(4.)).child(strip.id("bar").aria_label(spoken)))
}
