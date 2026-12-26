//! Какой экран открыт посередине окна. Отдельно от вида очереди: тот помнится и между запусками.
use super::State;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Room {
    /// Очередь в выбранном виде.
    #[default]
    Queue,
    Tasks,
    Create,
    Start,
    Session,
}

impl Room {
    /// Что уже нарисовано: остальных нет ни в панели, ни в меню. Новый экран добавляет себя сюда.
    pub(super) const DRAWN: &[Room] = &[Room::Queue, Room::Tasks];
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

    pub fn go_to(&mut self, room: Room) {
        if self.rooms.contains(&room) {
            self.visit(|state| state.room = room);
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
