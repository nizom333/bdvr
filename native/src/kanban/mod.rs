//! Место доски «Канбан» посередине окна: пока пусто и без переключателя не видно.

mod words;

use gpui::prelude::*;
use gpui::{Context, Window, div};

use crate::parts::{Part, Shared};

pub struct Kanban {
    _shared: Shared,
}

impl Kanban {
    pub fn new(shared: Shared, cx: &mut Context<Self>) -> Self {
        cx.observe(&shared.state, |_, _, cx| cx.notify()).detach();
        Self { _shared: shared }
    }
}

impl Part for Kanban {}

impl Render for Kanban {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full()
    }
}
