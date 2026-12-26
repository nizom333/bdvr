//! Экраны кроме очереди: у каждого своя папка и свой `Entity`.
use gpui::prelude::*;
use gpui::{AnyView, Context, Entity};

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
    /// «Задачи» — для тестов: что выбрано и что показано.
    pub fn tasks(&self) -> &Entity<Tasks> {
        &self.rooms.tasks
    }
}
