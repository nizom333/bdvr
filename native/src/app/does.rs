//! Что команды делают с главным окном и что они о нём спрашивают.
use gpui::{App, Context, Keystroke, Window};

use super::Root;
use crate::state::{Room, State};
use crate::tasks::By;

impl Root {
    pub(crate) fn change(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut State)) {
        self.shared.state.update(cx, |state, cx| {
            change(state);
            cx.notify();
        });
    }

    /// Обход лежит поверх всего: клавиши без ⌘ — его.
    pub(super) fn guide_key(&mut self, key: &Keystroke, cx: &mut Context<Self>) -> bool {
        if !self.guide.read(cx).is_open() || key.modifiers.secondary(cx) {
            return false;
        }
        self.guide.update(cx, |guide, cx| guide.key(key, cx));
        cx.stop_propagation();
        true
    }

    /// Пока идёт показ, стрелки, пробел, Enter и Esc — его. `false` — клавиша не про показ.
    pub(super) fn tour_key(&mut self, key: &Keystroke, cx: &mut Context<Self>) -> bool {
        if self.shared.state.read(cx).tour().is_none() || key.modifiers.modified() {
            return false;
        }
        match &*key.key {
            "right" | "down" | "enter" => self.change(cx, |state| state.tour_move(1)),
            "left" | "up" => self.change(cx, |state| state.tour_move(-1)),
            "space" => self.change(cx, |state| state.tour_play(state.tour().is_some_and(|t| !t.play))),
            "escape" => self.change(cx, State::end_tour),
            _ => return false,
        }
        true
    }

    /// «Где что находится» водит по окну очереди.
    pub fn guide_me(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shared.popups.update(cx, |popups, cx| popups.close(window, cx));
        window.focus(&self.focus, cx);
        self.change(cx, |state| {
            state.end_tour();
            state.see(None);
            state.go_to(Room::Queue);
        });
        self.guide.update(cx, |guide, cx| guide.open(cx));
    }

    /// Где обход сейчас и по каким местам идёт.
    pub fn guided(&self, cx: &App) -> Option<(crate::parts::Spot, Vec<crate::parts::Spot>)> {
        let guide = self.guide.read(cx);
        Some((guide.at()?, guide.there()))
    }

    pub(crate) fn write(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.side.update(cx, |side, cx| side.write(cx));
    }

    pub(crate) fn write_bug(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.write(window, cx);
        self.rooms.create.update(cx, |create, cx| create.urgent(cx));
    }

    /// У «Задач» поиск свой.
    pub(crate) fn find(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.shared.state.read(cx).room() == Room::Tasks {
            self.rooms.tasks.update(cx, |tasks, cx| tasks.search(cx));
        } else {
            self.change(cx, State::find);
        }
    }

    pub(crate) fn arrange(&mut self, by: By, cx: &mut Context<Self>) {
        self.rooms.tasks.update(cx, |tasks, cx| tasks.arrange(by, cx));
    }

    pub(crate) fn toggle_side(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.side.update(cx, |side, cx| side.toggle(cx));
    }

    /// Панель слева узкая: в ней одни значки.
    pub(crate) fn compact(&self, cx: &App) -> bool {
        self.side.read(cx).compact()
    }

    pub(crate) fn toggle_inspector(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.inspector.update(cx, |inspector, cx| inspector.toggle(cx));
    }

    /// Инспектор на экране, рядом с серединой или поверх неё.
    pub(crate) fn inspected(&self) -> bool {
        self.layout.inspector > 0. || self.layout.over
    }

    /// «Взять следующей» с кнопкой — в «Задачах», где выбраны те же.
    pub(crate) fn show_first(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let state = self.shared.state.read(cx);
        let ids: Vec<String> = match state.room() {
            Room::Tasks => self.rooms.tasks.read(cx).chosen().to_vec(),
            _ => state.row().map(|r| r.id.clone()).into_iter().collect(),
        };
        self.change(cx, |state| state.go_to(Room::Tasks));
        self.rooms.tasks.update(cx, |tasks, cx| tasks.choose(&ids, cx));
    }

    /// Кнопка «Начать заново» — на карточке задачи в инспекторе.
    pub(crate) fn show_retry(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let state = self.shared.state.read(cx);
        let id = match state.room() {
            Room::Tasks => self.rooms.tasks.read(cx).chosen().first().cloned(),
            _ => state.row().map(|r| r.id.clone()),
        };
        if let Some(id) = id {
            self.open_task(&id, cx);
            self.change(cx, State::show_inspector);
        }
    }

    pub(crate) fn chained(&self, cx: &App) -> bool {
        self.shared.state.read(cx).view().is_some_and(|view| self.side.read(cx).chained(view))
    }

    pub(crate) fn toggle_chain(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let on = !self.chained(cx);
        self.side.update(cx, |side, cx| side.chain(on, cx));
    }

    pub(crate) fn readable(&self, cx: &App) -> bool {
        self.inspector.read(cx).subject(cx).is_some()
    }

    /// «Изменения» выбранного: лист растёт из середины окна.
    pub fn read(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let from = window.viewport_size();
        let from = gpui::point(from.width / 2., from.height / 2.);
        self.inspector.update(cx, |inspector, cx| inspector.open_read(None, from, window, cx));
    }

    /// Задача, чью сессию можно открыть.
    fn task_of_session(&self, cx: &App) -> Option<String> {
        let state = self.shared.state.read(cx);
        let card = state.card().filter(|c| c.session.is_some() && state.picked() == Some(c.id.as_str()));
        card.map(|c| c.id.clone())
    }

    /// Терминал открыт или его есть у кого открыть.
    pub(crate) fn sessioned(&self, cx: &App) -> bool {
        self.shared.state.read(cx).room() == Room::Session || self.task_of_session(cx).is_some()
    }

    pub(crate) fn toggle_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let here = self.shared.state.read(cx).room() == Room::Session;
        let id = self.task_of_session(cx).filter(|_| !here);
        self.shared.state.update(cx, |state, cx| {
            match id {
                Some(id) => state.show_session(id, cx),
                None => state.go_to(Room::Queue),
            }
            cx.notify();
        });
        // Терминала на экране больше нет: клавиши — снова окну.
        if here {
            window.focus(&self.focus, cx);
        }
    }

    pub(crate) fn widen_session(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.rooms.session().update(cx, |session, cx| session.toggle_full(cx));
    }
}
