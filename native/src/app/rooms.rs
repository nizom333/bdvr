//! Экраны кроме очереди: у каждого своя папка и свой `Entity`.
use gpui::prelude::*;
use gpui::{AnyView, Context, Entity};

use super::Root;
use crate::create::Create;
use crate::session::Session;
use crate::start::Start;
use crate::state::Room;
use crate::tasks::Tasks;

pub(super) struct Rooms {
    tasks: Entity<Tasks>,
    create: Entity<Create>,
    start: Entity<Start>,
    session: Entity<Session>,
}

impl Rooms {
    pub(super) fn new(cx: &mut Context<Root>) -> Self {
        Self {
            tasks: cx.new(|_| Tasks),
            create: cx.new(|_| Create),
            start: cx.new(|_| Start),
            session: cx.new(|_| Session),
        }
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
