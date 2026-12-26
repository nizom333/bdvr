//! Перетаскивание ждущих мышью: за указателем идёт карточка, соседи расступаются.
use bdvr::view::Row;
use gpui::prelude::*;
use gpui::{
    App, Context, DispatchPhase, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Window,
    canvas,
};

use super::{Kanban, order};

/// Сдвиг, с которого нажатие — уже перетаскивание, а не щелчок.
const DRAG: f32 = 4.;

pub(super) struct Drag {
    pub id: String,
    start: Point<Pixels>,
    /// За какое место держат, от верха карточки.
    pub grab: Pixels,
    pub at: Point<Pixels>,
    pub moving: bool,
}

impl Kanban {
    pub(super) fn press(&mut self, id: &str, event: &MouseDownEvent) {
        self.dragged = false;
        let memory = self.memory.borrow();
        let Some(seen) = memory.get(id) else { return };
        let grab = event.position.y - seen.shown.y;
        self.drag = Some(Drag { id: id.to_owned(), start: event.position, grab, at: event.position, moving: false });
    }

    pub(super) fn pointer(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(drag) = &mut self.drag else { return };
        // Отпустили за окном: отпускания не пришло.
        if event.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
            return cx.notify();
        }
        drag.at = event.position;
        let far = event.position - drag.start;
        drag.moving |= f32::from(far.x).hypot(f32::from(far.y)) >= DRAG;
        if drag.moving {
            self.outrun = None;
            cx.notify();
        }
    }

    /// Куда встанет перетаскиваемая: после всех, чья середина выше указателя.
    pub(super) fn target(&self, waiting: &[&Row]) -> Option<(usize, usize)> {
        let drag = self.drag.as_ref().filter(|d| d.moving)?;
        let from = waiting.iter().position(|r| r.id == drag.id)?;
        let memory = self.memory.borrow();
        let above = |r: &&&Row| r.id != drag.id && memory.get(&r.id).is_some_and(|s| s.home.center().y < drag.at.y);
        Some((from, waiting.iter().filter(above).count()))
    }

    pub(super) fn release(&mut self, cx: &mut Context<Self>) {
        let state = self.shared.state.read(cx);
        let to = state.view().and_then(|view| self.target(&order::columns(&view.queue, state.order())[0]));
        let Some(drag) = self.drag.take().filter(|d| d.moving) else { return };
        self.dragged = true;
        // Не переставится — доедет обратно с того места, где отпустили.
        if let Some(seen) = self.memory.borrow_mut().get_mut(&drag.id) {
            seen.forget();
        }
        if let Some((_, to)) = to {
            self.place(&drag.id, to, cx);
        }
        cx.notify();
    }

    /// Движение и отпускание мыши слушаются по всему окну: карточку уводят и за колонку.
    pub(super) fn watch(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let board = cx.entity();
        let paint = move |_, (), window: &mut Window, _: &mut App| {
            let moved = board.clone();
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    moved.update(cx, |board, cx| board.pointer(e, cx));
                }
            });
            let released = board.clone();
            window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                // Раньше щелчка по карточке: он должен знать, что её тащили.
                if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                    released.update(cx, |board, cx| board.release(cx));
                }
            });
        };
        canvas(|_, _, _| (), paint).size_0().absolute()
    }

    /// Соседи перетаскиваемой расступаются: освобождают место там, куда она встанет.
    pub(super) fn spread(&self, waiting: &[&Row], from: usize, to: usize, step: f32, still: bool, cx: &App) {
        let now = cx.background_executor().now();
        let mut memory = self.memory.borrow_mut();
        for (index, row) in waiting.iter().enumerate() {
            let by = match index {
                i if i > from && i <= to => -step,
                i if i >= to && i < from => step,
                _ => 0.,
            };
            if let Some(seen) = memory.get_mut(&row.id) {
                seen.aside.aim(by, now, still);
            }
        }
    }
}
