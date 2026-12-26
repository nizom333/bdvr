//! Верх экрана: назад и вперёд, название, по чему разложить, поиск, названия столбцов и строка записи.
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, KeyDownEvent, Window, div, px};

use super::row::cells;
use super::{Tasks, arrange, words};
use crate::parts::{Button, Icon, Segmented, icon};
use crate::theme::{Theme, radius, size};

impl Tasks {
    pub(super) fn header(&self, c: Theme, cx: &mut Context<Self>) -> Div {
        let state = self.shared.state.read(cx);
        let said = state.view().map(|v| v.project.clone()).unwrap_or_else(|| words::READING.into());
        let group = || div().flex().flex_none().p(px(1.)).rounded(px(radius::GROUP)).bg(c.tile);
        let to = self.shared.state.clone();
        let walk = move |id: &'static str, glyph, name: &'static str, back: bool| {
            let to = to.clone();
            Button::new(id, &self.shared, "").icon(glyph).name(name).quiet().on_click(move |_, _, cx| {
                to.update(cx, |state, cx| {
                    if back {
                        state.back()
                    } else {
                        state.forward()
                    }
                    cx.notify();
                });
            })
        };
        let trail = group()
            .child(walk("back", Icon::Left, words::BACK, true).disabled(!state.can_back()))
            .child(walk("forward", Icon::Right, words::FORWARD, false).disabled(!state.can_forward()));
        let name = div()
            .flex()
            .flex_col()
            .justify_center()
            .min_w(px(60.))
            .h(px(34.))
            .child(
                div()
                    .truncate()
                    .text_size(px(size::TITLE))
                    .line_height(px(19.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(words::TITLE),
            )
            .child(
                div()
                    .truncate()
                    .text_size(px(size::SMALL))
                    .line_height(px(size::SMALL_LINE))
                    .text_color(c.dim)
                    .child(said),
            );
        let chosen = arrange::BY.iter().position(|by| *by == self.by).unwrap_or(0);
        let mut by = Segmented::new("by", &self.shared, chosen);
        for words in words::BY {
            by = by.choice(words, None);
        }
        let tasks = cx.entity();
        let by = by.on_pick(move |i, _, cx| tasks.update(cx, |tasks, cx| tasks.arrange(arrange::BY[i], cx)));
        let tasks = cx.entity();
        let laid = Segmented::new("as", &self.shared, usize::from(self.boards))
            .glyph(words::AS_TABLE, Icon::Line)
            .glyph(words::AS_BOARDS, Icon::Board)
            .on_pick(move |i, _, cx| tasks.update(cx, |tasks, cx| tasks.lay(i == 1, cx)));
        let leave = cx.listener(|tasks, e: &KeyDownEvent, window, cx| {
            if e.keystroke.key == "escape" {
                tasks.leave(window, cx);
                cx.stop_propagation();
            }
        });
        let find = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .w(px(150.))
            .min_w(px(80.))
            .h(px(28.))
            .px(px(9.))
            .rounded(px(radius::BUTTON))
            .bg(c.tile2)
            .child(icon(Icon::Search, 14., c.dim))
            .child(div().flex_1().min_w_0().on_key_down(leave).child(self.find.clone()));
        let tasks = cx.entity();
        let search = Button::new("search", &self.shared, "").icon(Icon::Search).name(words::FIND_NAME).quiet();
        let search = search.on_click(move |_, _, cx| tasks.update(cx, |tasks, cx| tasks.search(cx)));
        // Паузу ставят только идущей очереди: как в заголовке очереди.
        let pause = state.view().filter(|v| v.running && v.land.is_none()).map(|_| {
            let paused = state.paused();
            let (glyph, name) = if paused { (Icon::Play, words::RESUME) } else { (Icon::Pause, words::PAUSE) };
            let to = self.shared.state.clone();
            let button = Button::new("pause", &self.shared, "").icon(glyph).name(name).quiet();
            button.on_click(move |_, _, cx| to.update(cx, |s, cx| s.pause(!paused, cx)))
        });
        let to = self.shared.state.clone();
        let panel = Button::new("panel", &self.shared, "").icon(Icon::Insp).name(words::PANEL).quiet();
        let panel = panel.on_click(move |_, _, cx| {
            to.update(cx, |state, cx| {
                state.toggle_inspector();
                cx.notify();
            })
        });
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(px(10.))
            .pt_3()
            .pb(px(6.))
            .px(px(14.))
            .child(trail)
            .child(name)
            .child(laid)
            .child(by)
            .child(find)
            .child(group().ml_auto().children(pause).child(search).child(panel))
    }

    pub(super) fn names(&self, c: Theme, window: &Window) -> Div {
        // В узком окне от режима и сложности остаются значки: слову в их столбце не поместиться.
        let narrow = super::row::narrow(window);
        let [mode, level] = [words::MODE, words::LEVEL].map(|n| if narrow { "" } else { n });
        let names = [words::NUMBER, words::TASK, words::SAID, words::PATH, mode, level];
        let [number, task, said, path, mode, level] = names.map(|n| div().child(n).into_any_element());
        cells(window, [div().into_any_element(), number, task, said, path, mode, level])
            .flex_none()
            .mx(px(14.))
            .h(px(28.))
            .border_b_1()
            .border_color(c.hl)
            .text_size(px(size::SMALL))
            .font_weight(FontWeight::MEDIUM)
            .text_color(c.dim)
    }

    /// Строка, что записывает задачу по `Enter`, и отказ под ней.
    pub(super) fn write_row(&self, c: Theme, cx: &mut Context<Self>) -> Div {
        let leave = cx.listener(|tasks, e: &KeyDownEvent, window, cx| {
            if e.keystroke.key == "escape" {
                if let Some(back) = tasks.back.take() {
                    window.focus(&back, cx);
                }
                cx.stop_propagation();
            }
        });
        let row = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(34.))
            .px(px(12.))
            .rounded(px(radius::GROUP))
            .bg(c.tile)
            .child(icon(Icon::Plus, 14., c.dim))
            .child(div().flex_1().min_w_0().on_key_down(leave).child(self.write.clone()))
            .child(div().flex_none().text_size(px(size::SMALL)).text_color(c.dim).child(words::ENTER));
        let refused = self.unwritten.clone().map(|why| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .text_color(c.youtx)
                .child(icon(Icon::Warn, 14., c.youtx))
                .child(div().min_w_0().child(why))
        });
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(6.))
            .mx(px(14.))
            .mt(px(8.))
            .child(row)
            .children(self.alike_note(c, cx))
            .children(refused)
    }
}
