//! Отрисовка досок: колонки, узкие полосы, «+ Задача» и то, что видно во время переноса.
use crate::parts::{named, reach};
use std::rc::Rc;

use bdvr::view::{Row, View};
use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, KeyDownEvent, MouseButton, MouseDownEvent, Role, SharedString,
    Window, canvas, div, px,
};

use super::board::Column;
use super::card::card;
use super::row::sign;
use super::{Tasks, menu, words};
use crate::parts::slot::{Memory, Slot};
use crate::parts::{Icon, drag, icon};
use crate::theme::{Theme, size};

/// Уже этого колонку не сжать: дальше доски листаются вбок.
const NARROWEST: f32 = 120.;
const STRIP: f32 = 38.;
const GAP: f32 = 5.;

impl Tasks {
    pub(super) fn boards_area(&mut self, c: Theme, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let view = self.shared.state.read(cx).view().cloned();
        let Some(view) = view.filter(|v| !v.reading) else {
            let note = div().flex().justify_center().pt(px(40.)).text_color(c.dim).child(words::READING);
            return div().flex_1().min_h_0().child(note).into_any_element();
        };
        let columns = self.board_columns(&view, cx);
        self.edges.borrow_mut().clear();
        self.drawn.clear();
        let still = self.shared.motion.still(window, cx);
        self.make_room(&view, &columns, still, cx);
        let count = columns.len();
        let mut all = div().id("boards").flex().size_full().gap(px(4.));
        all = all.overflow_x_scroll().restrict_scroll_to_axis().track_scroll(&self.across);
        for (n, column) in columns.iter().enumerate() {
            all = all.child(self.column(&view, column, &columns, (n, count), still, window, cx));
        }
        let why = self.trouble.clone().or_else(|| self.shared.state.read(cx).refused().map(str::to_owned));
        let why = why.map(|why| {
            let row = div().flex().items_center().gap_2().px(px(4.)).pb(px(4.)).text_color(c.youtx);
            let said = div().id("boards-refused").aria_label(SharedString::from(why.clone())).min_w_0().child(why);
            row.child(icon(Icon::Warn, 14., c.youtx)).child(said)
        });
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .px(px(14.))
            .pb(px(crate::inspector::MARGIN))
            .children(why)
            .child(drag::watch(cx.entity(), Self::pointer, Self::release))
            .child(div().flex_1().min_h_0().child(all))
            .into_any_element()
    }

    /// Соседи переносимой по «Можно начать» расступаются там, куда она встанет.
    fn make_room(&self, view: &View, columns: &[Column], still: bool, cx: &gpui::App) {
        let Some(ready) = columns.iter().find(|c| c.key == "ready") else { return };
        let ids: Vec<&str> = ready.rows.iter().map(|r| r.id.as_str()).collect();
        let led: Vec<&str> = self.led(view, cx).iter().map(|r| r.id.as_str()).collect();
        let shift = self.under(columns).filter(|c| c.key == "ready" && self.carried.0 == "ready").and_then(|_| {
            let at = self.drag.as_ref()?.at.y;
            let from = led.iter().position(|id| *id == self.carried.1)?;
            let memory = self.memory.borrow();
            let above = |id: &&&str| **id != self.carried.1 && memory.get(**id).is_some_and(|s| s.home.center().y < at);
            let to = led.iter().filter(above).count().min(led.len() - 1);
            Some((from, to, f32::from(memory.get(&self.carried.1)?.home.size.height) + GAP))
        });
        let (from, to, step) = shift.unwrap_or((0, 0, 0.));
        drag::spread(&self.memory, &ids, from, to, step, still, cx);
    }

