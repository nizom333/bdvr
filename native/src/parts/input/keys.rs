//! Клавиши и мышь поля.
use gpui::{Context, Keystroke, MouseDownEvent, MouseUpEvent, Pixels, Point, ScrollEvent, Window, point, px};

use super::{Input, Typed, edit};

impl Input {
    /// Край строки на экране, где стоит курсор.
    fn line_edge(&self, end: bool) -> usize {
        let at = self.cursor();
        match &self.laid {
            Some(laid) if laid.text == self.text => {
                let row = laid.row(at);
                if end { row.end } else { row.start }
            }
            _ if end => self.text.len(),
            _ => 0,
        }
    }

    /// Строкой выше или ниже, держась той же ширины.
    fn vertical(&mut self, down: bool, extend: bool, window: &Window, cx: &mut Context<Self>) {
        let at = self.cursor();
        let end = if down { self.text.len() } else { 0 };
        let Some(laid) = self.laid.as_ref().filter(|l| l.text == self.text) else {
            return self.go(end, extend, window, cx);
        };
        let here = laid.position(at);
        let x = self.goal.unwrap_or(here.x);
        let y = if down { here.y + laid.line } else { here.y - laid.line };
        let to = if y < px(0.) || y >= laid.height() { end } else { laid.index(point(x, y)) };
        self.go(to, extend, window, cx);
        self.goal = Some(x);
    }

    pub(super) fn key(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) {
        // Пока буквы составляются, клавиши разбирает система ввода.
        if self.marked.is_some() {
            return;
        }
        let m = key.modifiers;
        let command = m.secondary(cx);
        let word = if cfg!(target_os = "macos") { m.alt } else { m.control };
        let (shift, at) = (m.shift, self.cursor());
        match key.key.as_str() {
            "left" if command => self.go(self.line_edge(false), shift, window, cx),
            "right" if command => self.go(self.line_edge(true), shift, window, cx),
            "left" if word => self.go(edit::word_left(&self.text, at), shift, window, cx),
            "right" if word => self.go(edit::word_right(&self.text, at), shift, window, cx),
            "left" if !shift && !self.sel.is_empty() => self.go(self.sel.start, false, window, cx),
            "right" if !shift && !self.sel.is_empty() => self.go(self.sel.end, false, window, cx),
            "left" => self.go(edit::left(&self.text, at), shift, window, cx),
            "right" => self.go(edit::right(&self.text, at), shift, window, cx),
            "up" if command => self.go(0, shift, window, cx),
            "down" if command => self.go(self.text.len(), shift, window, cx),
            "up" => self.vertical(false, shift, window, cx),
            "down" => self.vertical(true, shift, window, cx),
            "home" => self.go(self.line_edge(false), shift, window, cx),
            "end" => self.go(self.line_edge(true), shift, window, cx),
            "backspace" if command => self.erase(self.line_edge(false), window, cx),
            "backspace" if word => self.erase(edit::word_left(&self.text, at), window, cx),
            "backspace" => self.erase(edit::left(&self.text, at), window, cx),
            "delete" if word => self.erase(edit::word_right(&self.text, at), window, cx),
            "delete" => self.erase(edit::right(&self.text, at), window, cx),
            "enter" if self.rows.is_some() && !command => self.insert("\n", window, cx),
            "enter" => cx.emit(Typed::Submit),
            "a" if command => {
                self.go(0, false, window, cx);
                self.go(self.text.len(), true, window, cx);
            }
            "c" if command => self.copy(cx),
            "x" if command => {
                self.copy(cx);
                if !self.sel.is_empty() {
                    self.replace(self.sel.clone(), "", window, cx);
                }
            }
            "v" if command => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    self.history.moved();
                    self.insert(&text, window, cx);
                    self.history.moved();
                }
            }
            "z" if command => self.back_or_again(shift, window, cx),
            "space" if m.control && m.platform => window.show_character_palette(),
            // `Tab` в тексте не нужен, а остальное — набор букв или клавиши окна.
            "tab" => {}
            _ => return,
        }
        cx.stop_propagation();
    }

    pub(super) fn press(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // Иначе окно заберёт клавиши себе.
        cx.stop_propagation();
        window.focus(&self.focus, cx);
        self.shared.tip.update(cx, |tip, cx| tip.dismiss(cx));
        let Some(at) = self.laid.as_ref().map(|laid| laid.at(e.position)) else { return };
        match e.click_count {
            2 => {
                let word = edit::word_at(&self.text, at);
                self.go(word.start, false, window, cx);
                self.go(word.end, true, window, cx);
            }
            n if n > 2 => {
                self.go(0, false, window, cx);
                self.go(self.text.len(), true, window, cx);
            }
            _ => {
                self.selecting = true;
                self.go(at, e.modifiers.shift, window, cx);
            }
        }
    }

    pub(super) fn drag(&mut self, to: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        if let Some(at) = self.laid.as_ref().map(|laid| laid.at(to))
            && at != self.cursor()
        {
            self.go(at, true, window, cx);
        }
    }

    pub(super) fn release(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.selecting = false;
    }

    pub(super) fn wheel(&mut self, e: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(laid) = self.laid.as_ref().filter(|_| self.rows.is_some()) else { return };
        let most = (laid.height() - laid.bounds.size.height).max(px(0.));
        let to = (self.scroll.y - e.delta.pixel_delta(laid.line).y).clamp(px(0.), most);
        if to != self.scroll.y {
            (self.scroll.y, self.follow) = (to, false);
            cx.stop_propagation();
            cx.notify();
        }
    }
}
