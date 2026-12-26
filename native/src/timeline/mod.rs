//! Шкала времени внизу: тащить, крутить колесом и выбирать задачу нажатием.
mod line;
mod words;

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use gpui::prelude::*;
use gpui::{
    Bounds, Context, Keystroke, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PinchEvent, Pixels,
    ScrollEvent, Window, canvas, div, point, px,
};

use self::line::Line;
use crate::parts::{Part, Shared};
use crate::scheme::{DRAG, Point, extent, local};

struct Grip {
    from: Point,
    last: Point,
    moved: bool,
}

pub struct Timeline {
    shared: Shared,
    line: Line,
    /// Названия задач для подсказок.
    titles: HashMap<String, String>,
    shot: u64,
    grip: Option<Grip>,
    said: Option<String>,
    at: Rc<Cell<Bounds<Pixels>>>,
    last: Option<Instant>,
}

impl Timeline {
    pub fn new(shared: Shared, cx: &mut Context<Self>) -> Self {
        cx.observe(&shared.state, |this, _, cx| {
            this.read(cx);
            cx.notify();
        })
        .detach();
        Self {
            shared,
            line: Line::default(),
            titles: HashMap::new(),
            shot: 0,
            grip: None,
            said: None,
            at: Rc::default(),
            last: None,
        }
    }

    pub fn height(&self) -> f32 {
        self.line.height()
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let state = self.shared.state.read(cx);
        let Some(view) = state.view().filter(|_| state.shot() != self.shot) else { return };
        self.shot = state.shot();
        self.line.show(view, state.now());
        self.titles = view.queue.iter().map(|r| (r.id.clone(), format!("{}  {}", r.number, r.title))).collect();
    }

    fn width(&self) -> f32 {
        self.at.get().size.width.into()
    }

    fn press(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        if event.click_count == 2 {
            self.line.reset();
        }
        let from = (event.position.x.into(), event.position.y.into());
        self.grip = Some(Grip { from, last: from, moved: false });
        cx.notify();
    }

    /// Указатель над всем окном: начатое перетаскивание не теряется за краем шкалы.
    fn travel(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let at: Point = (event.position.x.into(), event.position.y.into());
        if event.pressed_button.is_none() {
            self.grip = None;
        }
        let area = self.at.get();
        let was = self.line.pointer;
        self.line.pointer = area.contains(&event.position).then(|| local(event.position, area));
        let width = self.width();
        if let Some(grip) = &mut self.grip {
            grip.moved |= (at.0 - grip.from.0).hypot(at.1 - grip.from.1) > DRAG;
            if grip.moved {
                self.line.slide(at.0 - grip.last.0, width);
            }
            grip.last = at;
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
        let said = self.line.pointer.filter(|_| !dragging).and_then(|p| {
            let (key, lines) = self.line.said(self.width(), p, &self.titles)?;
            Some((format!("line:{key}"), point(area.origin.x + px(p.0), area.origin.y + px(20.)), lines))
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

    fn release(&mut self, event: &MouseUpEvent, cx: &mut Context<Self>) {
        let Some(grip) = self.grip.take() else { return };
        cx.notify();
        if grip.moved {
            return;
        }
        let area = self.at.get();
        let hit = self.line.find(self.width(), local(event.position, area)).and_then(|b| b.task.clone());
        if let Some(id) = hit {
            self.shared.state.update(cx, |state, cx| {
                state.pick(id);
                cx.notify();
            });
        }
    }

    fn wheel(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let by = event.delta.pixel_delta(px(20.));
        let (x, y) = (f32::from(by.x), f32::from(by.y));
        let area = self.at.get();
        if event.modifiers.platform || event.modifiers.control {
            self.line.zoom((y / 160.).exp(), local(event.position, area).0, self.width());
        } else {
            self.line.slide(if x.abs() > y.abs() { x } else { y }, self.width());
        }
        cx.notify();
    }

    fn pinch(&mut self, event: &PinchEvent, cx: &mut Context<Self>) {
        let x = local(event.position, self.at.get()).0;
        self.line.zoom(1. + event.delta, x, self.width());
        cx.notify();
    }

    fn animate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let gap = self.last.map_or(0.016, |t| now.duration_since(t).as_secs_f32());
        // После покоя первый шаг обычный, а не за всё время покоя.
        let moving = self.line.step(gap.min(0.033), self.shared.motion.still(window, cx));
        self.last = moving.then_some(now);
        if moving {
            window.request_animation_frame();
        }
    }
}

impl Part for Timeline {
    fn key(&mut self, key: &Keystroke, cx: &mut Context<Self>) {
        if key.key == "0" {
            self.line.reset();
            cx.notify();
        }
    }
}

impl Render for Timeline {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.animate(window, cx);
        let c = self.shared.theme(window);
        let (at, entity) = (Rc::clone(&self.at), cx.entity());
        let drawn = canvas(
            move |area, _, _| at.set(area),
            move |area, _, window, cx| {
                let (moved, up) = (entity.clone(), entity.clone());
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    if phase.bubble() {
                        moved.update(cx, |this, cx| this.travel(e, cx));
                    }
                });
                window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                    if phase.bubble() && e.button == MouseButton::Left {
                        up.update(cx, |this, cx| this.release(e, cx));
                    }
                });
                let this = entity.read(cx);
                let line = this.line.frame();
                let state = this.shared.state.read(cx);
                let (picked, now) = (state.picked().map(str::to_owned), state.now().as_second() as f64);
                line.paint(extent(area), &c, line::Shown { picked: picked.as_deref(), now }, window, cx);
            },
        );
        div()
            .id("time")
            .size_full()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, e, _, cx| this.press(e, cx)))
            .on_scroll(cx.listener(|this, e, _, cx| this.wheel(e, cx)))
            .on_pinch(cx.listener(|this, e, _, cx| this.pinch(e, cx)))
            .child(drawn.size_full())
    }
}
