//! Где человек уже был: назад и вперёд по экранам, видам и выбранным задачам.
use super::{Pane, Room, State, there};

/// Дальше этого назад не помнится, как в старом окне.
const KEPT: usize = 100;

#[derive(Clone, PartialEq, Default)]
struct Spot {
    room: Room,
    pane: Pane,
    picked: Option<String>,
}

#[derive(Default)]
pub(super) struct History {
    back: Vec<Spot>,
    forward: Vec<Spot>,
}

impl State {
    fn spot(&self) -> Spot {
        Spot { room: self.room, pane: self.pane(), picked: self.picked.clone() }
    }

    /// Переход по воле человека: `change` меняет место, прежнее остаётся позади.
    pub(super) fn visit(&mut self, change: impl FnOnce(&mut Self)) {
        let was = self.spot();
        change(self);
        // Первый выбор задачи — не переход, а переход между экранами — он и без задачи.
        if (was.picked.is_none() && was.room == self.room) || was == self.spot() {
            return;
        }
        self.history.back.push(was);
        self.history.forward.clear();
        if self.history.back.len() > KEPT {
            self.history.back.remove(0);
        }
    }

    pub fn can_back(&self) -> bool {
        self.history.back.iter().any(|s| self.alive(s))
    }

    pub fn can_forward(&self) -> bool {
        self.history.forward.iter().any(|s| self.alive(s))
    }

    pub fn back(&mut self) {
        let here = self.spot();
        if let Some(spot) = self.take(true) {
            self.history.forward.push(here);
            self.go(spot);
        }
    }

    pub fn forward(&mut self) {
        let here = self.spot();
        if let Some(spot) = self.take(false) {
            self.history.back.push(here);
            self.go(spot);
        }
    }

    /// Задача ушла из очереди или эпик влит — возвращаться некуда.
    fn alive(&self, spot: &Spot) -> bool {
        // Другой экран задачу очереди не показывает: он жив и без неё.
        spot.room != Room::Queue || spot.picked.as_ref().is_none_or(|id| self.holds(id))
    }

    fn holds(&self, id: &str) -> bool {
        self.view.as_ref().is_some_and(|v| there(v, id))
    }

    fn take(&mut self, back: bool) -> Option<Spot> {
        loop {
            let trail = if back { &mut self.history.back } else { &mut self.history.forward };
            let spot = trail.pop()?;
            if self.alive(&spot) {
                return Some(spot);
            }
        }
    }

    fn go(&mut self, spot: Spot) {
        (self.room, self.pane) = (spot.room, spot.pane);
        if let Some(id) = spot.picked.filter(|id| self.holds(id)) {
            self.look(id);
        }
    }

    pub fn show_inspector(&mut self) {
        if self.tight {
            self.over = true;
        } else {
            self.inspector_hidden = false;
        }
    }

    /// Поиск живёт в «Списке»: со «Схемы» и «Канбана» открывается он.
    pub fn find(&mut self) {
        // В пустой очереди искать нечего: поле открылось бы потом само.
        if self.panes.contains(&Pane::List) && !self.empty() {
            self.open(Pane::List);
            self.finding += 1;
        }
    }

    pub fn finding(&self) -> u32 {
        self.finding
    }
}
