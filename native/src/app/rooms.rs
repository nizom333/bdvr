//! Экраны кроме очереди: у каждого своя папка и свой `Entity`.
use gpui::prelude::*;
use gpui::{AnyView, Context, Entity, Keystroke, Window};

use super::Root;
use crate::create::Create;
use crate::parts::Shared;
use crate::session::Session;
use crate::start::Start;
use crate::state::Room;
use crate::tasks::Tasks;

pub(super) struct Rooms {
    pub(super) tasks: Entity<Tasks>,
    create: Entity<Create>,
    start: Entity<Start>,
    session: Entity<Session>,
}

impl Rooms {
    pub(super) fn new(shared: &Shared, cx: &mut Context<Root>) -> Self {
        Self {
            tasks: cx.new(|cx| Tasks::new(shared.clone(), cx)),
            create: cx.new(|_| Create),
            start: cx.new(|cx| Start::new(shared.clone(), cx)),
            session: cx.new(|cx| Session::new(shared.clone(), cx)),
        }
    }

    /// Ширина середины окна.
    pub(super) fn fit(&self, room: f32, cx: &mut Context<Root>) {
        self.session.update(cx, |session, _| session.fit(room));
        self.start.update(cx, |start, _| start.fit(room));
    }

    pub(super) fn session(&self) -> &Entity<Session> {
        &self.session
    }

    pub(super) fn start(&self) -> &Entity<Start> {
        &self.start
    }

    /// `None` — это очередь: её середину выбирает кадр по виду.
    pub(super) fn of(&self, room: Room) -> Option<AnyView> {
        match room {
            Room::Queue => None,
            Room::Tasks => Some(self.tasks.clone().into()),
            Room::Create => Some(self.create.clone().into()),
            Room::Start => Some(self.start.clone().into()),
            Room::Session => Some(self.session.clone().into()),
        }
    }
}

impl super::Root {
    /// «Задачи» — для тестов: что выбрано и что показано.
    pub fn tasks(&self) -> &Entity<Tasks> {
        &self.rooms.tasks
    }

    /// «Сессия» — для тестов и снимков.
    pub fn session(&self) -> &Entity<Session> {
        self.rooms.session()
    }

    /// Клавиши терминала: ⌘T открывает и закрывает, ⌘⇧Enter и `Esc` — весь экран и обратно. `true` — взята.
    pub(super) fn session_key(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let state = self.shared.state.read(cx);
        let here = state.room() == Room::Session;
        let task = state.card().filter(|c| c.session.is_some() && state.picked() == Some(c.id.as_str()));
        let id = task.map(|c| c.id.clone());
        let command = key.modifiers.secondary(cx);
        let full = self.rooms.session.read(cx).full();
        // `Esc` из терминала сюда доходит только во весь экран: рядом со списком он прерывает агента.
        let close = here && !command && key.key == "escape" && !full && self.focus.is_focused(window);
        let widen = here && ((command && key.modifiers.shift && key.key == "enter") || (full && key.key == "escape"));
        if widen {
            self.rooms.session.update(cx, |session, cx| session.toggle_full(cx));
            return true;
        }
        let toggle = command && !key.modifiers.shift && key.key == "t";
        if !close && !(toggle && (here || id.is_some())) {
            return false;
        }
        self.shared.state.update(cx, |state, cx| {
            match id.filter(|_| !here) {
                Some(id) => state.open_session(id),
                None => state.go_to(Room::Queue),
            }
            cx.notify();
        });
        // Терминала на экране больше нет: клавиши — снова окну.
        if here {
            window.focus(&self.focus, cx);
        }
        true
    }
}
