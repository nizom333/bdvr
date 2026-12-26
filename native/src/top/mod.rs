//! Шапка: что делается, сколько сделано и путь выбранной задачи по шагам.
mod words;

use bdvr::list::Mark;
use gpui::prelude::*;
use gpui::{Context, FontWeight, Window, div, px};

use crate::parts::{Part, Shared, StepTile, progress};
use crate::theme::{radius, size};
use crate::words as say;

pub struct Top {
    shared: Shared,
}

impl Top {
    pub fn new(shared: Shared, cx: &mut Context<Self>) -> Self {
        cx.observe(&shared.state, |_, _, cx| cx.notify()).detach();
        Self { shared }
    }
}

impl Part for Top {}

impl Render for Top {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.shared.theme(window);
        let state = self.shared.state.read(cx);
        let view = state.view();
        let title = view.and_then(|v| v.progress.as_ref()?.title.clone()).unwrap_or_else(|| words::TITLE.to_owned());
        let (done, all) =
            view.map_or((0, 0), |v| (v.queue.iter().filter(|r| r.mark == Mark::Done).count(), v.queue.len()));
        let share = if all == 0 { 0. } else { done as f32 / all as f32 };
        let steps = state.row().map(|row| {
            row.steps
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    let tile = StepTile::new(("step", i), c, s.name, s.state, say::step(Some(s.name)));
                    div().flex_1().min_w_0().child(
                        tile.program(row.program).busy(s.state == bdvr::view::State::Now && row.mark == Mark::Works),
                    )
                })
                .collect::<Vec<_>>()
        });
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap_2()
            .p_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(size::HEAD))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(div().flex_none().text_color(c.dim).child(words::done(done, all)))
                    .child(div().flex_none().w(px(120.)).child(progress(share, c.blue, c.hl2))),
            )
            .child(
                div()
                    .flex()
                    .gap(px(3.))
                    .px(px(3.))
                    .py(px(6.))
                    .rounded(px(radius::BLOCK))
                    .bg(c.tile)
                    .children(steps.into_iter().flatten()),
            )
    }
}
