//! Влитие эпика или группы: задачи с таким номером в очереди нет, есть только то, что прочитать, и «Влить».
use bdvr::digest::Rule;
use bdvr::view::{Land, StepName};
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, div, px};

use super::{Inspector, ask::heading, ask::title, held::ready, note, words};
use crate::parts::{Button, Icon, icon, step_icon};
use crate::theme::{Theme, radius};

/// Одно согласие на одну остановку.
pub(super) fn land_key(land: &Land) -> String {
    format!("{} {:?} {:?}", land.id, land.since, land.why)
}

impl Inspector {
    pub(super) fn land(&mut self, c: Theme, land: &Land, cx: &mut Context<Self>) -> Div {
        let epic = self.shared.state.read(cx).view().is_some_and(|v| v.road.epic);
        let busy = self.busy(&land.id);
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
                    .child(icon(if epic { Icon::Epic } else { Icon::Group }, 14., c.dim))
                    .child(div().flex_1().text_color(c.dim).child(if epic { words::EPIC } else { words::GROUP }))
                    .child(
                        Button::new("hide", &self.shared, "")
                            .icon(Icon::Insp)
                            .name(words::HIDE)
                            .small()
                            .on_click(cx.listener(|this, _, _, cx| this.toggle(cx))),
                    ),
            )
            .child(title(land.title.clone()));
        let card = (!sent).then(|| self.land_card(c, land, busy.as_deref(), cx));
        let trouble = self.trouble(&land.id).map(|why| note(why, c.youtx));
        div()
            .flex()
            .flex_col()
            .gap(px(11.))
            .p(px(9.))
            .child(header)
            .children(card)
            .children(sent.then(|| note(words::SENT, c.dim)))
            .children(trouble)
            .child(self.ahead(c, cx))
    }

    fn land_card(&mut self, c: Theme, land: &Land, busy: Option<&str>, cx: &mut Context<Self>) -> Div {
        let found = self.found(&land.id, land.since, cx);
        let waits = land.since.map(|since| {
            let now = self.shared.state.read(cx).now();
            words::waits(now.duration_since(since).as_secs())
        });
        let why = land.why.clone().unwrap_or_else(|| words::PASSED.to_owned());
        let rule = if land.rule == Rule::Ask { words::RULE_ASK } else { words::RULE_READS };
        let places = self.places(c, &found, cx);
        let field = self.answer_field(c, busy, &land_key(land), words::REMARK, cx);
        let name = words::land_into(&land.base).into();
        let buttons = self.buttons(c, name, ready(&found), busy, land.since, cx);
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(11.))
            .rounded(px(radius::BLOCK))
            .bg(c.you)
            .text_color(c.yout)
            .child(
                div()
                    .child(heading(&c, Icon::Branch, words::stands_before(&land.base), waits))
                    .child(title(words::land_ask(&land.title, &land.base)).mt(px(8.)))
                    .child(div().child(why)),
            )
            .child(places)
            .child(field)
            .child(buttons)
            .child(self.rule(c, &land.id, rule, cx))
    }

    /// Что у эпика позади и что после «Влить».
    fn ahead(&self, c: Theme, cx: &mut Context<Self>) -> Div {
        let live = self.shared.state.read(cx).view().is_some_and(|v| v.road.live.is_some());
        let mut steps = vec![StepName::Merge, StepName::Run, StepName::Base];
        if live {
            steps.extend([StepName::Release, StepName::Live]);
        }
        let now = steps.iter().position(|s| *s == StepName::Base).unwrap_or(0);
        let last = steps.len() - 1;
        let rows = steps.into_iter().enumerate().map(|(i, step)| {
            let (back, ink) = match i.cmp(&now) {
                std::cmp::Ordering::Less => (c.btn, c.btnt),
                std::cmp::Ordering::Equal => (c.you, c.yout),
                std::cmp::Ordering::Greater => (c.pop, c.dim),
            };
            let tile = div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(22.))
                .rounded(px(6.5))
                .bg(back)
                .child(icon(step_icon(step), 12., ink));
            // Пройденное связано чертой с тем, где стоим.
            let line = div().absolute().left(px(10.)).top(px(26.)).w(px(2.)).h(px(9.)).bg(c.btn);
            let who = if i == now { words::WHO_YOU } else { words::WHO_PROGRAM };
            div()
                .relative()
                .flex()
                .items_center()
                .gap(px(9.))
                .h(px(31.))
                .child(tile)
                .children((i < now && i < last).then_some(line))
                .child(
                    div()
                        .flex_1()
                        .when(i == now, |d| d.font_weight(FontWeight::SEMIBOLD))
                        .child(words::after(step, live)),
                )
                .child(div().flex_none().text_color(c.dim).child(who))
        });
        div().flex().flex_col().px(px(4.)).children(rows)
    }
}