    #[allow(clippy::too_many_arguments)]
    fn column(
        &mut self,
        view: &View,
        column: &Column,
        columns: &[Column],
        (n, count): (usize, usize),
        still: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let c = self.shared.theme(window);
        // Во время переноса видно, кто примет карточку, а кто нет.
        let carried = self.drag.as_ref().filter(|d| d.moving).and_then(|_| {
            let row = columns.iter().flat_map(|c| &c.rows).find(|r| r.id == self.carried.1)?;
            Some((*row, self.carried.0.as_str()))
        });
        let takes = carried.map(|(row, from)| (self.accepts(view, row, from, column), from == column.key));
        let over = takes.is_some_and(|(takes, _)| takes) && self.under(columns).is_some_and(|u| u.key == column.key);
        let glyph = column.mark.map_or(Icon::Group, |mark| sign(mark, c).0);
        let tally = (column.folds || !column.rows.is_empty())
            .then(|| div().font_weight(FontWeight::MEDIUM).text_color(c.dim).child(column.rows.len().to_string()));
        let edges = Rc::clone(&self.edges);
        let key = column.key.clone();
        let seen = canvas(move |area, _, _| edges.borrow_mut().push((key, area)), |_, _, _, _| {});
        let fold = column.folds.then(|| {
            let key = column.key.clone();
            cx.listener(move |tasks: &mut Self, _: &ClickEvent, _, cx| tasks.unfold(&key, cx))
        });
        let said = format!("{}, {}", column.name, column.rows.len());
        let head = div().id(("board-head", n));
        let head = match fold {
            Some(_) => reach(head, Role::Button, said, c.blue.opacity(0.7)),
            None => named(head, Role::Heading, said),
        };
        let head = head
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .text_size(px(12.5))
            .font_weight(FontWeight::SEMIBOLD)
            .when_some(fold, |d, fold| d.cursor_pointer().on_click(fold));
        let (left, right) = (if n == 0 { 12. } else { 5. }, if n + 1 == count { 12. } else { 5. });
        let frame = div()
            .id(("board-column", n))
            .relative()
            .flex()
            .flex_col()
            .h_full()
            .rounded_l(px(left))
            .rounded_r(px(right))
            .bg(c.tile)
            .border_1()
            .border_color(gpui::transparent_black())
            .when(takes.is_some_and(|(takes, own)| takes && !own), |d| d.border_dashed().border_color(c.faint))
            .when(over, |d| d.bg(c.hl).border_color(c.ink))
            .when(takes.is_some_and(|(takes, own)| !takes && !own), |d| d.opacity(0.4))
            .child(seen.absolute().top_0().left_0().size_full());
        if column.narrow {
            // Повернуть буквы GPUI не умеет: название стоит по букве в строке.
            let letters = column.name.chars().map(|l| div().h(px(13.)).child(l.to_string()));
            let name = div().flex().flex_col().items_center().line_height(px(13.)).children(letters);
            let head = head.flex_col().py(px(9.)).child(icon(glyph, 15., c.ink)).child(name).children(tally);
            return frame.flex_none().w(px(STRIP)).child(head);
        }
        let head = head
            .h(px(32.))
            .px(px(7.))
            .whitespace_nowrap()
            .child(icon(glyph, 14., c.ink))
            .child(div().flex_1().min_w_0().truncate().child(column.name.clone()))
            .children(tally);
        let mut list = div().flex().flex_col().gap(px(GAP)).px(px(4.)).pt(px(5.)).pb(px(8.));
        for (index, row) in column.rows.iter().enumerate() {
            let slot = column.slot(&row.id);
            self.drawn.push(row.number.clone());
            list = list.child(self.slot(column, row, slot, (n, index), still, c, cx));
        }
        if column.writes() {
            list = list.child(self.new_task(c, window, cx));
        }
        let scroll = self.lists.entry(column.key.clone()).or_default();
        let area = scroll.area(("board-list", n), &c, list);
        frame.flex_1().flex_basis(px(0.)).min_w(px(NARROWEST)).child(head).child(div().flex_1().min_h_0().child(area))
    }

