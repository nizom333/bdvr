//! Поверх схемы: легенда цветов и кнопки поворота с пояснением.
use gpui::prelude::*;
use gpui::{Context, Div, Hsla, div, px};

use super::labels::Rect;
use super::place::{Look, Point};
use super::{Scheme, words};
use crate::parts::{Button, Icon};
use crate::theme::{Theme, radius, size};

/// Уже этого окна легенда не показывается.
const NARROW: f32 = 1100.;

/// Что лежит поверх схемы, в её точках: подписи туда не встают.
pub(super) fn covered((w, h): Point, window_width: f32) -> Vec<Rect> {
    let mut out = vec![Rect::new(10., h - 40., 275., 30.)];
    if window_width > NARROW {
        out.push(Rect::new(w - 244., 10., 232., 16.));
    }
    out
}

impl Scheme {
    pub(super) fn legend(&self, c: &Theme, window_width: f32) -> Option<Div> {
        let dot = |color: Hsla, word: &'static str| {
            div().flex().items_center().gap(px(6.)).child(div().size(px(8.)).rounded(px(2.5)).bg(color)).child(word)
        };
        let [agent, program, you] = words::LEGEND;
        (window_width > NARROW).then(|| {
            div()
                .absolute()
                .top(px(10.))
                .right_3()
                .flex()
                .gap(px(13.))
                .text_size(px(size::SMALL))
                .text_color(c.dim)
                .child(dot(c.blue, agent))
                .child(dot(c.btn, program))
                .child(dot(c.you, you))
        })
    }

    pub(super) fn controls(&self, c: &Theme, cx: &mut Context<Self>) -> Div {
        let button = |id: &'static str, glyph, name, by: f32, cx: &mut Context<Self>| {
            Button::new(id, &self.shared, "").icon(glyph).name(name).on_click(cx.listener(
                move |this: &mut Self, _, _, cx| {
                    let goal: Look = this.stage.goal;
                    this.stage.goal = goal.turned(by, 0.);
                    cx.notify();
                },
            ))
        };
        div()
            .absolute()
            .left(px(10.))
            .bottom(px(10.))
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex()
                    .rounded(px(radius::GROUP))
                    .bg(c.menu)
                    .shadow(c.shs())
                    .child(button("left", Icon::Undo, words::LEFT, -10., cx))
                    .child(button("right", Icon::Redo, words::RIGHT, 10., cx)),
            )
            .child(
                div()
                    .text_size(px(size::SMALL))
                    .line_height(px(size::SMALL_LINE))
                    .text_color(c.dim)
                    .child(words::HINT)
                    .child(words::LOWER),
            )
    }
}
