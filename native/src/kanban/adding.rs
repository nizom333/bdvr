//! «+ Задача» под ждущими: кнопка, а после нажатия — строка для названия.
use crate::parts::reach;
use bdvr_desk::act::Act;
use gpui::Role;
use gpui::prelude::*;
use gpui::{Context, Div, Focusable, FontWeight, KeyDownEvent, Window, div, px};

use super::{Kanban, words};
use crate::parts::{Icon, icon};
use crate::state::State;
use crate::theme::Theme;

impl Kanban {
    pub(super) fn add(&mut self, cx: &mut Context<Self>) {
        let title = self.title.read(cx).text().trim().to_owned();
        let project = self.shared.state.read(cx).place().map(|p| p.project.clone());
        // Пока прежняя запись без ответа, второй `Enter` не заводит вторую задачу.
        if title.is_empty() || self.adding.waits(project.as_ref()) {
            return;
        }
        let Some(project) = project else { return };
        let (board, act) = (cx.entity(), Act::New { title: title.clone() });
        let sent = self.adding.next(project.clone(), title);
        let heard = move |written, cx: &mut Context<State>| {
            board.update(cx, |board, cx| {
                // Не записано — набранное остаётся.
                if board.adding.answered(&sent, written, board.title.read(cx).text()) {
                    board.stop_writing(cx);
                }
            });
        };
        // Под пущенным временем не уходит: название остаётся в поле, ждать нечего.
        let went = self.shared.state.update(cx, |state, cx| {
            state.perform_heard(act, cx, heard, |state, refusal, cx| state.refuse(refusal, cx))
        });
        if went {
            self.adding.went(project);
        }
    }

    pub(super) fn stop_writing(&mut self, cx: &mut Context<Self>) {
        self.title.update(cx, |title, cx| title.set_text("", cx));
        self.writing = false;
        cx.notify();
    }

    /// «+ Задача» под ждущими, после нажатия — строка для названия.
    pub(super) fn new_task(&mut self, c: &Theme, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let field = self.title.focus_handle(cx);
        if self.writing {
            if std::mem::take(&mut self.grab_focus) {
                self.back = window.focused(cx);
                window.focus(&field, cx);
            } else if !field.is_focused(window) && self.title.read(cx).text().trim().is_empty() {
                (self.writing, self.back) = (false, None);
            }
        } else if let Some(back) = self.back.take()
            && field.is_focused(window)
        {
            window.focus(&back, cx);
        }
        let slot = div().flex().flex_col().flex_none();
        if self.writing {
            let escape = cx.listener(|board, e: &KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" {
                    board.stop_writing(cx);
                    cx.stop_propagation();
                }
            });
            return slot.child(div().on_key_down(escape).child(self.title.clone()));
        }
        let button = reach(div().id("kanban-add"), Role::Button, words::NEW_TASK, c.blue.opacity(0.7))
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(10.))
            .h(px(32.))
            .rounded(px(9.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(c.dim)
            .cursor_pointer()
            .hover(|s| s.bg(c.hl))
            .child(icon(Icon::Plus, 14., c.dim))
            .child(words::ADD)
            .on_click(cx.listener(|board, _, _, cx| {
                (board.writing, board.grab_focus) = (true, true);
                cx.notify();
            }));
        slot.child(button)
    }
}
