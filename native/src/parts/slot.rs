//! Место карточки на доске или строки в списке. Сменилось — карточка едет оттуда, где её видели, а соседи перетаскиваемой
//! раздвигаются. Сдвиг считается по уже разложенному месту, поэтому лишнего кадра на старом месте нет.
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, LayoutId, Pixels, Point, Window,
    deferred, point, px,
};

use super::Flow;
use super::motion::{E, MOVE, SECTION, Tween};

/// Колонка и строка; в списке колонка одна.
pub(crate) type Key = (usize, usize);

pub(crate) struct Seen {
    key: Option<Key>,
    frame: u64,
    /// Где место без сдвигов и где карточку видели на деле.
    pub home: Bounds<Pixels>,
    pub shown: Point<Pixels>,
    flight: Option<(Point<Pixels>, Instant, f32)>,
    /// Расступается перед перетаскиваемой.
    pub aside: Tween,
}

impl Default for Seen {
    fn default() -> Self {
        let (home, shown) = Default::default();
        Self { key: None, frame: 0, home, shown, flight: None, aside: Tween::new(0., SECTION, E) }
    }
}

impl Seen {
    /// С этого кадра место считается новым: карточка доедет до него оттуда, где её видели.
    pub fn forget(&mut self) {
        self.key = self.key.map(|_| (usize::MAX, 0));
    }
}

pub(crate) type Memory = Rc<RefCell<HashMap<String, Seen>>>;

/// Куда поставить перетаскиваемую: угол карточки в точках окна; без `x` она ходит только по своей колонке.
pub(crate) struct Slot {
    pub flow: Flow,
    pub id: String,
    pub key: Key,
    pub held: Option<(Option<Pixels>, Pixels)>,
    pub still: bool,
    pub memory: Memory,
    pub child: Option<AnyElement>,
}

impl Slot {
    /// Едет или тащится: рисуется поверх колонок и не обрезается ими.
    fn above(&self, now: Instant) -> bool {
        let memory = self.memory.borrow();
        let Some(seen) = memory.get(&self.id) else { return false };
        let flying = seen.flight.is_some_and(|(_, start, lasts)| (now - start).as_secs_f32() < lasts);
        self.held.is_some() || flying || (!self.still && seen.key.is_some_and(|k| k != self.key))
    }
}

impl Element for Slot {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, AnyElement) {
        let now = cx.background_executor().now();
        let above = self.above(now);
        let child = self.child.take().unwrap_or_else(|| gpui::Empty.into_any_element());
        let mut child = if above { deferred(child).into_any_element() } else { child };
        (child.request_layout(window, cx), child)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        child: &mut AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) {
        let now = cx.background_executor().now();
        let mut memory = self.memory.borrow_mut();
        let seen = memory.entry(self.id.clone()).or_default();
        // Вид был закрыт или строка за краем: запомненное место устарело, ехать не откуда.
        let frame = self.flow.frame();
        if seen.frame + 1 < frame {
            (seen.key, seen.flight) = (None, None);
        }
        seen.frame = frame;
        if seen.key.is_some_and(|k| k != self.key) {
            let from = seen.shown - bounds.origin;
            let far = f32::from(from.x).hypot(f32::from(from.y));
            let lasts = (0.26 + far * 0.00055).clamp(MOVE.0.as_secs_f32(), MOVE.1.as_secs_f32());
            seen.flight = (!self.still && far >= 3.).then_some((from, now, lasts));
            seen.aside = Tween::new(0., SECTION, E);
        }
        seen.key = Some(self.key);
        seen.home = bounds;
        let mut offset = point(px(0.), px(0.));
        if let Some((from, start, lasts)) = seen.flight {
            let t = (now - start).as_secs_f32() / lasts;
            if t < 1. {
                let left = 1. - E.at(t);
                offset = point(from.x * left, from.y * left);
                if window.is_window_active() {
                    window.request_animation_frame();
                }
            } else {
                seen.flight = None;
            }
        }
        match self.held {
            Some((left, top)) => {
                offset.x = left.map_or(offset.x, |left| left - bounds.origin.x);
                offset.y = top - bounds.origin.y;
            }
            None => {
                offset.y += px(seen.aside.value(now));
                if seen.aside.moving(now) && window.is_window_active() {
                    window.request_animation_frame();
                }
            }
        }
        seen.shown = bounds.origin + offset;
        self.flow.mark(&self.id, Bounds::new(seen.shown, bounds.size));
        drop(memory);
        window.with_element_offset(offset, |window| child.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        child: &mut AnyElement,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        child.paint(window, cx);
    }
}
