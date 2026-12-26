//! Где человек уже был: назад и вперёд по видам и выбранным задачам.
use super::{Pane, State};

/// Дальше этого назад не помнится, как в старом окне.
const KEPT: usize = 100;

#[derive(Clone, PartialEq, Default)]
struct Spot {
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
        Spot { pane: self.pane(), picked: self.picked.clone() }
    }

    /// Переход по воле человека: `change` меняет место, прежнее остаётся позади.
    pub(super) fn visit(&mut self, change: impl FnOnce(&mut Self)) {
        let was = self.spot();
        change(self);
        if was.picked.is_none() || was == self.spot() {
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

    /// Задача ушла из очереди — возвращаться к ней некуда.
    fn alive(&self, spot: &Spot) -> bool {
        let queue = self.view.as_ref().map(|v| &v.queue);
        spot.picked.as_ref().is_none_or(|id| queue.is_some_and(|q| q.iter().any(|r| r.id == *id)))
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
        self.pane = spot.pane;
        if let Some(id) = spot.picked {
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
        if self.panes.contains(&Pane::List) {
            self.open(Pane::List);
            self.finding += 1;
        }
    }

    pub fn finding(&self) -> u32 {
        self.finding
    }
}
