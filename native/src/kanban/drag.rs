//! Перетаскивание ждущих мышью: за указателем идёт карточка, соседи расступаются.
use bdvr::view::Row;
use gpui::prelude::*;
use gpui::{Context, MouseDownEvent, MouseMoveEvent};

use super::{Kanban, order};
use crate::parts::drag::{self, Drag};

impl Kanban {
    pub(super) fn press(&mut self, id: &str, event: &MouseDownEvent) {
        self.dragged = false;
        if let Some(drag) = Drag::press(&self.memory, id, event) {
            self.drag = Some(drag);
        }
    }

    fn pointer(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if Drag::follow(&mut self.drag, event) {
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

    fn release(&mut self, cx: &mut Context<Self>) {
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

    pub(super) fn watch(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        drag::watch(cx.entity(), Self::pointer, Self::release)
    }
}
