//! Всплывающее поверх окна: меню, список выбора и панели с любым содержимым. Растёт из нажатого места,
//! закрывается щелчком мимо и `Esc`, клавиши потом возвращает тому, у кого взяло.
mod frame;

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use gpui::prelude::*;
use gpui::{
    AnyView, App, Bounds, Context, FocusHandle, KeyDownEvent, Pixels, Point, Size, Window, anchored, deferred, div,
    point, px,
};

use super::Motion;
use super::motion::{CLOSE, Curve, E, MENU, O, WINDOW};
use frame::Frame;

/// Дальше этого к краю окна всплывающее не подходит.
pub const EDGE: f32 = 8.;
/// Зазор между кнопкой и тем, что под ней.
pub const GAP: f32 = 4.;
/// Панель внизу листа стоит на столько выше его края.
const LIFT: f32 = 12.;
/// Радиус меню в образце (`Popup.vue`).
const MENU_RADIUS: f32 = 11.;
/// Радиус «Найти или выполнить» в образце (`Find.txt`).
const TOP_RADIUS: f32 = 16.;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Place {
    /// Под кнопкой, а если там тесно и выше просторнее — над ней.
    Under(Bounds<Pixels>),
    /// У места щелчка.
    At(Point<Pixels>),
    /// Внизу листа.
    Bottom(Bounds<Pixels>),
    /// Вверху посередине окна, остальное не затемнено.
    Top,
    /// Посередине окна, остальное затемнено.
    Center,
    /// Окно поверх окна: растёт из нажатого, встаёт посередине и окно не затемняет.
    Sheet(Point<Pixels>),
}

impl Place {
    /// Отступ от верха окна у [`Place::Top`], по образцу (`Find.txt`).
    pub const TOP: f32 = 68.;

    /// Левый верхний угол блока размера `of` в окне `view`.
    pub fn origin(self, of: Size<Pixels>, view: Size<Pixels>) -> Point<Pixels> {
        let (w, h) = (f32::from(of.width), f32::from(of.height));
        let (wide, tall) = (f32::from(view.width), f32::from(view.height));
        let inside = |at: f32, long: f32, room: f32| at.min(room - EDGE - long).max(EDGE);
        let (x, y) = match self {
            Self::Under(a) => {
                let (top, bottom) = (f32::from(a.origin.y), f32::from(a.bottom()));
                let (below, above) = (tall - bottom - GAP - EDGE, top - GAP - EDGE);
                let y = if h <= below || below >= above { bottom + GAP } else { top - GAP - h };
                (f32::from(a.origin.x), inside(y, h, tall))
            }
            Self::At(p) => {
                let y = f32::from(p.y);
                (f32::from(p.x), inside(if y + h <= tall - EDGE { y } else { y - h }, h, tall))
            }
            Self::Bottom(a) => (f32::from(a.center().x) - w / 2., inside(f32::from(a.bottom()) - LIFT - h, h, tall)),
            Self::Top => ((wide - w) / 2., inside(Self::TOP, h, tall)),
            Self::Center | Self::Sheet(_) => ((wide - w) / 2., inside((tall - h) / 2., h, tall)),
        };
        point(px(inside(x, w, wide)), px(y))
    }

    /// Сколько высоты есть у списка.
    pub fn room(self, view: Size<Pixels>) -> Pixels {
        let tall = f32::from(view.height);
        px(match self {
            Self::Under(a) => (tall - f32::from(a.bottom())).max(f32::from(a.origin.y)) - GAP - EDGE,
            _ => tall - 2. * EDGE,
        })
    }

    /// Точка, из которой растёт блок, занявший `to`.
    fn source(self, to: Bounds<Pixels>) -> Point<Pixels> {
        match self {
            Self::Under(a) => a.center(),
            Self::At(p) | Self::Sheet(p) => p,
            Self::Bottom(a) => point(a.center().x, a.bottom()),
            Self::Center => to.center(),
            Self::Top => point(to.center().x, to.origin.y),
        }
    }

    fn small(self) -> bool {
        matches!(self, Self::Under(_) | Self::At(_) | Self::Top)
    }

    /// Меню растёт чуть-чуть и быстро, окно — заметно (`RULES.md`, «Движение»).
    fn growth(self) -> (f32, std::time::Duration, Curve) {
        if self.small() { (0.965, MENU, O) } else { (0.4, WINDOW, E) }
    }
}

struct Layer {
    id: u64,
    place: Place,
    view: AnyView,
    focus: FocusHandle,
    /// Кому внутри отданы клавиши: сюда они возвращаются, когда то, где был курсор, пропало.
    keys: FocusHandle,
    back: Option<FocusHandle>,
    opened: Instant,
    closing: Option<Instant>,
    still: bool,
    /// Где сейчас нарисована подложка.
    plate: Rc<Cell<Bounds<Pixels>>>,
}

/// Одно на окно: стопка открытого, сверху последнее.
pub struct Popups {
    layers: Vec<Layer>,
    opened: u64,
    dark: Option<bool>,
    motion: Motion,
}

impl Popups {
    pub(super) fn new(dark: Option<bool>, motion: Motion) -> Self {
        Self { layers: Vec::new(), opened: 0, dark, motion }
    }

    pub fn is_open(&self) -> bool {
        self.layers.iter().any(|l| l.closing.is_none())
    }

    /// Кому клавиши у верхнего открытого; `None` — поверх окна ничего не открыто.
    pub fn keys(&self) -> Option<FocusHandle> {
        self.layers.iter().rfind(|l| l.closing.is_none()).map(|l| l.keys.clone())
    }

