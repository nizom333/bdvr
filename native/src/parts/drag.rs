//! Перетаскивание карточки мышью: общее у доски очереди и досок задач.
use gpui::prelude::*;
use gpui::{
    App, Context, DispatchPhase, Entity, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    Window, canvas,
};

use super::slot::Memory;

/// Сдвиг, с которого нажатие — уже перетаскивание, а не щелчок.
const DRAG: f32 = 4.;

pub(crate) struct Drag {
    pub id: String,
    start: Point<Pixels>,
    /// За какое место держат, от угла карточки.
    pub grab: Point<Pixels>,
    pub at: Point<Pixels>,
    pub moving: bool,
}

impl Drag {
    /// `None` — карточку ещё не нарисовали.
    pub fn press(memory: &Memory, id: &str, event: &MouseDownEvent) -> Option<Self> {
        let grab = event.position - memory.borrow().get(id)?.shown;
        Some(Self { id: id.to_owned(), start: event.position, grab, at: event.position, moving: false })
    }

    /// `true` — есть что перерисовать.
    pub fn follow(drag: &mut Option<Self>, event: &MouseMoveEvent) -> bool {
        let Some(held) = drag else { return false };
        // Отпустили за окном: отпускания не пришло.
        if event.pressed_button != Some(MouseButton::Left) {
            *drag = None;
            return true;
        }
        held.at = event.position;
        let far = event.position - held.start;
        held.moving |= f32::from(far.x).hypot(f32::from(far.y)) >= DRAG;
        held.moving
    }
}

/// Движение и отпускание мыши слушаются по всему окну: карточку уводят и за колонку.
pub(crate) fn watch<T: 'static>(
    board: Entity<T>,
    moved: fn(&mut T, &MouseMoveEvent, &mut Context<T>),
    released: fn(&mut T, &mut Context<T>),
) -> impl IntoElement {
    let paint = move |_, (), window: &mut Window, _: &mut App| {
        let held = board.clone();
        window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
            if phase == DispatchPhase::Capture {
                held.update(cx, |board, cx| moved(board, e, cx));
            }
        });
        let held = board.clone();
        window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
            // Раньше щелчка по карточке: он должен знать, что её тащили.
            if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                held.update(cx, released);
            }
        });
    };
    canvas(|_, _, _| (), paint).size_0().absolute()
}

/// Соседи перетаскиваемой расступаются: освобождают место там, куда она встанет.
pub(crate) fn spread(memory: &Memory, ids: &[&str], from: usize, to: usize, step: f32, still: bool, cx: &App) {
    let now = cx.background_executor().now();
    let mut memory = memory.borrow_mut();
    for (index, id) in ids.iter().enumerate() {
        let by = match index {
            i if i > from && i <= to => -step,
            i if i >= to && i < from => step,
            _ => 0.,
        };
        if let Some(seen) = memory.get_mut(*id) {
            seen.aside.aim(by, now, still);
        }
    }
}
