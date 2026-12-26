//! Задачи будущей очереди — теми же строками, что и «Список» идущей.
use crate::parts::reach;
use gpui::prelude::*;
use gpui::{Context, Div, Role, SharedString, Window, div, px};

use super::Start;
use crate::list::{GAP, HIGH, Line, Widths, column, heads};
use crate::theme::Theme;

impl Start {
    /// `room` — ширина середины окна.
    pub(super) fn table(&self, c: &Theme, room: f32, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let state = self.shared.state.read(cx);
        let starting = state.starting();
        let (view, unclear) = (starting.view()?, &starting.start()?.unclear);
        let (now, picked) = (state.now(), state.picked().map(str::to_owned));
        let widths = Widths::of(room);
        let rows: Vec<_> = view
            .queue
            .iter()
            .enumerate()
            .map(|(at, row)| {
                let line = Line {
                    view,
                    row,
                    now,
                    widths,
                    picked: picked.as_deref() == Some(row.id.as_str()),
                    at,
                    of: view.queue.len(),
                    done: None,
                    column: None,
                    warn: unclear.contains(&row.id),
                };
                let (id, state) = (row.id.clone(), self.shared.state.clone());
                let said = format!("{} {}, {}", row.number, row.title, row.words);
                let pressed = div().id(SharedString::from(format!("start-{}", row.id)));
                reach(pressed, Role::Button, said, c.blue.opacity(0.7))
                    .h(px(HIGH + GAP))
                    .on_click(move |_, _, cx| {
                        state.update(cx, |state, cx| {
                            state.pick(id.clone());
                            cx.notify();
                        })
                    })
                    .child(line.render(c, None, window, cx))
            })
            .collect();
        let whole = column(c, view, room < 700., true, now);
        let tasks = div().flex().flex_col().flex_1().min_w_0().child(heads(c, widths)).children(rows);
        Some(div().flex().child(tasks).children(whole))
    }
}
