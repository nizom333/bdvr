//! План до кода: пункты, поправка и «Писать код».
use bdvr::view::{Ask, Card, Mode};
use bdvr_desk::act::{Act, Way};
use gpui::prelude::*;
use gpui::{Context, Div, div, px};

use super::ask::{heading, link, title};
use super::{Inspector, Seen, white, words};
use crate::parts::{Button, Icon};
use crate::theme::size;

/// Пункты плана без своей нумерации.
fn plan(details: &str) -> impl Iterator<Item = &str> {
    details.lines().map(str::trim).filter(|l| !l.is_empty()).map(|line| {
        let rest = line.trim_start_matches(|c: char| c.is_ascii_digit());
        match rest.strip_prefix(['.', ')']) {
            Some(text) if rest.len() < line.len() => text.trim_start(),
            _ => line,
        }
    })
}

impl Inspector {
    pub(super) fn plan(&mut self, seen: &Seen, card: &Card, ask: &Ask, cx: &mut Context<Self>) -> Div {
        let c = seen.c;
        let key = super::key_of(&card.id, ask);
        let list = plan(&ask.details).enumerate().map(|(i, step)| {
            div()
                .flex()
                .gap(px(8.))
                .child(div().flex_none().text_color(c.dim).child(format!("{}.", i + 1)))
                .child(div().flex_1().min_w_0().child(step.to_owned()))
        });
        let mut body = div()
            .child(heading(&c, Icon::Doc, words::PLAN_HEAD, Self::waits(seen, card)))
            .child(title(words::PLAN_TITLE))
            .child(div().child(words::PLAN_ABOUT))
            .child(white(&c).flex().flex_col().gap(px(6.)).px(px(12.)).py(px(10.)).children(list));
        if ask.answers {
            body = body.child(self.answer_field(c, seen.busy.as_deref(), &key, words::PLAN_CHANGE, cx));
        }
        if ask.retry
            && let Some(since) = ask.since
        {
            body = body.child(
                Button::new("go", &self.shared, words::PLAN_GO)
                    .primary()
                    .large()
                    .busy(seen.busy.as_deref() == Some("go"))
                    .disabled(seen.busy.is_some())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.tell("go", true, |issue| Act::Retry { issue, since }, cx);
                    })),
            );
        }
        let never = link("never", words::PLAN_NEVER, &c).on_click(cx.listener(|this, _, _, cx| {
            this.tell("never", false, |issue| Act::Mode { issues: vec![issue], mode: Way::Auto }, cx);
        }));
        let mine = card.mode != Mode::Mine;
        body.children(mine.then(|| div().flex().justify_center().text_size(px(size::SMALL)).child(never)))
    }
}
