//! Переход на другой экран: новый проступает из фона, панель слева и полоса сверху стоят.
use std::time::Instant;

use gpui::prelude::*;
use gpui::{App, Div, Window, div, px};

use super::Root;
use crate::parts::motion::{E, Tween, WINDOW};
use crate::state::Room;
use crate::theme::Theme;

/// Где кончается шапка у экранов, что рисуют её сами: ниже неё всё новое.
const HEAD: f32 = 50.;

pub(super) struct Entry {
    room: Room,
    /// Сколько нового уже видно: от 0 до 1.
    seen: Tween,
}

impl Default for Entry {
    fn default() -> Self {
        Self { room: Room::Queue, seen: Tween::new(1., WINDOW, E) }
    }
}

impl Entry {
    fn covered(&self, now: Instant) -> f32 {
        1. - self.seen.value(now)
    }

    /// Начинает переход, если экран сменился, и отдаёт завесу, пока он идёт.
    pub fn cover(&mut self, room: Room, still: bool, c: &Theme, window: &mut Window, cx: &App) -> Option<Div> {
        if room != self.room {
            self.room = room;
            let now = cx.background_executor().now();
            self.seen = Tween::new(0., WINDOW, E);
            self.seen.aim(1., now, false);
            if still {
                self.seen = Tween::new(1., WINDOW, E);
            }
        }
        let covered = 1. - self.seen.frame(window, cx);
        // У очереди шапка своя и вне середины: завеса во всю середину.
        let top = if room == Room::Queue { 0. } else { HEAD };
        let veil = div().absolute().left_0().right_0().bottom_0().top(px(top)).bg(c.win).opacity(covered);
        (covered > 0.).then_some(veil)
    }
}

impl Root {
    /// Насколько новый экран ещё закрыт: 0 — переход кончен или его не было.
    pub fn covered(&self, cx: &App) -> f32 {
        self.entry.covered(cx.background_executor().now())
    }
}
