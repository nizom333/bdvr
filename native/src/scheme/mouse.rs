//! Мышь на «Схеме»: тащить, крутить, выбирать и говорить подсказке, что под указателем.
use gpui::{Context, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PinchEvent, ScrollEvent, point, px};

use super::place::{Key, Look, Point};
use super::{DRAG, Grip, Scheme, local};

impl Scheme {
    /// Что под точкой окна: подпись кубика стоит за него самого.
    fn under(&self, at: Point) -> (Option<String>, Option<Key>) {
        let area = self.at.get();
        let inside = (at.0 - f32::from(area.origin.x), at.1 - f32::from(area.origin.y));
        let (cube, floor) = self.stage.find(self.size(), inside);
        let painted = self.painted.borrow();
        let label = painted.labels.iter().rev().find(|(id, rect)| id != "box" && rect.holds(at));
        (label.map(|l| l.0.clone()).or(cube), floor)
    }

    pub(super) fn press(&mut self, event: &MouseDownEvent, slide: bool, cx: &mut Context<Self>) {
        let from = (event.position.x.into(), event.position.y.into());
        if event.click_count == 2 && self.under(from).0.is_none() {
            self.stage.goal = Look::default();
            self.opened = None;
        }
        self.grip = Some(Grip { slide: slide || self.space, from, last: from, moved: false });
        cx.notify();
    }

    /// Указатель над всем окном: начатое перетаскивание не теряется за краем схемы.
    /// `over` — указатель над самой схемой, а не над кнопкой поверх неё.
    pub(super) fn travel(&mut self, event: &MouseMoveEvent, over: bool, cx: &mut Context<Self>) {
        let at: Point = (event.position.x.into(), event.position.y.into());
        if event.pressed_button.is_none() {
            self.grip = None;
        }
        let area = self.at.get();
        let was = (self.stage.pointer, self.stage.hover.clone(), self.stage.floor);
        self.stage.pointer = over.then(|| local(event.position, area));
        if let Some(grip) = &mut self.grip {
            let by = (at.0 - grip.last.0, at.1 - grip.last.1);
            grip.moved |= (at.0 - grip.from.0).hypot(at.1 - grip.from.1) > DRAG;
            grip.last = at;
            if grip.moved {
                self.stage.goal = if grip.slide {
                    self.stage.goal.moved(by)
                } else {
                    self.stage.goal.turned(by.0 * 0.16, -by.1 * 0.13)
                };
            }
        } else {
            (self.stage.hover, self.stage.floor) = if over { self.under(at) } else { (None, None) };
        }
        self.tell(cx);
        // Над остальным окном указатель ходит без перерисовки.
        if self.grip.is_some() || was != (self.stage.pointer, self.stage.hover.clone(), self.stage.floor) {
            cx.notify();
        }
    }

    /// Отдаёт общей подсказке то, что под указателем.
    fn tell(&mut self, cx: &mut Context<Self>) {
        let area = self.at.get();
        let dragging = self.grip.as_ref().is_some_and(|g| g.moved);
        let said = self.stage.said(self.size(), &self.notes, self.opened).filter(|_| !dragging);
        let said = said.map(|(key, p, lines)| {
            (format!("scheme:{key}"), point(area.origin.x + px(p.0), area.origin.y + px(p.1)), lines)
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
        if grip.moved || grip.slide {
            return;
        }
        match self.under((event.position.x.into(), event.position.y.into())) {
            (Some(id), _) => self.shared.state.update(cx, |state, cx| {
                state.pick(id);
                cx.notify();
            }),
            (None, floor) => {
                self.opened = floor;
                self.tell(cx);
            }
        }
    }

    pub(super) fn wheel(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let by = event.delta.pixel_delta(px(20.));
        let (x, y) = (f32::from(by.x), f32::from(by.y));
        self.stage.goal = if event.modifiers.platform || event.modifiers.control {
            self.stage.goal.zoomed((y / 220.).exp(), local(event.position, self.at.get()))
        } else {
            self.stage.goal.moved((x, y))
        };
        cx.notify();
    }

    pub(super) fn pinch(&mut self, event: &PinchEvent, cx: &mut Context<Self>) {
        self.stage.goal = self.stage.goal.zoomed(1. + event.delta, local(event.position, self.at.get()));
        cx.notify();
    }
}