    /// `Tab` при открытом поверх окна ходит только по верхнему блоку: по кругу, пока не вернётся в него.
    pub fn tab(&self, back: bool, window: &mut Window, cx: &mut App) {
        let Some(top) = self.layers.iter().rfind(|l| l.closing.is_none()) else { return };
        let from = window.focused(cx);
        let mut first = None;
        loop {
            if back {
                window.focus_prev(cx);
            } else {
                window.focus_next(cx);
            }
            let Some(at) = window.focused(cx) else { break };
            if top.focus.contains(&at, window) {
                return;
            }
            // Круг пройден: нажимать в блоке нечего.
            if first.as_ref() == Some(&at) {
                break;
            }
            first.get_or_insert(at);
        }
        if let Some(from) = from {
            window.focus(&from, cx);
        }
    }

    /// Подложка верхнего блока, как она нарисована сейчас.
    pub fn plate(&self) -> Option<Bounds<Pixels>> {
        self.layers.last().map(|l| l.plate.get())
    }

    /// `focus` — кому внутри отдать клавиши; не задан — их ждёт сама панель.
    pub fn open(
        &mut self,
        place: Place,
        view: impl Into<AnyView>,
        focus: Option<FocusHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let own = cx.focus_handle();
        let back = window.focused(cx);
        let keys = focus.unwrap_or_else(|| own.clone());
        window.focus(&keys, cx);
        self.opened += 1;
        self.layers.push(Layer {
            id: self.opened,
            place,
            view: view.into(),
            focus: own,
            keys,
            back,
            opened: cx.background_executor().now(),
            closing: None,
            still: self.motion.still(window, cx),
            plate: Rc::default(),
        });
        cx.notify();
    }

    /// Закрывает верхнее.
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.layers.iter().rposition(|l| l.closing.is_none()) else { return };
        if let Some(back) = &self.layers[at].back {
            window.focus(back, cx);
        }
        if self.motion.still(window, cx) {
            self.layers.remove(at);
        } else {
            let layer = &mut self.layers[at];
            layer.closing = Some(cx.background_executor().now());
            let id = layer.id;
            let timer = cx.background_executor().timer(CLOSE);
            cx.spawn(async move |popups, cx| {
                timer.await;
                // Окно закрылось — убирать нечего.
                let _ = popups.update(cx, |popups, cx| {
                    popups.layers.retain(|l| l.id != id);
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }
}

impl Render for Popups {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = super::theme(self.dark, window);
        let now = cx.background_executor().now();
        let view = window.viewport_size();
        let mut all = div();
        for (i, layer) in self.layers.iter().enumerate() {
            let (from, lasts, curve) = layer.place.growth();
            let (since, lasts) = match layer.closing {
                Some(at) => (at, CLOSE),
                None => (layer.opened, lasts),
            };
            let t =
                if layer.still { 1. } else { now.saturating_duration_since(since).as_secs_f32() / lasts.as_secs_f32() };
            let t = t.min(1.);
            if t < 1. && window.is_window_active() {
                window.request_animation_frame();
            }
            // Уход — тот же путь назад.
            let (grown, shown) = match layer.closing {
                Some(_) => (1. - curve.at(t), 1. - curve.at(t)),
                None => (curve.at(t), (t / 0.4).min(1.)),
            };
            let closing = layer.closing.is_some();
            if !closing {
                let shade = div()
                    .id(("shade", layer.id))
                    .w(view.width)
                    .h(view.height)
                    .occlude()
                    .when(layer.place == Place::Center, |d| d.bg(c.deep.opacity(c.deep.a * shown)))
                    .on_any_mouse_down(cx.listener(|popups, _, window, cx| {
                        cx.stop_propagation();
                        popups.close(window, cx);
                    }));
                let shade = anchored().position(Point::default()).child(shade);
                all = all.child(deferred(shade).with_priority(1 + 2 * i));
            }
            let content = div()
                .id(("popup", layer.id))
                .max_w(view.width - px(2. * EDGE))
                .max_h(view.height - px(2. * EDGE))
                .overflow_hidden()
                .opacity(shown)
                .text_color(c.ink)
                .when(!closing, |d| {
                    d.track_focus(&layer.focus)
                        .occlude()
                        .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                        .on_key_down(cx.listener(|popups, e: &KeyDownEvent, window, cx| {
                            if e.keystroke.key == "escape" {
                                popups.motion.keyed(cx);
                                popups.close(window, cx);
                                cx.stop_propagation();
                            }
                        }))
                })
                .child(layer.view.clone());
            let frame = Frame {
                child: content.into_any_element(),
                place: layer.place,
                scale: from + (1. - from) * grown,
                shown,
                theme: c,
                plate: Rc::clone(&layer.plate),
            };
            all = all.child(deferred(frame).with_priority(2 + 2 * i));
        }
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;

    #[test]
    fn a_popup_never_leaves_the_window() {
        let view = size(px(800.), px(600.));
        let of = size(px(200.), px(300.));
        let button = |x: f32, y: f32| Place::Under(Bounds::new(point(px(x), px(y)), size(px(80.), px(20.))));
        assert_eq!(button(100., 100.).origin(of, view), point(px(100.), px(124.)));
        // Внизу тесно — над кнопкой; у правого края — левее.
        assert_eq!(button(750., 500.).origin(of, view), point(px(592.), px(196.)));
        assert_eq!(Place::At(point(px(790.), px(590.))).origin(of, view), point(px(592.), px(290.)));
        assert_eq!(Place::At(point(px(0.), px(0.))).origin(of, view), point(px(8.), px(8.)));
        assert_eq!(Place::Center.origin(of, view), point(px(300.), px(150.)));
        let sheet = Bounds::new(point(px(200.), px(50.)), size(px(400.), px(500.)));
        assert_eq!(Place::Bottom(sheet).origin(of, view), point(px(300.), px(238.)));
    }
}
