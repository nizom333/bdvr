//! «Схема»: задачи кубиками на этажах веток. Клавиши камеры, кадр и замер плавности.
mod bench;
mod camera;
mod chrome;
mod digits;
mod labels;
mod mouse;
mod notes;
mod paint;
mod place;
mod signs;
mod stage;
mod words;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use bdvr::view::State;
use gpui::prelude::*;
use gpui::{
    Bounds, ContentMask, Context, HitboxBehavior, Keystroke, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Window, canvas, div, linear_color_stop, linear_gradient, px,
};

pub use self::bench::Bench;
pub use self::labels::Rect;
use self::notes::{Notes, notes};
use self::paint::Shown;
pub(crate) use self::paint::colors;
pub use self::place::{Key, Look, Point, Tone};
pub use self::signs::Painted;
use self::stage::Stage;
use crate::parts::{Part, Shared};
use crate::theme::{Theme, radius};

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
    /// Пробел держат: тащить — двигать, а не вращать.
    space: bool,
    /// Этаж, по которому щёлкнули.
    opened: Option<Key>,
    said: Option<String>,
    at: Rc<Cell<Bounds<Pixels>>>,
    painted: Rc<RefCell<Painted>>,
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
            notes: Rc::default(),
            shot: 0,
            grip: None,
            space: false,
            opened: None,
            said: None,
            at: Rc::default(),
            painted: Rc::default(),
            last: None,
            bench: bench.map(Bench::new),
        }
    }

    /// Куда едет камера.
    pub fn goal(&self) -> Look {
        self.stage.goal
    }

    /// Где что нарисовано в последнем кадре.
    pub fn painted(&self) -> Painted {
        self.painted.borrow().clone()
    }

    /// Что-то ещё едет и просит кадры.
    pub fn moving(&self) -> bool {
        self.last.is_some()
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let state = self.shared.state.read(cx);
        let Some(view) = state.view().filter(|_| state.shot() != self.shot) else { return };
        self.shot = state.shot();
        let scene = place::place(view);
        self.notes = Rc::new(notes(view, &scene, state.now()));
        self.stage.show(scene);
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
        let moving = self.stage.step(now, gap.min(0.033), (size.0.max(1.), size.1.max(1.)), still);
        self.last = moving.then_some(now);
        if (moving && window.is_window_active()) || self.bench.is_some() {
            window.request_animation_frame();
        }
    }

    fn measured(&mut self, paint: f32, cx: &mut Context<Self>) {
        let cubes = self.stage.scene.cubes.len();
        if self.bench.as_mut().is_some_and(|b| b.painted(paint, cubes)) {
            cx.quit();
        }
    }

    /// Мир и надписи одного кадра.
    fn draw(&self, c: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let (at, one) = (Rc::clone(&self.at), cx.entity());
        canvas(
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
                let (notes, stage, painted) = (Rc::clone(&this.notes), this.stage.clone(), Rc::clone(&this.painted));
                let opened = this.opened;
                let flow = this.shared.flow.clone();
                if stage.scene.floors.is_empty() {
                    return;
                }
                let state = this.shared.state.read(cx);
                let picked = state.picked().map(str::to_owned);
                let row = state.path_row();
                let here = row.and_then(place::here);
                // Пройденные и те, у которых задача уже стоит, черты не показывают.
                let mut stops: Vec<_> = row.map_or_else(Vec::new, |r| r.stops.clone());
                stops.extend(state.view().into_iter().flat_map(|v| v.road.stops.clone()));
                stops.sort_by_key(|s| *s as u8);
                stops.dedup();
                stops.retain(|s| {
                    !row.is_some_and(|r| {
                        r.steps.iter().any(|t| t.name == *s && matches!(t.state, State::Done | State::You))
                    })
                });
                window.with_content_mask(Some(ContentMask { bounds: area }), |window| {
                    let shown = Shown { picked: picked.as_deref(), here, stops: &stops, opened };
                    let (origin, size) = extent(area);
                    paint::world(&stage, &stage.camera(size).shifted(origin), &c, &shown, window, cx);
                    let over = chrome::covered(size, window.viewport_size().width.into());
                    let drawn = signs::write(&stage, (origin, size, &over), &c, &notes, &shown, window, cx);
                    for (id, r) in &drawn.cubes {
                        let size = gpui::size(px(r.r - r.l), px(r.b - r.t));
                        flow.mark(id, Bounds::new(gpui::point(px(r.l), px(r.t)), size));
                    }
                    *painted.borrow_mut() = drawn;
                });
            },
        )
        .size_full()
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
            "space" => {
                self.space = true;
                goal
            }
            _ => return,
        };
        cx.notify();
    }

    fn released(&mut self, key: &Keystroke, cx: &mut Context<Self>) {
        if key.key == "space" {
            self.space = false;
            cx.notify();
        }
    }
}

impl Render for Scheme {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let started = Instant::now();
        self.animate(window, cx);
        let c = self.shared.theme(window);
        let two = cx.entity();
        let finish = canvas(
            |_, _, _| {},
            move |_, _, _, cx| {
                let spent = started.elapsed().as_secs_f32() * 1000.;
                two.update(cx, |this, cx| this.measured(spent, cx));
            },
        );
        let dragging = self.grip.as_ref().is_some_and(|g| g.moved);
        let pointing = self.stage.hover.is_some();
        let wide = f32::from(window.viewport_size().width);
        let light = c.stage.blend(c.win.opacity(0.6));
        div()
            .id("stage")
            .relative()
            .size_full()
            .rounded(px(radius::BLOCK))
            .bg(linear_gradient(160., linear_color_stop(light, 0.), linear_color_stop(c.stage, 0.7)))
            .overflow_hidden()
            .when(self.space && !dragging, |d| d.cursor_grab())
            .when(dragging, |d| d.cursor_grabbing())
            .when(!dragging && !self.space && pointing, |d| d.cursor_pointer())
            .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, _, cx| this.press(e, false, cx)))
            .on_mouse_down(MouseButton::Middle, cx.listener(|this, e, _, cx| this.press(e, true, cx)))
            .on_scroll(cx.listener(|this, e, _, cx| this.wheel(e, cx)))
            .on_pinch(cx.listener(|this, e, _, cx| this.pinch(e, cx)))
            .child(self.draw(c, cx))
            .children(self.legend(&c, wide))
            .child(self.controls(&c, cx))
            .child(finish.absolute().size_0())
    }
}
