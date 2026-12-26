//! Колонки доски и то, что карточка умеет на своём месте: щелчок, правая кнопка, перетаскивание.
use bdvr::view::{Row, StepName, View};
use bdvr_desk::act::Act;
use gpui::prelude::*;
use gpui::{App, Context, Div, FontWeight, MouseButton, MouseDownEvent, Pixels, Point, SharedString, Window, div, px};

use super::card::Card;
use super::order::{self, COLUMNS};
use super::{GAP, Kanban, NARROWEST, words};
use crate::parts::slot::{Memory, Slot};
use crate::parts::{Icon, Item, Place, drag, icon, menu};
use crate::theme::Theme;

impl Kanban {
    pub(super) fn columns(&mut self, view: &View, c: &Theme, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let order = self.shared.state.read(cx).order().to_vec();
        let columns = order::columns(&view.queue, &order);
        let still = self.shared.motion.still(window, cx);
        let shift = self.target(&columns[0]);
        let waiting: Vec<&str> = columns[0].iter().map(|r| r.id.as_str()).collect();
        let (from, to) = shift.unwrap_or((0, 0));
        let step = shift.and_then(|_| self.memory.borrow().get(waiting[from]).map(|s| f32::from(s.home.size.height)));
        drag::spread(&self.memory, &waiting, from, to, step.map_or(0., |s| s + GAP), still, cx);
        let names = [(StepName::Code, Icon::Code), (StepName::Check, Icon::Check), (StepName::Accept, Icon::Accept)];
        let heads = std::iter::once((None, Icon::Wait)).chain(names.map(|(n, i)| (Some(n), i)));
        let mut row = div().flex().flex_1().min_h_0().gap(px(4.));
        for (column, ((step, glyph), rows)) in heads.zip(columns).enumerate() {
            let name = crate::words::step(step);
            let count = rows.len();
            let head = div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(7.))
                .h(px(34.))
                .px(px(11.))
                .child(icon(glyph, 15., c.ink))
                .child(div().flex_1().font_weight(FontWeight::SEMIBOLD).child(name))
                .when(count > 0, |h| {
                    h.child(div().font_weight(FontWeight::MEDIUM).text_color(c.dim).child(count.to_string()))
                });
            let mut list = div().flex().flex_col().gap(px(GAP)).px(px(5.)).pt(px(4.)).pb(px(8.));
            if rows.is_empty() {
                list = list.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .h(px(54.))
                        .mx(px(3.))
                        .border_t_1()
                        .border_b_1()
                        .border_dashed()
                        .border_color(c.faint.opacity(0.5))
                        .text_size(px(12.))
                        .text_color(c.dim)
                        .child(words::NOTHING),
                );
            }
            for (index, task) in rows.into_iter().enumerate() {
                list = list.child(self.card(view, task, (column, index), c, still, cx));
            }
            if column == 0 {
                list = list.child(self.new_task(c, window, cx));
            }
            let (left, right) = (if column == 0 { 12. } else { 5. }, if column == COLUMNS - 1 { 12. } else { 5. });
            let id = SharedString::from(format!("column-{column}"));
            row = row.child(
                div()
                    .id(id.clone())
                    .aria_label(SharedString::from(format!("{name}, {count}")))
                    .flex()
                    .flex_col()
                    .flex_1()
                    .flex_basis(px(0.))
                    .min_w(px(NARROWEST))
                    .h_full()
                    .rounded_l(px(left))
                    .rounded_r(px(right))
                    .bg(c.tile)
                    .child(head)
                    .child(div().flex_1().min_h_0().child(self.columns[column].area(("kanban-list", column), c, list))),
            );
        }
        row
    }

    /// Одна карточка на своём месте в колонке.
    #[allow(clippy::too_many_arguments)]
    fn card(
        &mut self,
        view: &View,
        row: &Row,
        key: (usize, usize),
        c: &Theme,
        still: bool,
        cx: &mut Context<Self>,
    ) -> Slot {
        let state = self.shared.state.clone();
        let picked = self.shared.state.read(cx).picked() == Some(&row.id);
        let held = self.drag.as_ref().filter(|d| d.moving && d.id == row.id).map(|d| (None, d.at.y - d.grab.y));
        let now = self.shared.state.read(cx).now();
        let copy = move |session: String, cx: &mut App| {
            state.update(cx, |state, cx| state.copy_session(session, cx));
        };
        let card = Card { view, row, now, picked, held: held.is_some() }.render(&self.shared, c, copy);
        let (click, down, right) = (row.id.clone(), row.id.clone(), row.id.clone());
        let movable = key.0 == 0 && order::movable(row);
        let card = card
            .on_click(cx.listener(move |board, e, _, cx| {
                if !std::mem::take(&mut board.dragged) {
                    board.pick(&click, cx);
                    board.shared.state.update(cx, |state, cx| state.clicked(&click, e, cx));
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |board, e: &MouseDownEvent, window, cx| {
                    // Иначе окно следом заберёт фокус у меню, и клавиши в нём не пойдут.
                    cx.stop_propagation();
                    board.open_menu(&right, e.position, window, cx);
                }),
            )
            .when(movable, |d| {
                let press = cx.listener(move |board, e: &MouseDownEvent, _, _| board.press(&down, e));
                d.cursor_grab().on_mouse_down(MouseButton::Left, press)
            });
        let alpha = self.shared.flow.alpha(&row.id, cx.background_executor().now());
        let card = card.when(alpha < 1., |d| d.opacity(alpha));
        let (id, memory, flow) = (row.id.clone(), Memory::clone(&self.memory), self.shared.flow.clone());
        Slot { id, key, held, still, memory, flow, child: Some(card.into_any_element()) }
    }

    fn open_menu(&mut self, id: &str, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.drag = None;
        self.pick(id, cx);
        let Some(view) = self.shared.state.read(cx).view() else { return };
        let Some(row) = view.queue.iter().find(|r| r.id == id) else { return };
        let (issue, session, retry, defer) = (row.id.clone(), row.session.clone(), row.retry, row.defer);
        let items = vec![
            Item::new(words::COPY).icon(Icon::Copy).disabled(session.is_none()),
            Item::new(words::RETRY).icon(Icon::Back).disabled(retry.is_none()).line(),
            Item::new(words::DEFER).icon(Icon::Later).disabled(!defer),
            Item::new(crate::words::POPOUT).icon(Icon::Win).line(),
        ];
        let state = self.shared.state.clone();
        let pick = move |index: usize, _: &mut Window, cx: &mut App| {
            state.update(cx, |state, cx| match (index, &session, retry) {
                (0, Some(session), _) => state.copy_session(session.clone(), cx),
                (1, _, Some(since)) => state.ask(Act::Retry { issue: issue.clone(), since }, cx),
                (2, _, _) => state.ask(Act::Defer { issues: vec![issue.clone()] }, cx),
                (3, ..) => state.popout(&issue, crate::popped::Kind::Task, cx),
                _ => {}
            });
        };
        menu(&self.shared, Place::At(at), items, pick, window, cx);
    }
}
