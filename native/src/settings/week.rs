//! Полоса недели с чертой остановки: черту двигают мышью и стрелками.
use bdvr::settings::{self, Value};
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Role};
use gpui::{SharedString, Window, canvas, div, px, relative};
use jiff::Timestamp;

use super::usage::{Age, ago, moment, read};
use super::{Row, Settings, money};
use crate::parts::{drag, named};
use crate::theme::{Theme, radius};

const UNREAD: &str = "Лимиты не прочитались: сколько потрачено, неизвестно.";
const READING: &str = "Лимиты читаются…";
const PASSED: &str = "Черта пройдена: новые задачи ждут сброса";
/// Ширина ручки черты.
const KNOB: f32 = 13.;

fn title(limit: u32) -> String {
    format!("Остановиться на {limit}% недели")
}

impl Settings {
    /// Полоса недели аккаунта очереди с чертой остановки.
    pub(super) fn week(&mut self, row: &'static Row, c: &Theme, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let Some(now) = self.seen(row) else { return div() };
        let limit = self.money.dragging.or(now.value.int()).unwrap_or(settings::WEEK_LIMIT);
        let at = Timestamp::now();
        let account = self.queue_account();
        let usage = self.money.usage.as_ref();
        let account = usage.and_then(|u| u.accounts.iter().find(|a| a.name == account));
        let shown = account.and_then(|a| read(a, at));
        let used = shown.as_ref().and_then(|r| r.week).map(|w| w.used.round() as u32);
        let (under, left, right) = match (&shown, used) {
            (Some(r), Some(used)) if r.age == Age::Fresh => {
                let under = match limit.checked_sub(used).filter(|n| *n > 0) {
                    Some(n) => format!("Осталось {n}% недели до остановки"),
                    None => PASSED.to_owned(),
                };
                let resets = r.week.map(|w| format!("Сброс {}", moment(w.resets, true)));
                (under, format!("Потрачено {used}%"), resets.unwrap_or_default())
            }
            (Some(r), used) => {
                let was = used.map(|used| format!("Было {used}% — снято {}", ago(r.at, at)));
                (UNREAD.to_owned(), was.unwrap_or_else(|| format!("Снято {}", ago(r.at, at))), String::new())
            }
            (None, _) if usage.is_none() => (READING.to_owned(), String::new(), String::new()),
            _ => (UNREAD.to_owned(), String::new(), String::new()),
        };
        let age = shown.as_ref().map_or(Age::Old, |r| r.age);
        let said = title(limit);
        let heading = named(div().id("week-title"), Role::Heading, said.clone()).child(said.clone());
        let mark = self.mark(row, &now, c, cx);
        let head = div()
            .flex()
            .items_center()
            .justify_between()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(heading))
            .children(mark);
        let small = |words: String| {
            let id = SharedString::from(words.clone());
            named(div().id(id), Role::Label, words.clone()).child(words)
        };
        let foot = div()
            .flex()
            .justify_between()
            .gap(px(10.))
            .text_size(px(12.))
            .text_color(c.dim)
            .children((!left.is_empty()).then(|| small(left)))
            .child(div().flex_1())
            .children((!right.is_empty()).then(|| small(right)));
        let line = self.line(row, limit, used, age, c, window, cx);
        let block = div()
            .id(row.key)
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .px(px(10.))
            .pb(px(1.))
            .map(|d| self.watched(row.key, d, cx))
            .child(head)
            .child(div().pt(px(3.)).text_color(c.dim).child(small(under)))
            .child(line)
            .child(foot)
            .on_click(cx.listener(move |this, _, _, cx| this.pick(row.key, cx)));
        div().flex().flex_col().flex_none().child(block).children(self.under(row, c, cx))
    }

    /// Имя аккаунта, на котором пойдёт очередь.
    pub(super) fn queue_account(&self) -> String {
        let entry = settings::find("queue.account").ok();
        let value = entry.zip(self.files.as_ref()).map(|(e, f)| settings::resolve(e, &f.layers).0);
        value.as_ref().and_then(Value::text).unwrap_or(settings::MAIN).to_owned()
    }

    #[allow(clippy::too_many_arguments)]
    fn line(
        &mut self,
        row: &'static Row,
        limit: u32,
        used: Option<u32>,
        age: Age,
        c: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let focus = self.money.line.get_or_insert_with(|| cx.focus_handle().tab_stop(true)).clone();
        let place = std::rc::Rc::clone(&self.money.bar);
        let part = relative(used.unwrap_or(0).min(100) as f32 / 100.);
        let back = if age == Age::Fresh { c.blue } else { c.ink.opacity(0.3) };
        let fill = used.map(|_| div().h_full().w(part).rounded(px(radius::BUTTON)).bg(back));
        let at = relative(limit as f32 / 100.);
        let knob = div().absolute().left(at).top(px(-6.)).child(
            div()
                .relative()
                .left(px(-KNOB / 2.))
                .w(px(KNOB))
                .h(px(36.))
                .flex()
                .justify_center()
                .child(div().w(px(3.)).h_full().rounded(px(2.)).bg(c.ink))
                .child(div().absolute().top(px(12.)).size(px(KNOB)).rounded(px(5.)).bg(c.ink)),
        );
        let held = self.money.dragging.is_some().then(|| drag::watch(cx.entity(), Self::dragged, Self::dropped));
        let ring = c.blue.opacity(if focus.is_focused(window) { 0.7 } else { 0. });
        let focused = focus.clone();
        named(div().id("week-line"), Role::Slider, format!("Черта остановки: {limit}%"))
            .track_focus(&focus)
            .relative()
            .mt(px(23.))
            .mb(px(10.))
            .h(px(24.))
            .rounded(px(radius::BUTTON_SMALL))
            .bg(c.tile2)
            .border_1()
            .border_color(ring)
            .cursor_pointer()
            .child(canvas(move |b, _, _| place.set(b), |_, _, _, _| {}).absolute().top_0().left_0().size_full())
            .children(fill)
            .child(knob)
            .children(held)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    window.focus(&focused, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                    this.money.dragging = this.percent(e.position.x);
                    this.pick(row.key, cx);
                }),
            )
            .on_key_down(cx.listener(move |this, e: &KeyDownEvent, _, cx| {
                let next = match e.keystroke.key.as_str() {
                    "left" => limit.saturating_sub(1).max(1),
                    "right" => (limit + 1).min(100),
                    "home" => 1,
                    "end" => 100,
                    _ => return,
                };
                cx.stop_propagation();
                this.set(row, Some(Value::Int(next)), false, cx);
            }))
    }

    fn percent(&self, x: Pixels) -> Option<u32> {
        let bar = self.money.bar.get();
        let part = f32::from(x - bar.left()) / f32::from(bar.size.width).max(1.);
        Some((part * 100.).round().clamp(1., 100.) as u32)
    }

    fn dragged(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.money.dragging.is_none() {
            return;
        }
        // Отпустили за окном: черта остаётся, где была записана.
        self.money.dragging = match e.pressed_button {
            Some(MouseButton::Left) => self.percent(e.position.x),
            _ => None,
        };
        cx.notify();
    }

    fn dropped(&mut self, cx: &mut Context<Self>) {
        let Some(limit) = self.money.dragging.take() else { return };
        let row = &money::SECTION.groups[0].rows[0];
        // Щелчок по месту, где черта и стоит, ничего не записывает.
        if self.seen(row).is_some_and(|now| now.value != Value::Int(limit)) {
            self.set(row, Some(Value::Int(limit)), false, cx);
        }
        cx.notify();
    }
}
