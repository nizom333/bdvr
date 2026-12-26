//! «Дальше»: что очередь возьмёт следом, и переключатель «сама».
use crate::parts::reach;
use bdvr::forest::Target;
use bdvr::view::{Next, View};
use gpui::Role;
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, SharedString, Window, div, px};
use jiff::Timestamp;

use super::{Side, now, words};
use crate::parts::{Icon, Switch, icon};
use crate::state::Room;
use crate::theme::{Theme, size};
use crate::words as say;

fn target(next: &Next) -> Target {
    if next.epic { Target::Epic(next.id.clone()) } else { Target::Group(next.id.clone()) }
}

/// Когда начнётся — только пока очередь возьмёт его сама; иначе сколько там задач.
pub fn when(view: &View, next: &Next, chain: bool, now: Timestamp) -> String {
    let target = target(next);
    if let Some(planned) = view.planned.as_ref().filter(|p| p.target == target) {
        return planned.at.map_or_else(|| words::SOON.into(), |at| words::at(&say::clock(at.as_second())));
    }
    match next.start.filter(|_| chain) {
        Some(start) => words::at(&say::clock(start.on(now).as_second())),
        None => words::tasks_left(next.left),
    }
}

fn item(view: &View, next: &Next, chain: bool, now: Timestamp, c: &Theme) -> Div {
    let glyph = if next.epic { Icon::Epic } else { Icon::Group };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(9.))
        .h(px(28.))
        .px(px(9.))
        .rounded(px(7.))
        .child(icon(glyph, 16., c.dim))
        .child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(next.title.clone()))
        .child(div().flex_none().text_size(px(size::SMALL)).text_color(c.dim).child(when(view, next, chain, now)))
}

impl Side {
    pub(super) fn next(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let c = self.shared.theme(window);
        let state = self.shared.state.read(cx);
        let view = state.view().filter(|v| !v.next.is_empty())?;
        let (chain, now) = (self.asked_chain.unwrap_or(view.chain), state.now());
        let opened = state.starting().target().filter(|_| state.room() == Room::Start);
        let rows: Vec<_> = view
            .next
            .iter()
            .map(|next| {
                let (target, to) = (target(next), self.shared.state.clone());
                let here = opened == Some(&target);
                let row = item(view, next, chain, now, &c).id(SharedString::from(format!("next-{}", next.id)));
                reach(row, Role::Button, next.title.clone(), c.blue.opacity(0.7))
                    .cursor_pointer()
                    .when(here, |d| d.bg(c.hl2))
                    .when(!here, |d| d.hover(|d| d.bg(c.hl)))
                    .on_click(move |_, _, cx| {
                        to.update(cx, |state, cx| {
                            state.start_of(target.clone());
                            cx.notify();
                        })
                    })
            })
            .collect();
        let side = cx.weak_entity();
        let switch = Switch::new("chain", &self.shared, SharedString::from(words::CHAIN_NAME), chain)
            .small()
            .on_change(move |on, _, cx| {
                // Панели уже нет — переключать нечего.
                let _ = side.update(cx, |side, cx| side.chain(on, cx));
            });
        let head = now::head(words::NEXT)
            .gap(px(6.))
            .px(px(9.))
            .text_color(c.dim)
            .font_weight(FontWeight::SEMIBOLD)
            .child(div().flex_1())
            .child(div().font_weight(FontWeight::MEDIUM).child(words::CHAIN))
            .child(switch);
        Some(div().flex().flex_col().mt(px(13.)).child(head).children(rows))
    }
}
