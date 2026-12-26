//! Переезд задач между видами: вид отмечает, где нарисовал задачу, а окно ведёт плитку от прежнего места к новому.
//! Ушедшая из очереди гаснет на месте, новая проступает.
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use gpui::{App, Bounds, Pixels, SharedString, TextRun, Window, fill, point, px, size};

use super::motion::{E, SECTION};
use crate::scheme::{Tone, colors};
use crate::state::Pane;
use crate::theme::Theme;

/// Что написано на плитке задачи в пути.
#[derive(Clone)]
pub struct Card {
    pub number: SharedString,
    pub tone: Tone,
}

struct Flight {
    id: String,
    from: Bounds<Pixels>,
    card: Card,
    /// Задачи больше нет: плитка никуда не едет, а гаснет.
    gone: bool,
}

#[derive(Default)]
struct Inner {
    /// Где задачи нарисованы в этом кадре.
    places: HashMap<String, Bounds<Pixels>>,
    flights: Vec<Flight>,
    /// Где плитки в пути стоят сейчас: следующее переключение начинается отсюда.
    ghosts: HashMap<String, Bounds<Pixels>>,
    start: Option<Instant>,
    switching: bool,
    arrived: HashMap<String, Instant>,
    cards: HashMap<String, Card>,
    pane: Option<Pane>,
    shot: u64,
    frame: u64,
}

fn share(start: Instant, now: Instant) -> f32 {
    (now.saturating_duration_since(start).as_secs_f32() / SECTION.as_secs_f32()).min(1.)
}

/// Одно на окно.
#[derive(Clone, Default)]
pub struct Flow(Rc<RefCell<Inner>>);

impl Flow {
    /// Начало кадра. `cards` зовётся только для нового снимка.
    pub fn turn(
        &self,
        pane: Pane,
        shot: u64,
        cards: impl FnOnce() -> HashMap<String, Card>,
        still: bool,
        now: Instant,
    ) {
        let inner = &mut *self.0.borrow_mut();
        inner.frame += 1;
        let before = std::mem::take(&mut inner.places);
        if inner.start.is_some_and(|start| share(start, now) >= 1.) {
            (inner.start, inner.switching) = (None, false);
            inner.flights.clear();
            inner.ghosts.clear();
        }
        inner.arrived.retain(|_, at| share(*at, now) < 1.);
        if inner.pane.replace(pane).is_some_and(|was| was != pane) && !still {
            let mut from = before.clone();
            from.extend(inner.ghosts.drain());
            inner.flights = from
                .into_iter()
                .filter_map(|(id, from)| {
                    let card = inner.cards.get(&id)?.clone();
                    Some(Flight { id, from, card, gone: false })
                })
                .collect();
            (inner.start, inner.switching) = (Some(now), true);
        }
        if shot != inner.shot {
            inner.shot = shot;
            let cards = cards();
            // Первый снимок ничего не «приносит»: окно только открылось.
            if !inner.cards.is_empty() && !still {
                inner
                    .arrived
                    .extend(cards.keys().filter(|id| !inner.cards.contains_key(*id)).map(|id| (id.clone(), now)));
                let left: Vec<Flight> = before
                    .iter()
                    .filter(|(id, _)| !cards.contains_key(*id))
                    .filter_map(|(id, from)| {
                        let card = inner.cards.get(id)?.clone();
                        Some(Flight { id: id.clone(), from: *from, card, gone: true })
                    })
                    .collect();
                if !left.is_empty() && !inner.switching {
                    (inner.flights, inner.start) = (left, Some(now));
                }
            }
            inner.cards = cards;
        }
        if still {
            (inner.start, inner.switching) = (None, false);
            inner.flights.clear();
            inner.ghosts.clear();
            inner.arrived.clear();
        }
    }

    pub fn mark(&self, id: &str, at: Bounds<Pixels>) {
        self.0.borrow_mut().places.insert(id.to_owned(), at);
    }

    /// Где задача нарисована в последнем кадре.
    pub fn spot(&self, id: &str) -> Option<Bounds<Pixels>> {
        self.0.borrow().places.get(id).copied()
    }

    /// Номер кадра: по пропуску видно, что место запомнено давно.
    pub fn frame(&self) -> u64 {
        self.0.borrow().frame
    }

    /// Сколько плиток сейчас в пути.
    pub fn flying(&self) -> usize {
        self.0.borrow().flights.len()
    }

    pub fn moving(&self) -> bool {
        let inner = self.0.borrow();
        inner.start.is_some() || !inner.arrived.is_empty()
    }

    /// Прозрачность открывшегося вида.
    pub fn view_alpha(&self, now: Instant) -> f32 {
        let inner = self.0.borrow();
        inner.start.filter(|_| inner.switching).map_or(1., |start| E.at(share(start, now)))
    }

    /// Прозрачность задачи, что только появилась.
    pub fn alpha(&self, id: &str, now: Instant) -> f32 {
        self.0.borrow().arrived.get(id).map_or(1., |at| E.at(share(*at, now)))
    }

    /// Рисует плитки в пути; зовётся после вида, когда новые места уже известны.
    pub fn paint(&self, c: &Theme, window: &mut Window, cx: &mut App) {
        let now = cx.background_executor().now();
        let inner = &mut *self.0.borrow_mut();
        let Some(start) = inner.start else { return };
        let t = E.at(share(start, now));
        inner.ghosts.clear();
        for flight in &inner.flights {
            let to = inner.places.get(&flight.id).filter(|_| !flight.gone);
            let (at, alpha) = match to {
                Some(to) => {
                    let mix = |a: Pixels, b: Pixels| a + (b - a) * t;
                    let from = flight.from;
                    let at = Bounds::new(
                        point(mix(from.origin.x, to.origin.x), mix(from.origin.y, to.origin.y)),
                        size(mix(from.size.width, to.size.width), mix(from.size.height, to.size.height)),
                    );
                    // Под конец плитка уступает настоящей карточке.
                    (at, 1. - ((t - 0.7) / 0.3).clamp(0., 1.))
                }
                None => (flight.from, 1. - t),
            };
            inner.ghosts.insert(flight.id.clone(), at);
            let (back, ink) = colors(c, flight.card.tone);
            window.paint_quad(fill(at, back.opacity(alpha)).corner_radii(px(7.)));
            let text = flight.card.number.clone();
            let run = TextRun {
                len: text.len(),
                font: window.text_style().font(),
                color: ink.opacity(alpha),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let line = window.text_system().shape_line(text, px(12.), &[run], None);
            let origin = point(at.center().x - line.width / 2., at.center().y - px(8.));
            // Не нарисовался номер — плитка всё равно едет.
            let _ = line.paint(origin, px(16.), gpui::TextAlign::Left, None, window, cx);
        }
    }
}
