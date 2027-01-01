//! Начало эпика или группы с прогнозом: когда, по сколько, сколько раз позовут и кнопка «Начать».
mod banner;
mod calls;
mod night;
mod rows;
mod shown;
mod when;
pub(crate) mod words;

use bdvr::forest::Target;
use gpui::prelude::*;
use gpui::{Context, Entity, Focusable, ScrollHandle, Window, div, px};

pub use calls::Card;
pub(crate) use shown::said;

use crate::parts::{Input, Scroll, Shared, Typed};
use crate::timeline::still;

pub struct Start {
    shared: Shared,
    scroll: Scroll,
    /// Своё время запуска.
    time: Entity<Input>,
    own_open: bool,
    bad_time: bool,
    /// Ширина середины окна.
    room: f32,
}

impl Start {
    pub fn new(shared: Shared, cx: &mut Context<Self>) -> Self {
        cx.observe(&shared.state, |_, state, cx| {
            state.update(cx, |state, cx| state.foretell(cx));
            cx.notify();
        })
        .detach();
        let time = cx.new(|cx| Input::new(&shared, words::OWN, cx).placeholder(words::OWN_HINT));
        cx.subscribe(&time, |start: &mut Self, _, event: &Typed, cx| {
            if *event == Typed::Submit {
                start.set_own(cx);
            }
        })
        .detach();
        Self { shared, scroll: Scroll::of(ScrollHandle::new()), time, own_open: false, bad_time: false, room: 0. }
    }

    pub fn fit(&mut self, room: f32) {
        self.room = room;
    }

    fn toggle_own(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        (self.own_open, self.bad_time) = (!self.own_open, false);
        if self.own_open {
            self.time.focus_handle(cx).focus(window, cx);
        }
        cx.notify();
    }

    fn set_own(&mut self, cx: &mut Context<Self>) {
        let now = self.shared.state.read(cx).now();
        let at = when::typed(self.time.read(cx).text()).and_then(|time| when::own(now, time));
        self.bad_time = at.is_none();
        if at.is_some() {
            self.shared.state.update(cx, |state, cx| {
                state.choose_at(at);
                cx.notify();
            });
        }
        cx.notify();
    }

    /// Заголовок и подпись: название эпика и что он ещё не начат.
    pub fn heading(&self, cx: &gpui::App) -> (String, String) {
        let starting = self.shared.state.read(cx).starting();
        let target = starting.target();
        let name = target.map(|t| t.name().to_owned()).unwrap_or_default();
        let Some(view) = starting.view() else { return (name, words::READING.into()) };
        let title = view.progress.as_ref().and_then(|p| p.title.clone()).unwrap_or(name);
        (title, words::fresh(view.queue.len(), matches!(target, Some(Target::Epic(_)))))
    }
}

impl Render for Start {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.shared.theme(window);
        let (title, said) = self.heading(cx);
        let header = crate::top::page(&self.shared, c, title, said, cx);
        let state = self.shared.state.read(cx);
        let now = state.now();
        let starting = state.starting();
        let refused = starting.refused().map(str::to_owned);
        let idle = starting
            .start()
            .filter(|s| !s.led)
            .map(|s| s.command.as_deref().map_or_else(|| words::IDLE_BARE.into(), words::idle));
        let ahead = starting.view().and_then(|view| still(&c, view, now));
        let ready = starting.view().is_some();
        // Пока первый расчёт не пришёл, выбирать ещё не из чего.
        let missing = (!ready).then(|| {
            let gone = starting.gone() && state.view().is_some_and(|v| !v.reading);
            div().text_color(c.dim).child(if gone { words::NOTHING } else { words::READING })
        });
        let body = div().flex().flex_col().gap(px(9.)).pt(px(16.)).pb(px(8.)).children(missing);
        // В узкой середине полоса прокрутки ложилась бы на содержимое; в широкой раскладка — по образцу.
        let body = body.when(self.room < 760., |body| body.pr(px(12.)));
        let body = if ready {
            let alert = |said: String| div().text_color(c.youtx).child(said);
            body.child(self.when(&c, cx))
                .children(self.own_row(&c, cx))
                .children(refused.map(alert))
                .children(idle.map(alert))
                .child(self.calls(&c, cx))
                .children(self.night_strip(&c, cx))
                .children(self.unclear_banner(&c, cx))
                .children(self.table(&c, self.room, window, cx).map(|table| table.pt(px(5.))))
                .children(ahead.map(|ahead| ahead.pt(px(8.))))
        } else {
            body
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .pt_3()
            .child(header)
            .child(div().flex_1().min_h_0().child(self.scroll.area("start", &c, body)))
    }
}
