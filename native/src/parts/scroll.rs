//! Прокрутка окна: своя тонкая полоса лежит поверх содержимого, ширину не меняет и соседей не двигает.
//! Место помнит `Scroll`: пока он жив в части окна, список открывается там же.
use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    Bounds, DispatchPhase, ElementId, Hitbox, HitboxBehavior, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, ScrollHandle, Window, canvas, div, point, px, quad, size,
};

use crate::theme::{Theme, size::SCROLL};

/// Короче этого ползунок не ухватить.
const SHORTEST: f32 = 24.;

#[derive(Clone, Default)]
pub struct Scroll {
    pub handle: ScrollHandle,
    /// За какое место ползунка держат, от его верха.
    grab: Rc<Cell<Option<f32>>>,
}

/// Верх и длина ползунка: `view` — высота окна прокрутки, `hidden` — сколько не помещается, `gone` — уже прокручено.
pub fn thumb(view: f32, hidden: f32, gone: f32) -> Option<(f32, f32)> {
    if hidden < 0.5 || view <= SHORTEST {
        return None;
    }
    let long = (view * view / (view + hidden)).max(SHORTEST);
    Some(((gone / hidden).clamp(0., 1.) * (view - long), long))
}

impl Scroll {
    /// Полоса для того, что прокручивается само (`uniform_list`).
    pub fn of(handle: ScrollHandle) -> Self {
        Self { handle, grab: Rc::default() }
    }

    /// Только полоса: лежит у правого края родителя с `relative`.
    pub fn bar(&self, c: &Theme) -> impl IntoElement + use<> {
        let (handle, grab, color) = (self.handle.clone(), Rc::clone(&self.grab), c.ink.opacity(0.28));
        let hitbox = |area, window: &mut Window, _: &mut gpui::App| window.insert_hitbox(area, HitboxBehavior::Normal);
        let bar = canvas(hitbox, move |area, hit, window, _| paint(area, hit, &handle, &grab, color, window));
        bar.absolute().top_0().bottom_0().right_0().w(px(SCROLL + 4.))
    }

    /// Прокручиваемая область: занимает всё место родителя.
    pub fn area(&self, id: impl Into<ElementId>, c: &Theme, content: impl IntoElement) -> gpui::Div {
        div()
            .relative()
            .size_full()
            .min_h_0()
            .child(
                div()
                    .id(id)
                    .size_full()
                    .overflow_y_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&self.handle)
                    .on_key_up({
                        let handle = self.handle.clone();
                        move |_, window, cx| {
                            if let Some(at) = super::reach::reached(cx) {
                                reveal(&handle, &ScrollHandle::new(), at);
                                window.refresh();
                            }
                        }
                    })
                    .child(content),
            )
            .child(self.bar(c))
    }
}

/// Подвигает колонку и доску, чтобы карточка была на виду.
pub(crate) fn reveal(list: &ScrollHandle, across: &ScrollHandle, card: Bounds<Pixels>) {
    let into = |low: Pixels, high: Pixels, from: Pixels, to: Pixels| {
        if low < from {
            from - low
        } else if high > to {
            to - high
        } else {
            px(0.)
        }
    };
    let (seen, offset) = (list.bounds(), list.offset());
    let down = into(card.top(), card.bottom(), seen.top(), seen.bottom());
    list.set_offset(point(offset.x, offset.y + down));
    let (seen, offset) = (across.bounds(), across.offset());
    let along = into(card.left(), card.right(), seen.left(), seen.right());
    across.set_offset(point(offset.x + along, offset.y));
}

fn paint(
    area: Bounds<Pixels>,
    hit: Hitbox,
    handle: &ScrollHandle,
    grab: &Rc<Cell<Option<f32>>>,
    color: gpui::Hsla,
    window: &mut Window,
) {
    let (view, hidden) = (f32::from(area.size.height), f32::from(handle.max_offset().y));
    let Some((top, long)) = thumb(view, hidden, -f32::from(handle.offset().y)) else { return };
    let at = point(area.origin.x + px(2.), area.origin.y + px(top));
    let bar = Bounds { origin: at, size: size(px(SCROLL), px(long)) };
    window.paint_quad(quad(bar, px(SCROLL / 2.), color, px(0.), gpui::transparent_black(), Default::default()));
    let (held, origin) = (Rc::clone(grab), area.origin.y);
    window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
        if phase == DispatchPhase::Capture && e.button == MouseButton::Left && hit.is_hovered(window) {
            // Под меню и панелями полоса не ловит.
            let inside = f32::from(e.position.y - origin) - top;
            // Мимо ползунка — он встаёт серединой под указатель.
            held.set(Some(if (0. ..=long).contains(&inside) { inside } else { long / 2. }));
            cx.stop_propagation();
        }
    });
    let (held, moved) = (Rc::clone(grab), handle.clone());
    window.on_mouse_event(move |e: &MouseMoveEvent, _, window, _| {
        let Some(inside) = held.get() else { return };
        if e.pressed_button != Some(MouseButton::Left) {
            return held.set(None);
        }
        let share = ((f32::from(e.position.y - origin) - inside) / (view - long).max(1.)).clamp(0., 1.);
        moved.set_offset(point(moved.offset().x, px(-share * hidden)));
        window.refresh();
    });
    let held = Rc::clone(grab);
    window.on_mouse_event(move |_: &MouseUpEvent, _, _, _| held.set(None));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_thumb_shows_only_what_does_not_fit() {
        assert_eq!(thumb(300., 0., 0.), None);
        assert_eq!(thumb(300., 300., 0.), Some((0., 150.)));
        assert_eq!(thumb(300., 300., 300.), Some((150., 150.)));
        assert_eq!(thumb(300., 30_000., 30_000.), Some((276., 24.)));
    }
}
