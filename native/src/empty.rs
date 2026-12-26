//! Середина окна, когда очереди нет или в ней пусто: что сделать дальше.
use gpui::prelude::*;
use gpui::{Context, EventEmitter, FontWeight, Window, div, px};

use crate::list::NewTask;
use crate::parts::{Button, Icon, Shared};
use crate::state::Room;
use crate::theme::size;
use crate::words;

pub struct Empty {
    shared: Shared,
}

impl EventEmitter<NewTask> for Empty {}

impl Empty {
    pub fn new(shared: Shared, cx: &mut Context<Self>) -> Self {
        cx.observe(&shared.state, |_, _, cx| cx.notify()).detach();
        Self { shared }
    }
}

impl Render for Empty {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.shared.theme(window);
        let state = self.shared.state.read(cx);
        let epic = state.view().and_then(|v| v.next.iter().find(|n| n.epic));
        let hint = words::empty_hint(epic.map(|e| (e.title.as_str(), e.left)));
        // Пока экрана начала эпика нет, нажимать не на что.
        let startable = state.rooms().contains(&Room::Start);
        let new = Button::new("empty-new", &self.shared, words::NEW_TASK)
            .icon(Icon::Plus)
            .primary()
            .large()
            .on_click(cx.listener(|_, _, _, cx| cx.emit(NewTask)));
        let to = self.shared.state.clone();
        let start = epic.map(|_| {
            Button::new("empty-epic", &self.shared, words::PUT_EPIC)
                .icon(Icon::Epic)
                .large()
                .disabled(!startable)
                .on_click(move |_, _, cx| {
                    to.update(cx, |state, cx| {
                        state.go_to(Room::Start);
                        cx.notify();
                    });
                })
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            // Без этого блок встаёт на точку выше образца.
            .pt(px(2.))
            .text_center()
            .child(
                div()
                    .text_size(px(size::HERO))
                    .line_height(px(size::HERO_LINE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(words::EMPTY),
            )
            .child(div().mt(px(6.)).max_w(px(300.)).text_color(c.dim).line_height(px(size::LINE)).child(hint))
            .child(div().flex().gap(px(8.)).mt(px(18.)).child(new).children(start))
    }
}
