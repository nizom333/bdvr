//! Что стоит над строками и под ними: названия колонок и «+ Задача».
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, div, px};

use super::row::{GAP, HIGH, Widths};
use super::{List, NewTask, words};
use crate::parts::{Icon, icon, step_icon};
use crate::theme::{Theme, size};

impl List {
    pub(super) fn add(&self, c: &Theme, cx: &mut Context<Self>) -> AnyElement {
        div()
            .h(px(HIGH + GAP))
            .child(
                div()
                    .id("list-add")
                    .aria_label(words::ADD)
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(30.))
                    .mr(px(9.))
                    .px(px(12.))
                    .rounded(px(4.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(c.dim)
                    .cursor_pointer()
                    .hover(|s| s.bg(c.hl))
                    .child(icon(Icon::Plus, 14., c.dim))
                    .child(words::ADD)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(NewTask))),
            )
            .into_any_element()
    }

    pub(super) fn heads(&self, c: &Theme) -> Div {
        let w = Widths::of(self.room);
        let cell = |wide: f32| div().flex().flex_none().items_center().gap(px(5.)).w(px(wide)).overflow_hidden();
        let steps = words::STEPS.iter().enumerate().map(|(i, (step, name))| {
            let ink = if i == 0 { c.blue } else { c.ink };
            cell(if i == 3 { w.merge } else { w.step })
                .when(w.narrow, |d| d.justify_center())
                .child(icon(step_icon(*step), 12., ink))
                .when(!w.narrow, |d| d.child(*name))
        });
        div()
            .flex()
            .flex_none()
            .gap(px(GAP))
            .h(px(18.))
            .mt(px(6.))
            .mb(px(4.))
            .mr(px(9.))
            .text_size(px(size::SMALL))
            .font_weight(FontWeight::MEDIUM)
            .text_color(c.dim)
            .whitespace_nowrap()
            .child(div().flex_1().min_w_0().pl(px(12.)).child(words::TASK))
            .children((!w.tight).then(|| cell(w.mode).when(!w.narrow, |d| d.pl(px(12.)).child(words::MODE))))
            .children(steps)
    }
}
