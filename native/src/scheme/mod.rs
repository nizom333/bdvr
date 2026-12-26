//! «Схема»: задачи кубиками на этажах веток. Мышь, клавиши камеры и замер плавности.
mod bench;
mod camera;
mod digits;
mod mouse;
mod notes;
mod place;
mod stage;
mod words;

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use gpui::prelude::*;
use gpui::{
    Bounds, ContentMask, Context, HitboxBehavior, Keystroke, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Window, canvas, div, px,
};

pub use self::bench::Bench;
use self::notes::{Notes, notes};
use self::place::Look;
pub use self::place::{Point, Tone};
use self::stage::Stage;
use crate::parts::{Button, Icon, Part, Shared};
use crate::theme::radius;

/// Сдвиг, после которого нажатие считается перетаскиванием.
pub const DRAG: f32 = 4.;

pub fn local(at: gpui::Point<Pixels>, area: Bounds<Pixels>) -> Point {
    (f32::from(at.x - area.origin.x), f32::from(at.y - area.origin.y))
}

pub fn extent(area: Bounds<Pixels>) -> (Point, Point) {
    ((area.origin.x.into(), area.origin.y.into()), (area.size.width.into(), area.size.height.into()))
}

struct Grip {
    slide: bool,
    from: Point,
    last: Point,
    moved: bool,
}

pub struct Scheme {
    shared: Shared,
    stage: Stage,
    notes: Rc<Notes>,
    shot: u64,
    grip: Option<Grip>,
    said: Option<String>,
    at: Rc<Cell<Bounds<Pixels>>>,
    last: Option<Instant>,
    bench: Option<Bench>,
}

impl Scheme {
    pub fn new(shared: Shared, bench: Option<u32>, cx: &mut Context<Self>) -> Self {
        cx.observe(&shared.state, |this, _, cx| {
            this.read(cx);
            cx.notify();
        })
        .detach();
        Self {
            shared,
            stage: Stage::new(),
            notes: Rc::new(Notes { floors: Vec::new(), tasks: Default::default() }),
            shot: 0,
            grip: None,
            said: None,
            at: Rc::default(),
            last: None,
            bench: bench.map(Bench::new),
        }
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let state = self.shared.state.read(cx);
        let Some(view) = state.view().filter(|_| state.shot() != self.shot) else { return };
        self.shot = state.shot();
        self.stage.show(place::place(&view.queue, view.road.branch.is_some()));
        self.notes = Rc::new(notes(view, state.now()));
    }

    fn size(&self) -> Point {
        extent(self.at.get()).1
    }

    fn middle(&self) -> Point {
        let (w, h) = self.size();
        (w / 2., h / 2.)
    }

    /// Двигает всё к своим местам и просит ещё кадр, только пока есть что двигать.
    fn animate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let gap = self.last.map_or(0.016, |t| now.duration_since(t).as_secs_f32());
        let still = self.bench.is_none() && self.shared.motion.still(window, cx);
        let size = self.size();
        if let Some(bench) = &mut self.bench {
            let turn = bench.frame(gap);
            self.stage.goal = Look { yaw: place::YAW + turn * 25., zoom: 1.3 + turn * 0.3, ..Look::default() };
        }
        // После покоя первый шаг обычный, а не за всё время покоя.
        let moving = self.stage.step(gap.min(0.033), (size.0.max(1.), size.1.max(1.)), still);
        self.last = moving.then_some(now);
        if moving || self.bench.is_some() {
            window.request_animation_frame();
        }
    }

    fn measured(&mut self, paint: f32, cx: &mut Context<Self>) {
        let cubes = self.stage.scene.cubes.len();
        if self.bench.as_mut().is_some_and(|b| b.painted(paint, cubes)) {
            cx.quit();
        }
    }

    fn controls(&self, cx: &mut Context<Self>) -> gpui::Div {
        let button = |id: &'static str, glyph, name, act: fn(&mut Self), cx: &mut Context<Self>| {
            Button::new(id, &self.shared, "").icon(glyph).name(name).on_click(cx.listener(move |this, _, _, cx| {
                act(this);
                cx.notify();
            }))
        };
        div()
            .absolute()
            .left_3()
            .bottom_3()
            .flex()
            .gap_1()
            .child(button("left", Icon::Undo, words::LEFT, |s| s.stage.goal = s.stage.goal.turned(-12., 0.), cx))
            .child(button("right", Icon::Redo, words::RIGHT, |s| s.stage.goal = s.stage.goal.turned(12., 0.), cx))
            .child(button(
                "less",
                Icon::Zout,
                words::LESS,
                |s| s.stage.goal = s.stage.goal.zoomed(0.75, s.middle()),
                cx,
            ))
            .child(button("more", Icon::Zin, words::MORE, |s| s.stage.goal = s.stage.goal.zoomed(1.33, s.middle()), cx))
            .child(Button::new("all", &self.shared, words::ALL).on_click(cx.listener(|this, _, _, cx| {
                this.stage.goal = Look::default();
                cx.notify();
            })))
    }
}

