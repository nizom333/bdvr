//! Что на экране «Задач»: шапка, таблица или доски и колонка справа.
use gpui::prelude::*;
use gpui::{Context, Window, div, px};

use super::Tasks;

impl Render for Tasks {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(field) = self.grab.take() {
            self.back = window.focused(cx).filter(|f| *f != field).or(self.back.take());
            window.focus(&field, cx);
        }
        if std::mem::take(&mut self.menu_asked) {
            let tasks = cx.entity();
            window.defer(cx, move |window, cx| tasks.update(cx, |tasks, cx| tasks.menu_here(window, cx)));
        }
        let c = self.shared.theme(window);
        let many = self.picked.chosen.len() > 1;
        let right = (self.column > 0.).then(|| match many {
            true => self.column_panel(c, cx),
            false => self.fixes_panel(c, cx),
        });
        let bar = (many && self.column == 0.).then(|| self.bar(c, cx));
        let main = div().flex().flex_col().flex_1().min_w_0().h_full().child(self.header(c, cx));
        let main = match self.boards {
            true => main.child(self.boards_area(c, window, cx)),
            false => main.child(self.names(c, window)).child(self.write_row(c, cx)).child(self.table(c, window, cx)),
        };
        div().size_full().flex().child(main.children(bar)).children(right.map(|right| right.w(px(self.column))))
    }
}
