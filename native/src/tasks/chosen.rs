//! Выбранные задачи: колонка справа, а в тесном окне — полоса снизу. Режим и действия — сразу всем.
use crate::parts::reach;
use bdvr::view::{Mode, Row};
use bdvr_desk::act::{Act, Way};
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, KeyDownEvent, Role, Stateful, div, px};

use super::row::mode_icon;
use super::{Doing, Tasks, words};
use crate::list::words::mode;
use crate::parts::{Button, Icon, icon};
use crate::theme::{Theme, radius, size};

pub(super) const WAYS: [Way; 5] = [Way::Rule, Way::Auto, Way::Stop, Way::Step, Way::Mine];

/// Значки и названия режимов в порядке [`WAYS`].
pub(super) fn ways() -> [(Icon, &'static str); 5] {
    let of = |of: Mode| (mode_icon(of), mode(of));
    [(Icon::Rule, words::BY_RULE), of(Mode::Auto), of(Mode::Stop), of(Mode::Step), of(Mode::Mine)]
}

/// Какой из [`WAYS`] выбран у задачи самой: без своей метки — «По правилу».
pub(super) fn way_of(row: &Row) -> usize {
    match row.mode {
        _ if !row.own => 0,
        Mode::Auto => 1,
        Mode::Stop => 2,
        Mode::Step => 3,
        Mode::Mine => 4,
    }
}

/// Где режим останавливает: та же дорожка, что в столбце «Путь».
fn way_line(way: Way, c: Theme) -> Div {
    let mark = |left: f32, top: f32, width: f32, height: f32| {
        div().absolute().left(px(left)).top(px(top)).w(px(width)).h(px(height)).bg(c.you)
    };
    div()
        .relative()
        .flex_none()
        .w(px(84.))
        .h(px(11.))
        .children((0..11).map(|n| div().absolute().left(px(n as f32 * 8.)).top(px(5.)).w(px(4.)).h(px(1.)).bg(c.faint)))
        .when(way == Way::Mine, |d| d.child(mark(0., 2., 19., 7.).rounded(px(radius::BAR))))
        .when(matches!(way, Way::Stop | Way::Step), |d| d.child(mark(62., 0., 2., 11.)))
        .when(way == Way::Step, |d| d.child(mark(10., 0., 2., 11.)))
}

impl Tasks {
    pub(super) fn column_panel(&self, c: Theme, cx: &mut Context<Self>) -> Div {
        let state = self.shared.state.read(cx);
        let rows = state.view().map(|v| self.rows(v)).unwrap_or_default();
        let numbers = rows.iter().map(|r| r.number.as_str()).collect::<Vec<_>>().join(", ");
        // Общий режим отмечен, только когда он у всех один.
        let mut chosen = rows.iter().map(|r| way_of(r));
        let common = chosen.next().filter(|first| chosen.all(|way| way == *first));
        let head = div()
            .flex()
            .flex_col()
            .child(div().text_size(px(size::SMALL)).text_color(c.dim).child(words::CHOSEN))
            .child(
                div()
                    .text_size(px(size::HEAD))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(crate::words::tasks(self.picked.chosen.len())),
            )
            .child(div().text_color(c.dim).child(numbers));
        let options = ways().into_iter().enumerate().map(|(n, way)| self.option(n, way, common == Some(n), c, cx));
        let modes = div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(div().mb(px(4.)).font_weight(FontWeight::SEMIBOLD).child(words::MODE_ALL))
            .children(options);
        let body = div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(16.))
            .p(px(14.))
            .rounded(px(radius::PANEL))
            .bg(c.side)
            .child(head)
            .child(modes)
            .child(self.acts(false, c, cx))
            .children(self.said(c));
        div().flex_none().h_full().pr(px(crate::inspector::MARGIN)).py(px(crate::inspector::MARGIN)).child(body)
    }

    pub(super) fn bar(&self, c: Theme, cx: &mut Context<Self>) -> Div {
        let count = crate::words::tasks(self.picked.chosen.len());
        let glyphs = ways().into_iter().enumerate().map(|(n, (glyph, name))| {
            let tasks = cx.entity();
            let button = Button::new(("way", n), &self.shared, "").icon(glyph).name(name).quiet();
            let button = button.busy(self.busy == Some(Doing::Mode(n)));
            button.on_click(move |_, _, cx| tasks.update(cx, |tasks, cx| tasks.set_mode(n, cx)))
        });
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(6.))
            .mx(px(14.))
            .mb(px(8.))
            .p(px(8.))
            .rounded(px(radius::PANEL))
            .bg(c.side)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(count))
                    .child(div().flex().children(glyphs))
                    .child(self.acts(true, c, cx)),
            )
            .children(self.said(c))
    }

    fn said(&self, c: Theme) -> Option<Div> {
        self.trouble.clone().map(|why| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .text_color(c.youtx)
                .child(icon(Icon::Warn, 14., c.youtx))
                .child(div().min_w_0().child(why))
        })
    }

    fn option(
        &self,
        n: usize,
        (glyph, name): (Icon, &'static str),
        on: bool,
        c: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let glyph = if self.busy == Some(Doing::Mode(n)) { Icon::Update } else { glyph };
        reach(div().id(("mode", n)), Role::RadioButton, name, c.blue.opacity(0.7))
            .aria_selected(on)
            .flex()
            .items_center()
            .gap(px(9.))
            .h(px(30.))
            .px(px(9.))
            .rounded(px(radius::BUTTON))
            .when(on, |d| d.bg(c.btn).text_color(c.btnt))
            .when(!on, |d| d.hover(move |d| d.bg(c.hl)))
            .child(icon(glyph, 14., if on { c.btnt } else { c.ink }))
            .child(div().flex_1().min_w_0().truncate().child(name))
            .child(way_line(WAYS[n], c))
            .on_click(cx.listener(move |tasks, _, _, cx| tasks.set_mode(n, cx)))
    }

    fn set_mode(&mut self, n: usize, cx: &mut Context<Self>) {
        let act = Act::Mode { issues: self.picked.chosen.clone(), mode: WAYS[n] };
        self.run(Doing::Mode(n), act, false, cx);
    }

    /// Кнопки действий; `row` — в полосе они стоят в ряд.
    fn acts(&self, row: bool, c: Theme, cx: &mut Context<Self>) -> Div {
        let button = |id: &'static str, words: &'static str, doing: Doing| {
            Button::new(id, &self.shared, words)
                .busy(self.busy == Some(doing))
                .disabled(self.busy.is_some() && self.busy != Some(doing))
        };
        let act = |doing: Doing, make: fn(Vec<String>) -> Act| {
            let tasks = cx.entity();
            move |_: &gpui::ClickEvent, _: &mut gpui::Window, cx: &mut gpui::App| {
                tasks.update(cx, |tasks, cx| {
                    let act = make(tasks.picked.chosen.clone());
                    tasks.run(doing, act, true, cx);
                });
            }
        };
        let first = button("first", words::FIRST, Doing::First)
            .icon(Icon::First)
            .primary()
            .on_click(act(Doing::First, |issues| Act::First { issues }));
        let ask_name = |doing: Doing| {
            let tasks = cx.entity();
            move |_: &gpui::ClickEvent, _: &mut gpui::Window, cx: &mut gpui::App| {
                tasks.update(cx, |tasks, cx| {
                    tasks.naming = Some(doing);
                    tasks.grab = Some(gpui::Focusable::focus_handle(&tasks.group, cx));
                    cx.notify();
                });
            }
        };
        let group = button("group", words::GROUP, Doing::Group).on_click(ask_name(Doing::Group));
        let start = button("start", words::START, Doing::Start).on_click(ask_name(Doing::Start));
        let merge =
            button("merge", words::MERGE, Doing::Merge).on_click(act(Doing::Merge, |issues| Act::Merge { issues }));
        let defer =
            button("defer", words::DEFER, Doing::Defer).on_click(act(Doing::Defer, |issues| Act::Defer { issues }));
        let rest = div().flex().flex_wrap().gap(px(6.)).child(group).child(start).child(merge).child(defer);
        let name = self.naming.map(|_| {
            let escape = cx.listener(|tasks, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "escape" {
                    tasks.leave(window, cx);
                    cx.stop_propagation();
                }
            });
            let tasks = cx.entity();
            let add = Button::new("add", &self.shared, words::ADD)
                .on_click(move |_, _, cx| tasks.update(cx, |tasks, cx| tasks.put_in_group(cx)));
            let field = div().flex_1().min_w(px(120.)).px(px(9.)).py(px(5.)).rounded(px(radius::BUTTON)).bg(c.tile);
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(field.on_key_down(escape).child(self.group.clone()))
                .child(add)
        });
        let all = div().flex().gap(px(6.)).child(first).child(rest).children(name);
        if row { all.flex_wrap().items_center() } else { all.flex_col() }
    }
}
