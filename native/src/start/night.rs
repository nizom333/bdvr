//! Остановки, что придутся на часы без человека, и «Ночью решать самой».
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, div, px};

use super::{Start, words};
use crate::parts::Button;
use crate::theme::Theme;
use crate::words as say;

impl Start {
    /// Что сказано в полосе о ночи и что написано на её кнопке.
    pub fn night_banner(&self, cx: &gpui::App) -> Option<(String, Option<&'static str>)> {
        let starting = self.shared.state.read(cx).starting();
        let (left, until, liftable) = starting.night()?;
        let until = until.map(|at| say::clock(at.as_second())).unwrap_or_default();
        Some(match starting.alone() {
            true => (words::alone(left, &until), Some(words::STOPS_BACK)),
            false => (words::waits(left, &until), liftable.then_some(words::ALONE)),
        })
    }

    pub(super) fn night_strip(&self, c: &Theme, cx: &mut Context<Self>) -> Option<Div> {
        let (text, button) = self.night_banner(cx)?;
        let alone = self.shared.state.read(cx).starting().alone();
        let said = div()
            .flex_1()
            .min_w_0()
            .child(div().font_weight(FontWeight::MEDIUM).child(text))
            .child(div().text_color(c.dim).child(words::ALONE_KEEPS));
        let button = button.map(|name| {
            let state = self.shared.state.clone();
            let pressed = Button::new("night-alone", &self.shared, name).small().on_click(move |_, _, cx| {
                state.update(cx, |state, cx| {
                    state.decide_alone(!alone);
                    cx.notify();
                })
            });
            // Главной кнопка бывает, пока решение не принято.
            if alone { pressed } else { pressed.primary() }
        });
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .ml(px(88.))
                .min_h(px(48.))
                .px(px(14.))
                .py(px(6.))
                .rounded(px(10.))
                .bg(c.yousoft)
                .child(said)
                .children(button),
        )
    }
}
