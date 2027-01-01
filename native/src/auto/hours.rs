//! Вкладка «По часам»: неделя по часам, которую закрашивают мышью или с клавиатуры.
use bdvr::hours::{HOURS, PRESENT, Week};
use bdvr::settings::Value;
use gpui::prelude::*;
use gpui::{
    BoxShadow, Context, Div, FocusHandle, FontWeight, KeyDownEvent, MouseButton, MouseMoveEvent, Role, div, px,
};

use super::{Auto, words};
use crate::parts::{PRESSABLE, Segmented, drag::watch, named};
use crate::theme::{Theme, size};

/// День с понедельника и час.
type At = (usize, usize);

/// Движение мыши, пока кнопка не отпущена: записывается один раз, в конце.
struct Stroke {
    on: bool,
    week: Week,
    last: At,
}

pub(super) struct Grid {
    /// 0 — часы очереди, 1 — часы человека.
    brush: usize,
    cursor: At,
    /// Откуда тянут прямоугольник с Shift.
    anchor: Option<At>,
    stroke: Option<Stroke>,
    focus: FocusHandle,
}

impl Grid {
    pub(super) fn new(cx: &mut Context<Auto>) -> Self {
        Self { brush: 0, cursor: (0, 0), anchor: None, stroke: None, focus: cx.focus_handle().tab_stop(true) }
    }

    /// Начатое и не отпущенное бросается.
    pub(super) fn leave(&mut self) {
        (self.stroke, self.anchor) = (None, None);
    }

    fn selected(&self, (day, hour): At) -> bool {
        let Some(from) = self.anchor else { return false };
        let within = |at: usize, a: usize, b: usize| (a.min(b)..=a.max(b)).contains(&at);
        within(day, from.0, self.cursor.0) && within(hour, from.1, self.cursor.1)
    }
}

impl Auto {
    /// Часы, как они записаны. Незаданные часы очереди — круглые сутки, незаданные часы человека — пусто:
    /// ядро и там и там считает «всегда», но отмечать с пустого проще, чем стирать всю неделю.
    fn saved(&self, brush: usize) -> Week {
        let layers = self.seen.as_ref().map_or(&[][..], |s| &s.layers);
        match brush {
            0 => Week::of(HOURS, layers),
            _ if self.value(PRESENT) == Value::Unset => Week::NEVER,
            _ => Week::of(PRESENT, layers),
        }
    }

    fn shown(&self, brush: usize) -> Week {
        match &self.week.stroke {
            Some(stroke) if brush == self.week.brush => stroke.week,
            _ => self.saved(brush),
        }
    }

    /// Одно движение — одна запись и одна отмена.
    fn painted(&mut self, week: Week, on: bool, cx: &mut Context<Self>) {
        let brush = self.week.brush;
        cx.notify();
        if week == self.saved(brush) {
            return;
        }
        if brush == 0 && week == Week::NEVER {
            self.error = Some(words::LAST_HOUR.into());
            return;
        }
        let change = match brush {
            0 => (HOURS, Some(week.value()).filter(|v| *v != Value::Unset)),
            // Все 168 часов пишутся словами: без них пусто.
            _ => (PRESENT, (week != Week::NEVER).then(|| Value::Text(week.to_string().into()))),
        };
        self.set_all(words::painted(brush, on), vec![change], cx);
    }

    fn press_hour(&mut self, at: At, cx: &mut Context<Self>) {
        let mut week = self.saved(self.week.brush);
        let on = !week.marked(at.0, at.1);
        week.mark(at.0, at.1, on);
        (self.week.cursor, self.week.anchor) = (at, None);
        self.week.stroke = Some(Stroke { on, week, last: at });
        cx.notify();
    }

    fn drag_to(&mut self, to: At, cx: &mut Context<Self>) {
        let Some(stroke) = &mut self.week.stroke else { return };
        let from = std::mem::replace(&mut stroke.last, to);
        if from == to {
            return;
        }
        // Быстрая мышь перескакивает клетки: закрашивается весь путь между соседними её положениями.
        let steps = from.0.abs_diff(to.0).max(from.1.abs_diff(to.1));
        let along = |a: usize, b: usize, n: usize| (a * (steps - n) + b * n + steps / 2) / steps;
        for n in 1..=steps {
            stroke.week.mark(along(from.0, to.0, n), along(from.1, to.1, n), stroke.on);
        }
        self.week.cursor = to;
        cx.notify();
    }

    fn release(&mut self, cx: &mut Context<Self>) {
        if let Some(Stroke { on, week, .. }) = self.week.stroke.take() {
            self.painted(week, on, cx);
        }
    }

    fn follow(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        // Отпустили за окном: отпускания не пришло.
        if event.pressed_button != Some(MouseButton::Left) {
            self.release(cx);
        }
    }

