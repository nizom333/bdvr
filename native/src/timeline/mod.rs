//! Шкала времени внизу: тащить, приближать, выбирать задачу и пускать время по прошлому и прогнозу.
mod draw;
mod head;
mod line;
mod model;
mod playback;
mod pointer;
mod still;
mod words;

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use gpui::prelude::*;
use gpui::{
    Bounds, Context, Keystroke, MouseButton, MouseMoveEvent, MouseUpEvent, Pixels, Task, Window, canvas, div, px,
};
use jiff::Timestamp;

use self::line::{AXIS, Line, NAMES};
pub(crate) use self::still::still;
pub(crate) use self::words::times;
use crate::parts::{Part, Shared};
use crate::scheme::{Point, extent};

/// Верх шкалы: поле, заголовок и место под подпись черты «сейчас».
const HEAD: (f32, f32, f32) = (20., 24., 22.);
/// То же в низком окне, где всё в одну дорожку.
const HEAD_LOW: (f32, f32, f32) = (4., 24., 20.);
/// Ниже этого окна шкала в одну строку.
const LOW: f32 = 700.;
/// Столько середина не уступает, и столько над ней занимают заголовок и путь.
const MIDDLE: f32 = 280.;
const ABOVE: f32 = 192.;

#[derive(Clone, Copy, PartialEq)]
enum Drag {
    /// Двигают время под окном шкалы.
    Pan,
    /// Тянут черту «сейчас».
    Time,
}

struct Grip {
    drag: Drag,
    from: Point,
    last: Point,
    moved: bool,
    twice: bool,
}

pub struct Timeline {
    shared: Shared,
    line: Line,
    shot: u64,
    grip: Option<Grip>,
    said: Option<String>,
    at: Rc<Cell<Bounds<Pixels>>>,
    last: Option<Instant>,
    /// Пока оно живо, время идёт само.
    playing: Option<Task<()>>,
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
            shot: 0,
            grip: None,
            said: None,
            at: Rc::default(),
            last: None,
            playing: None,
        }
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let state = self.shared.state.read(cx);
        if state.seeing().is_none() {
            self.playing = None;
        }
        let Some(view) = state.real().filter(|_| state.shot() != self.shot) else { return };
        self.shot = state.shot();
        self.line.show(view, state.real_now());
    }

    /// Встаёт в окно высотой `tall` и говорит, сколько места берёт снизу; 0 — шкалы нет.
    pub fn fit(&mut self, tall: f32) -> f32 {
        if tall < 560. {
            return 0.;
        }
        self.line.compact = false;
        let full = self.height();
        self.line.compact = tall < LOW || tall - full - ABOVE < MIDDLE;
        self.height()
    }

    fn head(&self) -> (f32, f32, f32) {
        if self.line.compact { HEAD_LOW } else { HEAD }
    }

    fn height(&self) -> f32 {
        let (pad, row, gap) = self.head();
        pad + row + gap + self.line.low() + if self.line.compact { 4. } else { AXIS }
    }

    /// Нажатие здесь не возвращает настоящее: это сама шкала.
    pub fn holds(&self, at: gpui::Point<Pixels>) -> bool {
        let (pad, row, gap) = self.head();
        let mut area = self.at.get();
        area.origin.y -= px(pad + row + gap);
        area.size.height += px(pad + row + gap);
        area.contains(&at)
    }

    pub fn under_pointer(&self) -> bool {
        self.line.pointer.is_some()
    }

    fn width(&self) -> f32 {
        self.at.get().size.width.into()
    }

    /// Какое время видно на шкале (куда она едет), секунды эпохи.
    pub fn span(&self) -> (i64, i64) {
        let (from, to) = self.line.goal();
        (from.round() as i64, to.round() as i64)
    }

    /// Где в окне стоит момент `at` на дорожке `lane`; последняя дорожка — человека.
    pub fn spot(&self, lane: usize, at: i64) -> (f32, f32) {
        let area = self.at.get();
        let x = f32::from(area.origin.x) + self.line.x(at as f64, self.width());
        (x, f32::from(area.origin.y) + Line::top(lane) + 8.)
    }

    /// Правый край строки заголовка и её середина — там кнопки времени.
    pub fn buttons(&self) -> (f32, f32) {
        let (_, row, gap) = self.head();
        let area = self.at.get();
        (f32::from(area.right()), f32::from(area.origin.y) - gap - row / 2.)
    }

    /// Сколько дорожек нарисовано.
    pub fn lanes(&self) -> usize {
        self.line.lanes().len()
    }

    /// Настоящее и то, что показано.
    fn moments(&self, cx: &Context<Self>) -> (i64, i64) {
        let state = self.shared.state.read(cx);
        (state.real_now().as_second(), state.now().as_second())
    }

    fn see(&mut self, at: Option<i64>, cx: &mut Context<Self>) {
        let at = at.and_then(|at| Timestamp::from_second(at).ok());
        self.shared.state.update(cx, |state, cx| {
            state.see(at.map(|at| (at, playback::foreseen as _)));
            cx.notify();
        });
    }

    /// Пускает время от показанного момента до конца прогноза; из конца — сначала.
    fn play(&mut self, cx: &mut Context<Self>) {
        let (now, seen) = self.moments(cx);
        let far = self.line.model.far().unwrap_or(now).max(now);
        let from = if seen >= far { self.line.model.first().unwrap_or(now) } else { seen };
        let pace = playback::pace(from, far);
        self.see(Some(from), cx);
        self.playing = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(playback::TICK).await;
                let going = this.update(cx, |this, cx| {
                    // Настоящее время вернули мимо шкалы: не уводить из него снова.
                    if this.shared.state.read(cx).seeing().is_none() {
                        this.halt(cx);
                        return false;
                    }
                    let at = (this.moments(cx).1 + pace).min(far);
                    this.see(Some(at), cx);
                    if at >= far {
                        this.playing = None;
                    }
                    cx.notify();
                    at < far
                });
                if !matches!(going, Ok(true)) {
                    break;
                }
            }
        }));
        cx.notify();
    }

    /// Окно перестало быть активным: время само не идёт, кадров нет.
    pub(crate) fn rest(&mut self, cx: &mut Context<Self>) {
        if self.playing.is_some() {
            self.halt(cx);
        }
    }

    fn halt(&mut self, cx: &mut Context<Self>) {
        self.playing = None;
        cx.notify();
    }

    fn animate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let gap = self.last.map_or(0.016, |t| now.duration_since(t).as_secs_f32());
        // После покоя первый шаг обычный, а не за всё время покоя.
        let moving = self.line.step(gap.min(0.033), self.shared.motion.still(window, cx));
        self.last = moving.then_some(now);
        if moving && window.is_window_active() {
            window.request_animation_frame();
        }
    }
}

