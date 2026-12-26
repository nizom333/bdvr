//! Панель слева: задачи очереди, по нажатию — выбор.
mod words;

use gpui::prelude::*;
use gpui::{Context, FontWeight, SharedString, Window, div, px};

use crate::parts::{Part, Scroll, Shared, tone_of};
use crate::theme::{radius, size};

pub const WIDTH: f32 = size::SIDE;

pub struct Side {
    shared: Shared,
    scroll: Scroll,
}

impl Side {
    pub fn new(shared: Shared, cx: &mut Context<Self>) -> Self {
        cx.observe(&shared.state, |_, _, cx| cx.notify()).detach();
        Self { shared, scroll: Scroll::default() }
    }
}

impl Part for Side {}

impl Render for Side {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.shared.theme(window);
        let state = self.shared.state.read(cx);
        let rows = state.view().into_iter().flat_map(|v| &v.queue).enumerate().map(|(i, row)| {
            let id = row.id.clone();
            let (back, ink) = c.cube(tone_of(row));
            let chosen = state.picked() == Some(row.id.as_str());
            let picked = self.shared.state.clone();
            div()
                .id(("row", i))
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .h(px(32.))
                .px_2()
                .rounded(px(radius::BUTTON_SMALL))
                .when(chosen, |d| d.bg(c.hl2))
                .when(!chosen, |d| d.hover(move |d| d.bg(c.hl)))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .justify_center()
                        .items_center()
                        .size(px(21.))
                        .rounded(px(radius::BADGE))
                        .bg(back)
                        .text_color(ink)
                        .text_size(px(11.))
                        .font_weight(FontWeight::BOLD)
                        .child(row.number.clone()),
                )
                .child(div().flex_1().min_w_0().truncate().child(SharedString::from(row.title.clone())))
                .on_click(move |_, _, cx| {
                    picked.update(cx, |state, cx| {
                        state.pick(id.clone());
                        cx.notify();
                    })
                })
        });
        let rows: Vec<_> = rows.collect();
        let list = div().flex().flex_col().gap(px(1.)).px_2().pb_2().id("tasks").aria_label(words::NAME).children(rows);
        div().size_full().flex().flex_col().pt(px(44.)).bg(c.side).child(self.scroll.area("side", &c, list))
    }
}
