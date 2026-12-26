//! Терминал сессии задачи. Экран ещё не нарисован: его нет в `Room::DRAWN`.
use gpui::prelude::*;
use gpui::{Context, Window, div};

#[derive(Default)]
pub struct Session;

impl Render for Session {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full()
    }
}
