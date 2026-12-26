//! Мышь и тачпад над шкалой.
use gpui::{Context, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PinchEvent, ScrollEvent, point, px};

use super::line::{NAMES, SNAP};
use super::{Drag, Grip, Timeline};
use crate::scheme::{DRAG, Point, local};

impl Timeline {
    pub(super) fn press(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        let at = local(event.position, self.at.get());
        // Выше — строка заголовка, там только кнопки.
        if at.1 < -self.head().2 {
            return;
        }
        let width = self.width();
        let mark = self.line.x(self.moments(cx).1 as f64, width);
        // Черту берут за неё саму или за подпись над ней; у правого края подпись левее черты.
        let chip = if (mark - NAMES) / (width - NAMES) > 0.8 { -60.0..=SNAP } else { -SNAP..=60. };
        let near = if at.1 < 0. { chip } else { -SNAP..=SNAP };
        let drag = if near.contains(&(at.0 - mark)) && at.0 >= NAMES { Drag::Time } else { Drag::Pan };
        if drag == Drag::Time {
            self.playing = None;
        }
        let from = (event.position.x.into(), event.position.y.into());
        self.grip = Some(Grip { drag, from, last: from, moved: false, twice: event.click_count == 2 });
        cx.notify();
    }

    /// Указатель над всем окном: начатое перетаскивание не теряется за краем шкалы.
    pub(super) fn travel(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let at: Point = (event.position.x.into(), event.position.y.into());
        if event.pressed_button.is_none() {
            self.grip = None;
        }
        let was = self.line.pointer;
        self.line.pointer = self.holds(event.position).then(|| local(event.position, self.at.get()));
        let width = self.width();
        let mut scrub = None;
        if let Some(grip) = &mut self.grip {
            grip.moved |= (at.0 - grip.from.0).hypot(at.1 - grip.from.1) > DRAG;
            if grip.moved {
                match grip.drag {
                    Drag::Pan => self.line.slide(at.0 - grip.last.0, width),
                    Drag::Time => scrub = Some(local(event.position, self.at.get()).0.clamp(NAMES, width)),
                }
            }
            grip.last = at;
        }
        if let Some(x) = scrub {
            let (now, _) = self.moments(cx);
            let back = (x - self.line.x(now as f64, width)).abs() <= SNAP;
            let to = (!back).then(|| self.line.time(x, width) as i64);
            self.see(to, cx);
        }
        self.tell(cx);
        // Над остальным окном указатель ходит без перерисовки.
        if self.grip.is_some() || was != self.line.pointer {
            cx.notify();
        }
    }

    /// Отдаёт общей подсказке то, что под указателем.
    fn tell(&mut self, cx: &mut Context<Self>) {
        let area = self.at.get();
        let dragging = self.grip.as_ref().is_some_and(|g| g.moved);
        let seen = self.moments(cx).1;
        let said = self.line.pointer.filter(|_| !dragging).and_then(|p| {
            let (key, lines) = self.line.said(self.width(), p, seen)?;
            Some((format!("line:{key}"), point(area.origin.x + px(p.0), area.origin.y), lines))
        });
        let was = self.said.take();
        self.said = said.as_ref().map(|s| s.0.clone());
        self.shared.tip.update(cx, |tip, cx| {
            if dragging {
                return tip.dismiss(cx);
            }
            if let Some((key, at, lines)) = said {
                tip.over(key, at, lines, cx);
            }
            if let Some(was) = was.filter(|w| Some(w) != self.said.as_ref()) {
                tip.leave(&was, cx);
            }
        });
    }

    pub(super) fn release(&mut self, event: &MouseUpEvent, cx: &mut Context<Self>) {
        let Some(grip) = self.grip.take() else { return };
        cx.notify();
        if grip.moved || grip.drag == Drag::Time {
            return;
        }
        let at = local(event.position, self.at.get());
        let Some(id) = self.line.find(self.width(), at).and_then(|(_, b)| b.task.clone()) else {
            if grip.twice {
                self.line.reset();
            }
            return;
        };
        if grip.twice {
            self.line.frame_task(&id);
        }
        self.shared.state.update(cx, |state, cx| {
            state.pick(id);
            cx.notify();
        });
    }

    pub(super) fn wheel(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let by = event.delta.pixel_delta(px(20.));
        let (x, y) = (f32::from(by.x), f32::from(by.y));
        let area = self.at.get();
        if event.modifiers.platform || event.modifiers.control {
            self.line.zoom((y / 160.).exp(), local(event.position, area).0, self.width());
        } else {
            self.line.slide(if x.abs() > y.abs() { x } else { y }, self.width());
        }
        self.shared.tip.update(cx, |tip, cx| tip.dismiss(cx));
        cx.notify();
    }

    pub(super) fn pinch(&mut self, event: &PinchEvent, cx: &mut Context<Self>) {
        let x = local(event.position, self.at.get()).0;
        self.line.zoom(1. + event.delta, x, self.width());
        cx.notify();
    }
}
