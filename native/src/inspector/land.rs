//! Влитие эпика или группы: задачи с таким номером в очереди нет, есть только то, что прочитать, и «Влить».
use bdvr::view::Land;
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, div, px};

use super::{Inspector, note, words};
use crate::parts::{Button, Icon};
use crate::theme::{Theme, radius, size};

/// Одно согласие на одну остановку.
pub(super) fn land_key(land: &Land) -> String {
    format!("{} {:?} {:?}", land.id, land.since, land.why)
}

impl Inspector {
    pub(super) fn land(&mut self, c: Theme, land: &Land, cx: &mut Context<Self>) -> Div {
        let epic = self.shared.state.read(cx).view().is_some_and(|v| v.road.epic);
        let busy = self.asked.as_ref().filter(|a| a.issue == land.id).map(|a| a.tag.clone());
        let sent = land.sent || self.told.contains(&land_key(land));
        let header = div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .px(px(5.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .h(px(20.))
                    .child(div().flex_1().text_color(c.dim).child(if epic { words::EPIC } else { words::GROUP }))
                    .child(
                        Button::new("hide", &self.shared, "")
                            .icon(Icon::Insp)
                            .name(words::HIDE)
                            .small()
                            .on_click(cx.listener(|this, _, _, cx| this.toggle(cx))),
                    ),
            )
            .child(
                div()
                    .text_size(px(17.))
                    .line_height(px(22.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(land.title.clone()),
            );
        let card = (!sent).then(|| {
            let (read, tip) = self.unread_places(c, busy.as_deref(), &land.id, land.since, cx);
            let name = words::land_into(&land.base).into();
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .p(px(11.))
                .rounded(px(radius::BLOCK))
                .bg(c.you)
                .text_color(c.yout)
                .child(div().font_weight(FontWeight::SEMIBOLD).child(words::stands_before(&land.base)))
                .children(land.why.clone().map(|why| div().text_size(px(size::SMALL)).child(why)))
                .child(read)
                .child(self.land_button(name, tip, busy.as_deref(), land.since, cx))
        });
        let trouble = self.trouble.as_ref().filter(|t| t.0 == land.id).map(|t| note(t.1.clone(), c.youtx));
        div()
            .flex()
            .flex_col()
            .gap(px(11.))
            .p(px(9.))
            .child(header)
            .children(card)
            .children(sent.then(|| note(words::SENT, c.dim)))
            .children(trouble)
    }
}
