//! Экраны кроме очереди: у каждого своя папка и свой `Entity`.
use gpui::prelude::*;
use gpui::{AnyView, Context, Entity, Keystroke, Window};

use super::Root;
use crate::auto::Auto;
use crate::clean::Clean;
use crate::create::{Create, Open};
use crate::digest::{Opened, Summary};
use crate::parts::Shared;
use crate::session::Session;
use crate::start::Start;
use crate::state::Room;
use crate::tasks::Tasks;

pub(super) struct Rooms {
    pub(super) tasks: Entity<Tasks>,
    pub(super) create: Entity<Create>,
    start: Entity<Start>,
    session: Entity<Session>,
    digest: Entity<Summary>,
    clean: Entity<Clean>,
    auto: Entity<Auto>,
}

impl Rooms {
    pub(super) fn new(shared: &Shared, cx: &mut Context<Root>) -> Self {
        let create = cx.new(|cx| Create::new(shared.clone(), cx));
        cx.subscribe(&create, |root: &mut Root, _, Open(id): &Open, cx| root.open_task(id, cx)).detach();
        let digest = cx.new(|cx| Summary::new(shared.clone(), cx));
        cx.subscribe(&digest, |root: &mut Root, _, Opened(id): &Opened, cx| root.open_task(id, cx)).detach();
        Self {
            digest,
            tasks: cx.new(|cx| Tasks::new(shared.clone(), cx)),
            create,
            start: cx.new(|cx| Start::new(shared.clone(), cx)),
            session: cx.new(|cx| Session::new(shared.clone(), cx)),
            clean: cx.new(|cx| Clean::new(shared.clone(), cx)),
            auto: cx.new(|cx| Auto::new(shared.clone(), cx)),
        }
    }

    /// Ширина середины окна.
    pub(super) fn fit(&self, room: f32, cx: &mut Context<Root>) {
        self.session.update(cx, |session, _| session.fit(room));
        self.start.update(cx, |start, _| start.fit(room));
        self.clean.update(cx, |clean, _| clean.fit(room));
        self.digest.update(cx, |digest, _| digest.fit(room));
        self.auto.update(cx, |auto, _| auto.fit(room));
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
            Room::Digest => Some(self.digest.clone().into()),
            Room::Clean => Some(self.clean.clone().into()),
            Room::Auto => Some(self.auto.clone().into()),
        }
    }
}

impl super::Root {
    /// «Открыть её»: задача очереди — в очереди, остальные — в «Задачах».
    pub(crate) fn open_task(&mut self, id: &str, cx: &mut Context<Self>) {
        let id = id.to_owned();
        let queued = self.shared.state.read(cx).view().is_some_and(|v| v.queue.iter().any(|r| r.id == id));
        self.shared.state.update(cx, |state, cx| {
            state.go_to(if queued { Room::Queue } else { Room::Tasks });
            if queued {
                state.pick(id.clone());
            }
            cx.notify();
        });
        if !queued {
            self.rooms.tasks.update(cx, |tasks, cx| tasks.choose(&[id], cx));
        }
    }

    /// «Новая задача» — для тестов: что в черновике.
    pub fn create(&self) -> &Entity<Create> {
        &self.rooms.create
    }

    /// «Задачи» — для тестов: что выбрано и что показано.
    pub fn tasks(&self) -> &Entity<Tasks> {
        &self.rooms.tasks
    }

    /// «Сессия» — для тестов и снимков.
    pub fn session(&self) -> &Entity<Session> {
        self.rooms.session()
    }

    /// `Esc` у терминала: с весь экран — обратно к списку, рядом со списком — к очереди. `true` — взята.
    pub(super) fn session_key(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let here = self.shared.state.read(cx).room() == Room::Session;
        if !here || key.key != "escape" || key.modifiers.secondary(cx) {
            return false;
        }
        if self.rooms.session.read(cx).full() {
            self.widen_session(window, cx);
            return true;
        }
        // Из терминала сюда доходит только во весь экран: рядом со списком он прерывает агента.
        let ours = self.focus.is_focused(window);
        if ours {
            self.toggle_session(window, cx);
        }
        ours
    }
}
