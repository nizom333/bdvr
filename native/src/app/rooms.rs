//! Экраны кроме очереди: у каждого своя папка и свой `Entity`.
use gpui::prelude::*;
use gpui::{AnyView, Context, Entity};

use super::Root;
use crate::create::{Create, Open};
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
}

impl Rooms {
    pub(super) fn new(shared: &Shared, cx: &mut Context<Root>) -> Self {
        let create = cx.new(|cx| Create::new(shared.clone(), cx));
        cx.subscribe(&create, |root: &mut Root, _, Open(id): &Open, cx| root.open_task(id, cx)).detach();
        Self {
            tasks: cx.new(|cx| Tasks::new(shared.clone(), cx)),
            create,
            start: cx.new(|cx| Start::new(shared.clone(), cx)),
            session: cx.new(|_| Session),
        }
    }

    /// Ширина середины окна.
    pub(super) fn fit(&self, room: f32, cx: &mut Context<Root>) {
        self.start.update(cx, |start, _| start.fit(room));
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
    /// «Открыть её»: задача очереди — в очереди, остальные — в «Задачах».
    fn open_task(&mut self, id: &str, cx: &mut Context<Self>) {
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
}