impl Part for Timeline {
    fn key(&mut self, key: &Keystroke, cx: &mut Context<Self>) {
        let width = self.width();
        let middle = self.line.pointer.map_or((NAMES + width) / 2., |p| p.0);
        let step = (width - NAMES) / 6.;
        match key.key.as_str() {
            "left" if !key.modifiers.alt => self.line.slide(step, width),
            "right" if !key.modifiers.alt => self.line.slide(-step, width),
            "=" | "+" => self.line.zoom(1.5, middle, width),
            "-" => self.line.zoom(1. / 1.5, middle, width),
            "0" => self.line.reset(),
            _ => return,
        }
        cx.notify();
    }
}

impl Render for Timeline {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.animate(window, cx);
        let c = self.shared.theme(window);
        let (at, entity) = (Rc::clone(&self.at), cx.entity());
        let title = self.title(&c, cx);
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
                let line = this.line.clone();
                let state = this.shared.state.read(cx);
                let shown = draw::Shown {
                    now: state.real_now().as_second(),
                    at: state.seeing().map(|t| t.as_second()),
                    forecast: state.real().is_some_and(|v| v.forecast.is_some()),
                    quiet: false,
                };
                line.paint(extent(area), &c, shown, window, cx);
            },
        );
        div()
            .id("time")
            .size_full()
            .flex()
            .flex_col()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, e, _, cx| this.press(e, cx)))
            .on_scroll(cx.listener(|this, e, _, cx| this.wheel(e, cx)))
            .on_pinch(cx.listener(|this, e, _, cx| this.pinch(e, cx)))
            .child(title)
            .child(drawn.w_full().flex_1())
    }
}