    /// Пробел красит час под курсором или всё выделенное с Shift.
    fn paint_selected(&mut self, cx: &mut Context<Self>) {
        let mut week = self.saved(self.week.brush);
        let (day, hour) = self.week.cursor;
        let on = !week.marked(day, hour);
        let all = (0..7).flat_map(|d| (0..24).map(move |h| (d, h)));
        for (d, h) in all.filter(|at| *at == self.week.cursor || self.week.selected(*at)) {
            week.mark(d, h, on);
        }
        self.week.anchor = None;
        self.painted(week, on, cx);
    }

    fn hour_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let (day, hour) = self.week.cursor;
        let to = match event.keystroke.key.as_str() {
            "left" => (day, hour.saturating_sub(1)),
            "right" => (day, (hour + 1).min(23)),
            "up" => (day.saturating_sub(1), hour),
            "down" => ((day + 1).min(6), hour),
            "space" | "enter" => {
                if !event.is_held {
                    self.paint_selected(cx);
                }
                return cx.stop_propagation();
            }
            "escape" if self.week.anchor.is_some() => {
                self.week.anchor = None;
                cx.notify();
                return cx.stop_propagation();
            }
            _ => return,
        };
        self.week.anchor = event.keystroke.modifiers.shift.then(|| self.week.anchor.unwrap_or((day, hour)));
        self.week.cursor = to;
        cx.notify();
        cx.stop_propagation();
    }

    pub(super) fn week(&self, c: Theme, cx: &mut Context<Self>) -> Div {
        let (works, present) = (self.shown(0), self.shown(1));
        let all = || (0..7).flat_map(|d| (0..24).map(move |h| (d, h)));
        let total = all().filter(|(d, h)| works.marked(*d, *h)).count();
        let alone = all().filter(|(d, h)| works.marked(*d, *h) && !present.marked(*d, *h)).count();
        let alone = (present != Week::NEVER).then_some(alone);
        let picked = cx.entity();
        let brush = Segmented::new("auto-brush", &self.shared, self.week.brush)
            .choice(words::BRUSHES[0], None)
            .swatch(c.btn)
            .choice(words::BRUSHES[1], None)
            .swatch(c.you)
            .on_pick(move |brush, _, cx| {
                picked.update(cx, |this, cx| {
                    this.week.brush = brush;
                    cx.notify();
                })
            });
        let said = words::hours_said(total, alone);
        let said = named(div().id("auto-hours-said"), Role::Label, said.clone()).child(said);
        let bar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(14.))
            .mb(px(12.))
            .child(named(div().id("auto-brushes"), Role::RadioGroup, words::BRUSH).child(brush))
            .child(div().text_color(c.dim).child(words::PAINT))
            .child(said.ml_auto().font_weight(FontWeight::MEDIUM));
        let small = || div().text_size(px(size::SMALL)).line_height(px(size::SMALL_LINE)).text_color(c.dim);
        let days = (0..7).map(|day| {
            let row = div().flex().gap(px(3.));
            let name = div().flex().flex_none().items_center().w(px(28.)).text_color(c.dim);
            let row = row.child(name.child(words::weekday(day)));
            row.children((0..24).map(|hour| self.hour(c, (day, hour), (works, present), cx)))
        });
        let marks = div().flex().gap(px(3.)).child(div().flex_none().w(px(28.)));
        let marks = marks.children((0..8).map(|n| small().flex_1().min_w_0().child((n * 3).to_string())));
        let grid = named(div().id("auto-week"), Role::Group, words::WEEK_GRID).flex().flex_col().gap(px(3.));
        let grid = grid.children(days).child(marks);
        div().flex().flex_col().child(bar).child(grid).child(watch(cx.entity(), Self::follow, Self::release))
    }

    fn hour(
        &self,
        c: Theme,
        at: At,
        (works, present): (Week, Week),
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (day, hour) = at;
        let (on, here) = (works.marked(day, hour), present.marked(day, hour));
        let name = words::hour_name(day, hour, on, here);
        let half = |back| div().h(px(17.)).w_full().bg(back);
        let cursor = at == self.week.cursor;
        let ring = move |color| vec![BoxShadow::new(px(0.), px(0.), color).spread_radius(px(2.))];
        named(div().id(("auto-hour", day * 24 + hour)), Role::Button, name)
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h(px(34.))
            .rounded(px(4.))
            .overflow_hidden()
            .bg(c.tile)
            .when(self.week.selected(at), |d| d.shadow(ring(c.blue)))
            .child(half(if on { c.btn } else { c.tile }).rounded_t(px(4.)))
            .child(half(if here { c.you } else { c.tile }).rounded_b(px(4.)))
            // В сетке одна остановка Tab, на часе под курсором; дальше ходят стрелками.
            .when(cursor, |d| {
                d.track_focus(&self.week.focus)
                    .key_context(PRESSABLE)
                    .focus_visible(move |s| s.shadow(ring(c.blue.opacity(0.7))))
                    .on_key_down(cx.listener(|this, e, _, cx| this.hour_key(e, cx)))
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    window.prevent_default();
                    this.press_hour(at, cx);
                }),
            )
            .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button == Some(MouseButton::Left) {
                    this.drag_to(at, cx);
                }
            }))
    }
}
