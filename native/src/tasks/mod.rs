//! «Задачи»: все задачи проекта таблицей и досками. Экран ещё не нарисован: его нет в `Room::DRAWN`.
use gpui::prelude::*;
use gpui::{Context, Window, div};

#[derive(Default)]
pub struct Tasks;

impl Render for Tasks {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full()
    }
}
