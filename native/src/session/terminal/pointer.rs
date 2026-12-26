//! Мышь над терминалом: выделение, колесо и то, что рисуется поверх знаков.
use super::*;

impl Terminal {
    fn cell_at(&self, at: Point<Pixels>) -> Cell {
        let y = f32::from(at.y);
        let row = self.tops.iter().rposition(|&top| top <= y).unwrap_or(0);
        let col = (f32::from(at.x - self.area.origin.x) / self.cell.max(1.)).max(0.) as usize;
        (row, col.min(self.cols.saturating_sub(1)))
    }

    pub(super) fn press(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        // Корень окна забрал бы клавиши себе.
        cx.stop_propagation();
        let at = self.cell_at(event.position);
        match self.anchor.filter(|_| event.modifiers.shift) {
            Some(anchor) => self.selected = Some((anchor, at)),
            None => (self.anchor, self.selected) = (Some(at), None),
        }
        cx.notify();
    }

    pub(super) fn drag(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(anchor) = self.anchor.filter(|_| event.pressed_button == Some(MouseButton::Left)) else { return };
        let at = self.cell_at(event.position);
        if at != anchor || self.selected.is_some() {
            self.selected = Some((anchor, at));
            cx.notify();
        }
    }

    pub(super) fn wheeled(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.wheel += f32::from(event.delta.pixel_delta(px(cells::HIGH)).y) / cells::HIGH;
        let steps = self.wheel.trunc();
        self.wheel -= steps;
        cx.stop_propagation();
        if steps != 0. {
            let steps = steps.clamp(-127., 127.) as i8;
            self.input(Input::Wheel { steps, row: 0, col: 0 }, cx);
        }
    }

    /// Курсор и выделенное поверх знаков строки.
    pub(super) fn marks(&self, row: usize, at: Bounds<Pixels>, window: &mut Window) {
        let ink = |opacity: f32| gpui::Hsla::from(rgb(tty::TEXT)).opacity(opacity);
        let x = |col: usize| at.origin.x + px(col as f32 * self.cell);
        if let Some((_, col)) = self.cursor.filter(|c| usize::from(c.0) == row) {
            let block = Bounds::new(point(x(col.into()), at.origin.y + px(2.)), size(px(self.cell), px(15.)));
            window.paint_quad(fill(block, ink(tty::CURSOR)));
        }
        let Some((from, to)) = self.selected.map(select::ordered) else { return };
        if (from.0..=to.0).contains(&row) {
            let first = if row == from.0 { from.1 } else { 0 };
            let past = if row == to.0 { to.1 + 1 } else { self.cols };
            let wide = px(past.saturating_sub(first) as f32 * self.cell);
            window.paint_quad(fill(
                Bounds::new(point(x(first), at.origin.y), size(wide, at.size.height)),
                ink(tty::SELECTED),
            ));
        }
    }
}
