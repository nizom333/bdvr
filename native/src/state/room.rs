//! Какой экран открыт посередине окна. Отдельно от вида очереди: тот помнится и между запусками.
use gpui::Context;

use super::{State, first, there};
use crate::parts::own;
use crate::popped::Kind;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Room {
    /// Очередь в выбранном виде.
    #[default]
    Queue,
    Tasks,
    Create,
    /// «Уборка»: мусор, спорное и плохие места.
    /// «Итоги».
    Digest,
    Clean,
    /// «Автоматика»: когда звать и что решать самой.
    Auto,
    Start,
    Session,
}

impl Room {
    /// Что уже нарисовано: остальных нет ни в панели, ни в меню. Новый экран добавляет себя сюда.
    pub(super) const DRAWN: &[Room] =
        &[Room::Queue, Room::Tasks, Room::Create, Room::Start, Room::Session, Room::Digest, Room::Clean, Room::Auto];
}

impl State {
    pub fn room(&self) -> Room {
        self.room
    }

    pub fn rooms(&self) -> &'static [Room] {
        self.rooms
    }

    /// Какие экраны есть в окне.
    pub fn furnish(&mut self, rooms: &'static [Room]) {
        self.rooms = rooms;
    }

    /// «Начать» без цели открывает ближайшее из «Дальше».
    pub fn go_to(&mut self, room: Room) {
        if room != Room::Queue {
            self.end_tour();
        }
        if room == Room::Start {
            if let Some(target) = self.nearest() {
                self.start_of(target);
            }
        } else if self.rooms.contains(&room) {
            self.visit(|state| state.room = room);
            self.repick();
        }
    }

    /// Терминал задачи `id`.
    pub fn open_session(&mut self, id: String) {
        self.pick(id);
        self.go_to(Room::Session);
    }

    /// «Открыть сессию»: там, где велит настройка `window.session`. Без очереди отдельного окна
    /// задачи не бывает, тогда — справа.
    pub fn show_session(&mut self, id: String, cx: &mut Context<Self>) {
        if own().apart && self.queued(&id) {
            self.popout(&id, Kind::Session, cx);
        } else {
            self.open_session(id);
        }
    }

    /// «Новая задача» из панели, ⌘N, списка или пустого окна: открыть и встать в название.
    pub fn new_task(&mut self) {
        if self.rooms.contains(&Room::Create) {
            self.composing += 1;
            self.go_to(Room::Create);
        }
    }

    /// Растёт с каждой такой просьбой.
    pub fn composing(&self) -> u32 {
        self.composing
    }

    /// Выбранного на «Начать» в идущей очереди нет: там выбирается своё.
    pub(super) fn repick(&mut self) {
        let Some(view) = self.view.as_ref().filter(|_| self.room == Room::Queue) else { return };
        if self.picked.as_ref().is_some_and(|id| !there(view, id))
            && let Some(id) = first(view)
        {
            self.look(id);
        }
    }

    /// Очереди нет или в ней пусто. Пока задачи не прочитаны, это неизвестно.
    pub fn empty(&self) -> bool {
        self.view.as_ref().is_some_and(|v| !v.reading && v.queue.is_empty() && v.land.is_none())
    }

    /// Есть ли инспектору что показать.
    pub fn inspectable(&self) -> bool {
        self.row().is_some() || self.land().is_some()
    }
}
