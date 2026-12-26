//! Клавиши окна настроек.
use bdvr::settings::Value;
use gpui::{Context, Focusable, KeyDownEvent, Window};

use super::{Control, Settings};
use crate::commands::{self, Now};

impl Settings {
    pub(crate) fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_all(cx);
        window.remove_window();
    }

    /// Сначала бросает то, что набирают, потом поиск, и только потом закрывает окно.
    fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut rows = self.sections.iter().flat_map(|s| s.groups).flat_map(|g| g.rows);
        let typing = rows.find(|r| self.fields.get(r.key).is_some_and(|f| f.input.focus_handle(cx).is_focused(window)));
        if let Some(row) = typing {
            let now = self.seen(row).map(|now| now.value).filter(|v| *v != Value::Unset);
            let old = match row.control {
                Control::Text(_) => now.map(|v| bdvr::words::shown(&v)).unwrap_or_default(),
                _ => String::new(),
            };
            let changed = self.fields.get(row.key).map(|f| f.input.clone()).filter(|i| i.read(cx).text() != old);
            let naming = self.naming.take().is_some();
            if let Some(input) = &changed {
                input.update(cx, |input, cx| input.set_text(old, cx));
            }
            if naming || changed.is_some() {
                window.focus(&self.focus, cx);
                return cx.notify();
            }
        }
        if self.search.read(cx).text().is_empty() {
            return self.close(window, cx);
        }
        self.clear_search(cx);
    }

    pub(super) fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.shared.motion.keyed(cx);
        let key = &event.keystroke;
        let (command, tab) = (key.modifiers.secondary(cx), key.key == "tab" && !key.modifiers.platform);
        let popups = self.shared.popups.clone();
        if popups.read(cx).is_open() {
            if tab {
                popups.update(cx, |popups, cx| popups.tab(key.modifiers.shift, window, cx));
                cx.stop_propagation();
            } else if let Some(command) = commands::pressed(key, &Now::settings(self, window, cx)) {
                commands::start(command, window, cx);
            }
            return;
        }
        match key.key.as_str() {
            "w" if command => self.close(window, cx),
            "f" if command => window.focus(&self.search.focus_handle(cx), cx),
            "escape" => self.escape(window, cx),
            "tab" if tab && key.modifiers.shift => window.focus_prev(cx),
            "tab" if tab => window.focus_next(cx),
            "up" if !command => self.walk(-1, cx),
            "down" if !command => self.walk(1, cx),
            _ => {
                if let Some(command) = commands::pressed(key, &Now::settings(self, window, cx)) {
                    commands::start(command, window, cx);
                }
                return;
            }
        }
        cx.stop_propagation();
    }
}
