//! Предложения ослабить или усилить правило: принять или отклонить одной кнопкой.
use bdvr::advice::{Advice, Turn};
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Role, div, px};

use super::{Auto, words};
use crate::parts::{Button, Icon, icon, named};
use crate::theme::Theme;

fn kind_name(name: &str) -> &str {
    let known = bdvr::kinds::Kind::ALL.into_iter().find(|kind| kind.key() == name);
    known.map_or(name, |kind| words::kind(kind).0)
}

fn yes(one: &Advice) -> &'static str {
    match one.turn {
        Turn::Loosen => words::LET_GO,
        Turn::Tighten if one.to.code && !one.from.code => words::SHOW_PLAN,
        Turn::Tighten => words::HOLD_MERGE,
    }
}

impl Auto {
    fn take(&mut self, i: usize, cx: &mut Context<Self>) {
        let (Some(seen), Some(one)) = (&self.seen, self.advice.get(i)) else { return };
        let next = one.apply(&seen.chosen);
        let title = words::undo_advice(kind_name(&one.subject.name), yes(one));
        self.put(title, Some(next), false, cx);
    }

    fn decline(&mut self, i: usize, cx: &mut Context<Self>) {
        if i >= self.advice.len() {
            return;
        }
        let one = self.advice.remove(i);
        self.write(
            cx,
            move |source| source.keep(&one),
            |this, done, cx| match done {
                Ok(kept) => {
                    if let Some(log) = &mut this.log {
                        log.kept = kept;
                    }
                    this.recount(cx);
                }
                Err(why) => this.error = Some(why),
            },
        );
    }

    pub(super) fn suggestions(&self, c: Theme, cx: &mut Context<Self>) -> Option<Div> {
        let cards = self.advice.iter().enumerate().map(|(i, one)| {
            let (glyph, head) = match one.turn {
                Turn::Loosen => (Icon::Auto, words::CAN_LET_GO),
                Turn::Tighten => (Icon::Code, words::CALL_EARLIER),
            };
            let name = kind_name(&one.subject.name);
            let why = bdvr::words::advice(one);
            let head = div().flex().items_center().gap(px(8.)).child(icon(glyph, 16., c.ink)).child(head);
            let head = head.text_size(px(14.)).font_weight(FontWeight::SEMIBOLD);
            let take = Button::new(("auto-take", i), &self.shared, yes(one)).primary();
            let take = take.name(format!("{}: {name}", yes(one)));
            let take = take.on_click(cx.listener(move |this, _, _, cx| this.take(i, cx)));
            let keep = Button::new(("auto-decline", i), &self.shared, words::AS_IS);
            let keep = keep.name(format!("{}: {name}", words::AS_IS)).back(gpui::transparent_black());
            let keep = keep.on_click(cx.listener(move |this, _, _, cx| this.decline(i, cx)));
            let text = named(div().id(("auto-advice", i)), Role::Label, why.clone()).pt(px(3.)).pb(px(11.));
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(320.))
                .px(px(15.))
                .py(px(13.))
                .rounded(px(12.))
                .bg(c.yousoft)
                .child(head)
                .child(text.child(why))
                .child(div().flex().flex_wrap().gap(px(6.)).mt_auto().child(take).child(keep))
        });
        let cards: Vec<Div> = cards.collect();
        (!cards.is_empty()).then(|| div().flex().flex_wrap().gap(px(10.)).pb(px(20.)).children(cards))
    }
}
