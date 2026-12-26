//! Движение окна: кривые и сроки из `RULES.md` макета и правила, когда двигать нельзя.
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{Animation, AnimationExt, App, ElementId, IntoElement, Styled, Svg, Transformation, Window, percentage};

/// Кривая CSS `cubic-bezier(x1, y1, x2, y2)`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Curve(pub f32, pub f32, pub f32, pub f32);

pub const E: Curve = Curve(0.32, 0.72, 0., 1.);
pub const O: Curve = Curve(0.23, 1., 0.32, 1.);
pub const IO: Curve = Curve(0.77, 0., 0.175, 1.);
pub const CUBE: Curve = Curve(0.45, 0.05, 0.35, 1.);

const fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// Переезд карточки: от короткого пути к длинному.
pub const MOVE: (Duration, Duration) = (ms(300), ms(600));
pub const CUBE_DOWN: Duration = ms(720);
pub const QUESTION: Duration = ms(380);
pub const SECTION: Duration = ms(420);
pub const SECTION_OUT: Duration = ms(120);
pub const WINDOW: Duration = ms(340);
pub const CLOSE: Duration = ms(150);
pub const MENU: Duration = ms(140);
pub const STOP: Duration = ms(280);
pub const INSPECTOR: Duration = ms(280);
pub const PRESS: Duration = ms(120);
pub const SWITCH: Duration = ms(200);
/// Круг вокруг занятого и значок занятой кнопки.
pub const BUSY: Duration = ms(1900);
/// Столько после нажатия клавиши всё меняется сразу.
pub const AFTER_KEY: Duration = ms(450);

impl Curve {
    /// Доля пути в долю срока `t`.
    pub fn at(self, t: f32) -> f32 {
        let Self(x1, y1, x2, y2) = self;
        let bezier = |a: f32, b: f32, s: f32| {
            let r = 1. - s;
            3. * r * r * s * a + 3. * r * s * s * b + s * s * s
        };
        if t <= 0. || t >= 1. {
            return t.clamp(0., 1.);
        }
        // x растёт по всей кривой, поэтому параметр находится делением пополам.
        let (mut low, mut high) = (0_f32, 1_f32);
        for _ in 0..24 {
            let mid = (low + high) / 2.;
            if bezier(x1, x2, mid) < t { low = mid } else { high = mid }
        }
        bezier(y1, y2, (low + high) / 2.)
    }
}

/// Величина, которая едет к цели. Новая цель на полпути — поехали с того места, где застали.
#[derive(Clone, Copy, Debug)]
pub struct Tween {
    from: f32,
    to: f32,
    start: Option<Instant>,
    lasts: Duration,
    curve: Curve,
}

impl Tween {
    pub fn new(value: f32, lasts: Duration, curve: Curve) -> Self {
        Self { from: value, to: value, start: None, lasts, curve }
    }

    pub fn value(&self, now: Instant) -> f32 {
        let Some(start) = self.start else { return self.to };
        let t = now.saturating_duration_since(start).as_secs_f32() / self.lasts.as_secs_f32();
        self.from + (self.to - self.from) * self.curve.at(t)
    }

    pub fn moving(&self, now: Instant) -> bool {
        self.start.is_some_and(|start| now.saturating_duration_since(start) < self.lasts)
    }

    /// `still` — без движения: значение сразу у цели.
    pub fn aim(&mut self, to: f32, now: Instant, still: bool) {
        if still {
            (self.to, self.start) = (to, None);
        } else if to != self.to {
            (self.from, self.to, self.start) = (self.value(now), to, Some(now));
        }
    }

    /// Значение для этого кадра; пока едет, просит следующий.
    pub fn frame(&self, window: &mut Window, cx: &App) -> f32 {
        let now = cx.background_executor().now();
        if self.moving(now) && window.is_window_active() {
            window.request_animation_frame();
        }
        self.value(now)
    }
}

/// Когда двигать нельзя: «Меньше движения», окно не активно или только что нажали клавишу.
pub fn instant(reduce: bool, active: bool, since_key: Option<Duration>) -> bool {
    reduce || !active || since_key.is_some_and(|d| d < AFTER_KEY)
}

/// Помнит последнее нажатие клавиши: одно на окно.
#[derive(Clone, Default)]
pub struct Motion(Rc<Cell<Option<Instant>>>);

impl Motion {
    pub fn keyed(&self, cx: &App) {
        self.0.set(Some(cx.background_executor().now()));
    }

    pub fn still(&self, window: &Window, cx: &App) -> bool {
        let since = self.0.get().map(|at| cx.background_executor().now().saturating_duration_since(at));
        instant(cx.reduce_motion(), window.is_window_active(), since)
    }
}

/// Значок занятого крутится; неактивное окно показывает его на месте.
pub fn spin(id: impl Into<ElementId>, svg: Svg, window: &Window) -> gpui::AnyElement {
    if !window.is_window_active() {
        return svg.into_any_element();
    }
    let turn = Animation::new(BUSY).repeat();
    svg.with_animation(id, turn, |svg, t| svg.with_transformation(Transformation::rotate(percentage(t))))
        .into_any_element()
}

/// Кольцо расходится от занятого и гаснет; `reach` — на сколько точек в каждую сторону.
pub fn ring<E: Styled + IntoElement + 'static>(
    id: impl Into<ElementId>,
    element: E,
    reach: f32,
    window: &Window,
) -> gpui::AnyElement {
    let grow = move |element: E, t: f32| {
        let t = (t / 0.8).min(1.);
        let by = gpui::px(-reach * t);
        element.top(by).left(by).right(by).bottom(by).opacity(0.75 * (1. - t))
    };
    if !window.is_window_active() {
        return grow(element, 0.3).into_any_element();
    }
    element.with_animation(id, Animation::new(BUSY).repeat(), grow).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_curve_goes_from_start_to_end_and_eases_out() {
        assert_eq!((E.at(0.), E.at(1.)), (0., 1.));
        assert!(E.at(0.5) > 0.8, "E в середине срока уже почти на месте: {}", E.at(0.5));
        assert!((Curve(0., 0., 1., 1.).at(0.3) - 0.3).abs() < 0.001);
    }

    #[test]
    fn an_interrupted_move_goes_on_from_where_it_was() {
        let start = Instant::now();
        let mut at = Tween::new(0., ms(100), E);
        at.aim(100., start, false);
        let middle = start + ms(40);
        let caught = at.value(middle);
        assert!(caught > 0. && caught < 100.);
        at.aim(0., middle, false);
        assert!((at.value(middle) - caught).abs() < 0.001, "без скачка");
        assert_eq!(at.value(middle + ms(100)), 0.);
        assert!(!at.moving(middle + ms(100)));
    }

    #[test]
    fn after_a_key_with_less_motion_and_in_the_background_it_changes_at_once() {
        assert!(!instant(false, true, None));
        assert!(instant(false, true, Some(ms(449))));
        assert!(!instant(false, true, Some(ms(450))));
        assert!(instant(true, true, None));
        assert!(instant(false, false, None));
        let now = Instant::now();
        let mut at = Tween::new(0., ms(100), O);
        at.aim(5., now, true);
        assert_eq!((at.value(now), at.moving(now)), (5., false));
    }
}
