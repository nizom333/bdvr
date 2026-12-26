//! Первое чтение папки затянулось: система могла спросить о доступе к ней, и окно объясняет, чего ждёт.
use std::time::Duration;

use gpui::prelude::*;
use gpui::{Context, FontWeight, Task, Window, canvas, div, px};

use crate::parts::Shared;
use crate::theme::size;
use crate::words;

/// Быстрое чтение объяснять незачем: срок тот же, что в старом окне (`Access.vue`).
const LONG: Duration = Duration::from_millis(500);

pub struct Access {
    shared: Shared,
    timer: Option<Task<()>>,
    due: bool,
}

impl Access {
    pub fn new(shared: Shared, cx: &mut Context<Self>) -> Self {
        cx.observe(&shared.state, |this: &mut Self, _, cx| this.follow(cx)).detach();
        let mut access = Self { shared, timer: None, due: false };
        access.follow(cx);
        access
    }

    /// Ждём достаточно долго, чтобы сказать об этом вместо середины окна.
    pub fn due(&self) -> bool {
        self.due
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        let state = self.shared.state.read(cx);
        let unread = |v: &bdvr::view::View| v.reading && v.queue.is_empty() && v.land.is_none();
        // Отказ уже сказал, почему пусто.
        let waits = state.view().is_none_or(unread) && state.refused().is_none();
        if !waits {
            self.timer = None;
            if std::mem::take(&mut self.due) {
                cx.notify();
            }
        } else if self.timer.is_none() {
            self.timer = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(LONG).await;
                let _ = this.update(cx, |this, cx| {
                    this.due = true;
                    cx.notify();
                });
            }));
        }
    }
}

impl Render for Access {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.shared.theme(window);
        let flow = self.shared.flow.clone();
        let spot = canvas(move |bounds, _, _| flow.mark("access", bounds), |_, _, _, _| {});
        let line = |said: &'static str| div().max_w(px(420.)).line_height(px(size::LINE)).child(said);
        let head = line(words::READING).text_size(px(15.)).font_weight(FontWeight::SEMIBOLD);
        let body = div().size_full().flex().flex_col().items_center().justify_center().gap(px(10.));
        let body = body.relative().p(px(24.)).text_center().child(head);
        // О доступе к папке спрашивает только Mac.
        let body = match cfg!(target_os = "macos") {
            true => body.child(line(words::ACCESS_ASK)).child(line(words::ACCESS_LATER).text_color(c.dim)),
            false => body,
        };
        body.child(spot.absolute().top_0().left_0().size_full())
    }
}
