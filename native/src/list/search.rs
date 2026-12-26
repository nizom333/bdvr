//! Поиск по списку: поле, которого нет, пока не нажали на лупу или ⌘F.
use bdvr::view::Row;
use gpui::prelude::*;
use gpui::{Context, Div, Entity, FocusHandle, Focusable, KeyDownEvent, Subscription, Window, div, px};

use super::{List, words};
use crate::parts::{Icon, Input, Shared, Typed, icon};
use crate::theme::{Theme, radius};

pub(super) struct Search {
    pub field: Entity<Input>,
    pub open: bool,
    /// Сколько раз просили поиск: по разнице видно новую просьбу.
    asked: u32,
    /// Куда вернуть клавиши, когда поле закроют.
    back: Option<FocusHandle>,
    _typed: Subscription,
}

impl Search {
    pub fn new(shared: &Shared, cx: &mut Context<List>) -> Self {
        let field = cx.new(|cx| Input::new(shared, words::SEARCH, cx).placeholder(words::SEARCH));
        let typed = cx.subscribe(&field, |list: &mut List, _, event: &Typed, cx| match event {
            Typed::Changed => {
                list.top();
                cx.notify();
            }
            Typed::Submit => list.enter(cx),
        });
        Self { field, open: false, asked: 0, back: None, _typed: typed }
    }

    /// Задачи, где набранное есть в номере или названии; закрытое поле не отсеивает ничего.
    pub fn matching(&self, rows: &[Row], cx: &gpui::App) -> Vec<usize> {
        let find = self.field.read(cx).text().trim().to_lowercase();
        let fits = |r: &Row| {
            find.is_empty() || r.number.to_lowercase().contains(&find) || r.title.to_lowercase().contains(&find)
        };
        rows.iter().enumerate().filter(|(_, r)| fits(r)).map(|(i, _)| i).collect()
    }

    pub fn typed(&self, cx: &gpui::App) -> bool {
        !self.field.read(cx).text().trim().is_empty()
    }

    /// Открывает поле и отдаёт ему клавиши, если с прошлого кадра о нём попросили.
    pub fn answer(&mut self, asked: u32, window: &mut Window, cx: &mut Context<List>) {
        if asked == self.asked {
            return;
        }
        (self.asked, self.open) = (asked, true);
        let field = self.field.focus_handle(cx);
        if !field.is_focused(window) {
            self.back = window.focused(cx);
            window.focus(&field, cx);
        }
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<List>) {
        self.open = false;
        self.field.update(cx, |field, cx| field.set_text("", cx));
        if let Some(back) = self.back.take() {
            window.focus(&back, cx);
        }
    }

    pub fn bar(&self, c: &Theme, cx: &mut Context<List>) -> Div {
        // Раньше поля: иначе стрелки достанутся его курсору.
        let keys = cx.listener(|list: &mut List, e: &KeyDownEvent, window, cx| {
            match e.keystroke.key.as_str() {
                "up" => list.walk(-1, cx),
                "down" => list.walk(1, cx),
                "escape" => {
                    list.search.close(window, cx);
                    cx.notify();
                }
                _ => return,
            }
            cx.stop_propagation();
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .max_w(px(320.))
            .mt(px(4.))
            .pl(px(8.))
            .rounded(px(radius::BUTTON))
            .bg(c.tile)
            .capture_key_down(keys)
            .child(icon(Icon::Search, 15., c.dim))
            .child(div().flex_1().min_w_0().child(self.field.clone()))
    }
}
