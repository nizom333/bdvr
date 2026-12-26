//! Смена раздела: прежний гаснет, новый поднимается на место.
use gpui::{App, Window};

use crate::parts::motion::{E, SECTION, SECTION_OUT, Tween};

/// С какой глубины поднимается новый раздел.
const RISE: f32 = 22.;

pub(super) struct Turn {
    /// Что на экране: пока прежний гаснет, это ещё он.
    shown: usize,
    out: Tween,
    rise: Tween,
}

/// Как нарисовать содержимое в этом кадре.
pub(super) struct Shown {
    pub at: usize,
    pub opacity: f32,
    pub drop: f32,
}

impl Turn {
    pub fn new(at: usize) -> Self {
        Self { shown: at, out: Tween::new(1., SECTION_OUT, E), rise: Tween::new(1., SECTION, E) }
    }

    pub fn frame(&mut self, at: usize, still: bool, window: &mut Window, cx: &App) -> Shown {
        if still && self.shown != at {
            *self = Self::new(at);
        }
        if self.shown != at {
            let now = cx.background_executor().now();
            self.out.aim(0., now, false);
            let left = self.out.frame(window, cx);
            if left > 0. {
                return Shown { at: self.shown, opacity: left, drop: 0. };
            }
            *self = Self::new(at);
            self.rise = Tween::new(0., SECTION, E);
            self.rise.aim(1., now, false);
        }
        let up = self.rise.frame(window, cx);
        Shown { at, opacity: up, drop: (1. - up) * RISE }
    }
}
