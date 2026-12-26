//! Перенос карточки: мышью по доскам, клавишами и из меню. Что колонка принимает, решается здесь.
use bdvr::list::Mark;
use bdvr::view::{Row, View};
use bdvr_desk::act::Act;
use gpui::{Context, MouseDownEvent, MouseMoveEvent};

use super::board::{Column, queued};
use super::{By, Picked, Tasks, words};
use crate::kanban::order;
use crate::parts::drag::Drag;

impl Tasks {
    pub(super) fn press(&mut self, column: &str, slot: &str, id: &str, event: &MouseDownEvent) {
        self.dragged = false;
        if let Some(drag) = Drag::press(&self.memory, slot, event) {
            self.drag = Some(drag);
            self.carried = (column.to_owned(), id.to_owned());
        }
    }

    pub(super) fn pointer(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if Drag::follow(&mut self.drag, event) {
            self.trouble = None;
            cx.notify();
        }
    }

    /// Колонка под указателем.
    pub(super) fn under<'a, 'b>(&self, columns: &'a [Column<'b>]) -> Option<&'a Column<'b>> {
        let x = self.drag.as_ref().filter(|d| d.moving)?.at.x;
        let edges = self.edges.borrow();
        let (key, _) = edges.iter().find(|(_, area)| x >= area.left() && x <= area.right())?;
        columns.iter().find(|c| &c.key == key)
    }

    /// Примет ли колонка `to` карточку `row` из колонки `from`.
    pub(super) fn accepts(&self, view: &View, row: &Row, from: &str, to: &Column) -> bool {
        match self.by {
            By::State if to.key == "later" => from != "later" && row.defer,
            By::State => to.key == "ready" && from == "ready" && queued(view, &row.id).is_some(),
            By::Group => {
                let joins = to.key.starts_with("of:") && !row.groups.contains(&to.name);
                joins && row.mark != Mark::Done
            }
            By::Epic => false,
        }
    }

    pub(super) fn release(&mut self, cx: &mut Context<Self>) {
        if self.drag.as_ref().is_none_or(|d| !d.moving) {
            self.drag = None;
            return;
        }
        self.dragged = true;
        let dropped = self.shared.state.read(cx).view().cloned();
        let (from, id) = self.carried.clone();
        let target = dropped.as_ref().and_then(|view| {
            let columns = self.board_columns(view, cx);
            let to = self.under(&columns)?;
            let at = self.drag.as_ref()?.at.y;
            let memory = self.memory.borrow();
            let above = |r: &&&Row| r.id != id && memory.get(&to.slot(&r.id)).is_some_and(|s| s.home.center().y < at);
            Some((to.key.clone(), to.name.clone(), to.rows.iter().filter(above).count()))
        });
        let drag = self.drag.take();
        // Не принятая доедет обратно с того места, где отпустили.
        if let Some(drag) = drag
            && let Some(seen) = self.memory.borrow_mut().get_mut(&drag.id)
        {
            seen.forget();
        }
        if let (Some(view), Some((to, name, at))) = (dropped, target) {
            self.put(&view, &id, &from, &to, name, at, cx);
        }
        cx.notify();
    }

    #[allow(clippy::too_many_arguments)]
    fn put(&mut self, view: &View, id: &str, from: &str, to: &str, name: String, at: usize, cx: &mut Context<Self>) {
        let columns = self.board_columns(view, cx);
        let Some(column) = columns.iter().find(|c| c.key == to) else { return };
        let Some(row) = columns.iter().flat_map(|c| &c.rows).find(|r| r.id == id) else { return };
        if !self.accepts(view, row, from, column) {
            if from != to {
                self.trouble = Some(words::refuses(self.by, to).to_owned());
            } else if to == "ready" {
                self.trouble = Some(words::UNQUEUED.to_owned());
            }
            return;
        }
        match (self.by, to) {
            (By::State, "ready") => self.place(id, at, cx),
            (By::State, _) => self.tell(Act::Defer { issues: vec![id.to_owned()] }, cx),
            _ => self.tell(Act::Group { issues: vec![id.to_owned()], name }, cx),
        }
    }

    /// Ждущие «Можно начать», что ведёт очередь, сверху вниз.
    pub(super) fn led<'a>(&self, view: &'a View, cx: &gpui::App) -> Vec<&'a Row> {
        let columns = self.board_columns(view, cx);
        let ready = columns.into_iter().filter(|c| c.key == "ready").flat_map(|c| c.rows);
        ready.filter_map(|r| queued(view, &r.id)).collect()
    }

    /// Ждущую `id` — на место `to` среди ведомых очередью.
    fn place(&mut self, id: &str, to: usize, cx: &mut Context<Self>) {
        // Под поиском видны не все: порядок среди найденного очередь понял бы не так.
        if !self.find.read(cx).text().trim().is_empty() {
            self.trouble = Some(words::SEARCHED.to_owned());
            return cx.notify();
        }
        let Some(view) = self.shared.state.read(cx).view() else { return };
        let led = self.led(view, cx);
        let moved = if to >= led.len() && led.iter().any(|r| r.id == id) {
            self.trouble = Some(words::UNQUEUED.to_owned());
            None
        } else {
            order::moved(&led, id, to)
        };
        match moved {
            None => {}
            Some(Err(o)) => self.trouble = Some(crate::kanban::words::outrun(&o.task, &o.blocker)),
            Some(Ok(ids)) => {
                self.trouble = None;
                self.shared.state.update(cx, |state, cx| state.reorder(ids, cx));
            }
        }
        cx.notify();
    }

    /// Выше или ниже на одну: `⌥↑`, `⌥↓` и меню.
    pub(super) fn step(&mut self, id: &str, by: isize, cx: &mut Context<Self>) {
        let Some(view) = self.shared.state.read(cx).view() else { return };
        let led = self.led(view, cx);
        let Some(to) = led.iter().position(|r| r.id == id).and_then(|at| at.checked_add_signed(by)) else { return };
        if self.by == By::State && to < led.len() {
            self.place(id, to, cx);
        }
    }

    /// Поручение о перенесённой: отказ виден над досками.
    pub(super) fn tell(&mut self, act: Act, cx: &mut Context<Self>) {
        let (this, asked) = (cx.entity(), self.project.clone());
        let went = self.shared.state.update(cx, |state, cx| {
            state.perform(act, cx, move |_, refusal, cx| {
                this.update(cx, |this, cx| {
                    if this.project == asked {
                        this.trouble = refusal;
                        cx.notify();
                    }
                });
            })
        });
        if went {
            self.trouble = None;
        }
    }

    /// Группы проекта по именам — для меню.
    pub(super) fn groups(&self, cx: &gpui::App) -> Vec<String> {
        let Some(view) = self.shared.state.read(cx).view() else { return Vec::new() };
        let mut names: Vec<String> =
            view.sections.iter().flat_map(|s| &s.rows).flat_map(|r| r.groups.clone()).collect();
        names.sort();
        names.dedup();
        names
    }

    /// Пункт меню «В группу …»: как перетащить в её колонку.
    pub(super) fn join(&mut self, id: &str, name: String, cx: &mut Context<Self>) {
        self.picked = Picked::only(id);
        self.tell(Act::Group { issues: vec![id.to_owned()], name }, cx);
    }
}

impl Tasks {
    /// Почему не вышло перенести — для тестов.
    pub fn refused(&self) -> Option<&str> {
        self.trouble.as_deref()
    }
}
