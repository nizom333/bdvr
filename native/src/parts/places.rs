//! Где что нарисовано: по этим местам водит «Где что находится».
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{Bounds, Pixels, canvas};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Spot {
    NewTask,
    Nav,
    Now,
    Next,
    Limit,
    Settings,
    Call,
    Road,
    Middle,
    Timeline,
    Inspector,
    Find,
}

type Map = HashMap<Spot, Bounds<Pixels>>;

/// Одно на окно: нынешний кадр и прошлый.
#[derive(Clone, Default)]
pub struct Places(Rc<RefCell<(Map, Map)>>);

impl Places {
    /// Начало кадра: нарисованное в прошлом становится известным, новое собирается заново.
    pub fn turn(&self) {
        let (now, last) = &mut *self.0.borrow_mut();
        *last = std::mem::take(now);
    }

    pub fn last(&self, spot: Spot) -> Option<Bounds<Pixels>> {
        self.0.borrow().1.get(&spot).copied()
    }

    /// Прошлый кадр не тот, что нынешний: нарисованное по прошлому пора перерисовать.
    pub fn moved(&self) -> bool {
        let both = self.0.borrow();
        both.0 != both.1
    }

    /// Кладётся внутрь части с `relative()` и запоминает её место; пустая по высоте местом не считается.
    pub fn mark(&self, spot: Spot) -> impl IntoElement + use<> {
        let places = self.clone();
        let seen = move |at: Bounds<Pixels>, _: &mut gpui::Window, _: &mut gpui::App| {
            if at.size.width > Pixels::ZERO && at.size.height > Pixels::ZERO {
                places.0.borrow_mut().0.insert(spot, at);
            }
        };
        canvas(seen, |_, _, _, _| {}).absolute().top_0().left_0().right_0().bottom_0()
    }
}
