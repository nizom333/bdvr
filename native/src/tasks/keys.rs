//! Клавиши «Задач»: выбор, поиск, а на досках — ещё ходьба по колонкам и перенос.
use gpui::{Context, Keystroke};

use super::Tasks;
use crate::parts::Part;

impl Part for Tasks {
    fn key(&mut self, key: &Keystroke, cx: &mut Context<Self>) {
        let mods = key.modifiers;
        // Меню с клавиатуры и перенос `⌥↑` `⌥↓` — только на досках.
        if self.boards && self.board_key(key, cx) {
            return;
        }
        match key.key.as_str() {
            "up" if !mods.alt => self.walk(-1, mods.shift, cx),
            "down" if !mods.alt => self.walk(1, mods.shift, cx),
            "a" if mods.secondary(cx) => {
                let ids = self.ids(cx);
                self.picked.all(&ids);
                self.picked_anew(cx);
            }
            "f" if mods.secondary(cx) => self.search(cx),
            "escape" => {
                self.find.update(cx, |find, cx| find.set_text("", cx));
                self.picked.collapse();
                self.picked_anew(cx);
            }
            _ => {}
        }
    }
}