    /// Карточка на своём месте в колонке.
    #[allow(clippy::too_many_arguments)]
    fn slot(
        &self,
        column: &Column,
        row: &Row,
        slot: String,
        key: (usize, usize),
        still: bool,
        c: Theme,
        cx: &mut Context<Self>,
    ) -> Slot {
        let marked = self.picked.holds(&row.id);
        let held = self.drag.as_ref().filter(|d| d.moving && d.id == slot);
        let held = held.map(|d| (Some(d.at.x - d.grab.x), d.at.y - d.grab.y));
        let (of, id) = (column.key.clone(), row.id.clone());
        let click = cx.listener(move |tasks: &mut Self, e: &ClickEvent, _, cx| {
            if !std::mem::take(&mut tasks.dragged) {
                tasks.click_card(&of, &id, e.modifiers(), cx);
                tasks.shared.state.update(cx, |state, cx| state.clicked(&id, e, cx));
            }
        });
        let (of, id, at) = (column.key.clone(), row.id.clone(), slot.clone());
        let press = cx.listener(move |tasks: &mut Self, e: &MouseDownEvent, _, _| tasks.press(&of, &at, &id, e));
        let (of, menued) = (column.key.clone(), row.clone());
        let right = cx.listener(move |tasks: &mut Self, e: &MouseDownEvent, window, cx| {
            // Иначе окно следом заберёт фокус у меню, и клавиши в нём не пойдут.
            cx.stop_propagation();
            (tasks.drag, tasks.at) = (None, of.clone());
            menu::open(tasks, &menued, e.position, window, cx);
        });
        let said = format!("{} {}", row.number, row.title);
        let card = named(card(row, &slot, marked, c), Role::ListItem, said)
            .on_click(click)
            .on_mouse_down(MouseButton::Left, press)
            .on_mouse_down(MouseButton::Right, right);
        let (memory, flow) = (Memory::clone(&self.memory), self.shared.flow.clone());
        Slot { id: slot, key, held, still, memory, flow, child: Some(card.into_any_element()) }
    }

    /// «+ Задача» внизу колонки, после нажатия — строка для названия.
    fn new_task(&mut self, c: Theme, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let field = gpui::Focusable::focus_handle(&self.write, cx);
        // Ушли из пустой строки — она снова кнопка.
        if self.writing
            && self.grab.is_none()
            && !field.is_focused(window)
            && self.write.read(cx).text().trim().is_empty()
        {
            self.writing = false;
        }
        let slot = div().flex().flex_col().flex_none().gap(px(4.));
        if self.writing {
            let escape = cx.listener(|tasks: &mut Self, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "escape" {
                    tasks.writing = false;
                    tasks.write.update(cx, |write, cx| write.set_text("", cx));
                    tasks.leave(window, cx);
                    cx.stop_propagation();
                }
            });
            let input = div().px(px(9.)).py(px(7.)).rounded(px(9.)).bg(c.pop).border_1().border_color(c.line);
            let refused = self.unwritten.clone().map(|why| div().px(px(4.)).text_color(c.youtx).child(why));
            return slot.child(input.on_key_down(escape).child(self.write.clone())).children(refused);
        }
        let button = reach(div().id("board-add"), Role::Button, words::WRITE_NAME, c.blue.opacity(0.7))
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(10.))
            .h(px(32.))
            .rounded(px(9.))
            .text_size(px(size::FONT))
            .font_weight(FontWeight::MEDIUM)
            .text_color(c.dim)
            .cursor_pointer()
            .hover(|s| s.bg(c.hl))
            .child(icon(Icon::Plus, 14., c.dim))
            .child(words::ADD_TASK)
            .on_click(cx.listener(|tasks: &mut Self, _, _, cx| {
                tasks.writing = true;
                tasks.grab = Some(gpui::Focusable::focus_handle(&tasks.write, cx));
                cx.notify();
            }));
        slot.child(button)
    }

    /// Щелчок по заголовку раскрывает узкую полосу, второй — складывает.
    fn unfold(&mut self, key: &str, cx: &mut Context<Self>) {
        if !self.unfolded.remove(key) {
            self.unfolded.insert(key.to_owned());
        }
        cx.notify();
    }
}
