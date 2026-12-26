//! Место «Списка» посередине окна: пока пусто и без переключателя не видно.

mod words;

use gpui::prelude::*;
use gpui::{Context, Window, div};

use crate::parts::{Part, Shared};

pub struct List {
    _shared: Shared,
}

impl List {
    pub fn new(shared: Shared, cx: &mut Context<Self>) -> Self {
        cx.observe(&shared.state, |_, _, cx| cx.notify()).detach();
        Self { _shared: shared }
    }
}

impl Part for List {}

impl Render for List {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full()
    }
}
