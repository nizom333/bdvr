//! Начало эпика или группы с прогнозом. Экран ещё не нарисован: его нет в `Room::DRAWN`.
use gpui::prelude::*;
use gpui::{Context, Window, div};

#[derive(Default)]
pub struct Start;

impl Render for Start {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full()
    }
}
