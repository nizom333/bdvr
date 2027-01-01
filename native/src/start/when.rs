//! Когда начать, по сколько задач сразу и главная кнопка.
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, div, px};
use jiff::civil::Time;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};

use super::{Start, words};
use crate::parts::{Button, Icon, Segmented};
use crate::theme::Theme;
use crate::words as say;

/// Ближайшее «час:минута» после `now`.
pub(super) fn own(now: Timestamp, time: Time) -> Option<Timestamp> {
    let today = now.to_zoned_datetime(TimeZone::system());
    let at = TimeZone::system().to_timestamp(today.date().to_datetime(time)).ok()?;
    if at > now { Some(at) } else { on_next_day(now, time) }
}

/// Завтра — всегда следующий день, даже если назначенного часа сегодня ещё не было.
fn on_next_day(now: Timestamp, time: Time) -> Option<Timestamp> {
    let day = now.to_zoned_datetime(TimeZone::system()).date().checked_add(1.day()).ok()?;
    TimeZone::system().to_timestamp(day.to_datetime(time)).ok()
}

fn night(now: Timestamp) -> Option<Timestamp> {
    own(now, Time::constant(23, 0, 0, 0))
}

fn tomorrow(now: Timestamp) -> Option<Timestamp> {
    on_next_day(now, Time::constant(9, 0, 0, 0))
}

/// `часы:минуты`, как их набирают руками.
pub(super) fn typed(text: &str) -> Option<Time> {
    let (hour, minute) = text.trim().split_once(':')?;
    Time::new(hour.parse().ok()?, minute.parse().ok()?, 0, 0).ok()
}

impl Start {
    /// Что сделает главная кнопка.
    pub fn button(&self, cx: &gpui::App) -> String {
        let starting = self.shared.state.read(cx).starting();
        let after = starting.start().and_then(|s| s.after);
        match starting.at() {
            _ if starting.planned() => words::CANCEL.into(),
            Some(at) if Some(at) == night(self.shared.state.read(cx).now()) => words::NIGHT_PUT.into(),
            at @ Some(_) if at == tomorrow(self.shared.state.read(cx).now()) => words::MORNING_PUT.into(),
            Some(at) => words::start_at(&say::clock(at.as_second())),
            None if after.is_some() => words::PUT.into(),
            None => words::START.into(),
        }
    }

    pub(super) fn when(&self, c: &Theme, cx: &mut Context<Self>) -> Div {
        let state = self.shared.state.read(cx);
        let now = state.now();
        let starting = state.starting();
        let (at, parallel, level, sending) = (starting.at(), starting.parallel(), starting.level(), starting.sending());
        let after = starting.start().and_then(|s| s.after);
        let ready = [None, night(now), tomorrow(now)];
        // Свой срок — это последний вариант, значок часов.
        let chosen = ready.iter().position(|ready| *ready == at).unwrap_or(ready.len());
        let clock = |at: Option<Timestamp>| say::clock(at.unwrap_or(now).as_second());
        let mut whens = Segmented::new("when", &self.shared, chosen).tight();
        let notes = [clock(after), clock(ready[1]), clock(ready[2])];
        let names = [(words::NEXT, Icon::Auto), (words::NIGHT, Icon::Moon), (words::TOMORROW, Icon::Sun)];
        for ((name, glyph), note) in names.into_iter().zip(notes) {
            whens = whens.choice(name, Some(glyph)).note(note);
        }
        let state = self.shared.state.clone();
        let start = cx.weak_entity();
        let whens = whens.glyph(words::OWN, Icon::Clock).on_pick(move |i, window, cx| match ready.get(i) {
            Some(at) => state.update(cx, |state, cx| {
                state.choose_at(*at);
                cx.notify();
            }),
            None => {
                start.update(cx, |start, cx| start.toggle_own(window, cx)).ok();
            }
        });
        // Три сразу бывает только из настроек проекта: без них выбор из двух.
        let many = if parallel > 2 { 3 } else { 2 };
        let mut counts = Segmented::new("parallel", &self.shared, usize::from(parallel.saturating_sub(1))).tight();
        for name in &words::PARALLEL[..many] {
            counts = counts.choice(*name, None);
        }
        let state = self.shared.state.clone();
        let counts = counts.on_pick(move |i, _, cx| {
            state.update(cx, |state, cx| {
                state.choose(i as u8 + 1, level);
                cx.notify();
            })
        });
        let state = self.shared.state.clone();
        let main = Button::new("start", &self.shared, self.button(cx))
            .icon(Icon::Play)
            .primary()
            .busy(sending)
            .on_click(move |_, _, cx| state.update(cx, |state, cx| state.begin(cx)));
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .child(div().w(px(76.)).flex_none().font_weight(FontWeight::SEMIBOLD).text_color(c.ink).child(words::ROW))
            .child(whens)
            .child(counts)
            .child(div().ml_auto().flex_none().child(main))
    }

    /// Поле своего времени: видно, пока его открыли или выбран срок не из готовых.
    pub(super) fn own_row(&self, c: &Theme, cx: &mut Context<Self>) -> Option<Div> {
        let state = self.shared.state.read(cx);
        let (now, at) = (state.now(), state.starting().at());
        let custom = at.is_some() && at != night(now) && at != tomorrow(now);
        if !self.own_open && !custom {
            return None;
        }
        let bad = self.bad_time.then(|| div().text_color(c.youtx).child(words::OWN_BAD));
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .pl(px(82.))
                .child(div().text_color(c.dim).child(words::OWN))
                .child(div().w(px(90.)).child(self.time.clone()))
                .children(bad),
        )
    }
}