impl Part for Scheme {
    fn key(&mut self, key: &Keystroke, cx: &mut Context<Self>) {
        let goal = self.stage.goal;
        let alt = key.modifiers.alt;
        self.stage.goal = match key.key.as_str() {
            "left" if alt => goal.turned(-10., 0.),
            "right" if alt => goal.turned(10., 0.),
            "up" if alt => goal.turned(0., 6.),
            "down" if alt => goal.turned(0., -6.),
            "=" | "+" => goal.zoomed(1.25, self.middle()),
            "-" => goal.zoomed(0.8, self.middle()),
            "0" => Look::default(),
            _ => return,
        };
        cx.notify();
    }
}

impl Render for Scheme {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let started = Instant::now();
        self.animate(window, cx);
        let c = self.shared.theme(window);
        let (at, one, two) = (Rc::clone(&self.at), cx.entity(), cx.entity());
        let drawn = canvas(
            move |area, window, _| {
                // Первый кадр ещё не знал размера схемы.
                if at.replace(area) != area {
                    window.request_animation_frame();
                }
                window.insert_hitbox(area, HitboxBehavior::Normal)
            },
            move |area, hitbox, window, cx| {
                let (moved, up) = (one.clone(), one.clone());
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                    if phase.bubble() {
                        let over = hitbox.is_hovered(window);
                        moved.update(cx, |this, cx| this.travel(e, over, cx));
                    }
                });
                window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                    if phase.bubble() {
                        up.update(cx, |this, cx| this.release(e, cx));
                    }
                });
                let this = one.read(cx);
                let (notes, stage) = (Rc::clone(&this.notes), this.stage.frame());
                let state = this.shared.state.read(cx);
                let (picked, here) = (state.picked().map(str::to_owned), state.row().and_then(place::here));
                window.with_content_mask(Some(ContentMask { bounds: area }), |window| {
                    let shown = stage::Shown { picked: picked.as_deref(), here, notes: &notes };
                    stage.paint(extent(area), &c, shown, window, cx)
                });
            },
        );
        let finish = canvas(
            |_, _, _| {},
            move |_, _, _, cx| {
                let spent = started.elapsed().as_secs_f32() * 1000.;
                two.update(cx, |this, cx| this.measured(spent, cx));
            },
        );
        let dragging = self.grip.as_ref().is_some_and(|g| g.moved);
        let pointing = self.stage.hover.is_some();
        div()
            .id("stage")
            .relative()
            .size_full()
            .rounded(px(radius::BLOCK))
            .bg(c.stage)
            .overflow_hidden()
            .when(dragging, |d| d.cursor_grabbing())
            .when(!dragging && pointing, |d| d.cursor_pointer())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, _, cx| this.press(e, e.modifiers.shift, cx)),
            )
            .on_mouse_down(MouseButton::Middle, cx.listener(|this, e, _, cx| this.press(e, true, cx)))
            .on_scroll(cx.listener(|this, e, _, cx| this.wheel(e, cx)))
            .on_pinch(cx.listener(|this, e, _, cx| this.pinch(e, cx)))
            .child(drawn.size_full())
            .child(self.controls(cx))
            .child(finish.absolute().size_0())
    }
}
