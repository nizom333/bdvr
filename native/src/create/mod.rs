//! «Новая задача»: задача, баг, большая работа. Экран ещё не нарисован: его нет в `Room::DRAWN`.
use gpui::prelude::*;
use gpui::{Context, Window, div};

#[derive(Default)]
pub struct Create;

impl Render for Create {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full()
    }
}
