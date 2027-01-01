//! Неделя по дням: сколько задач сделано и сколько из них звали человека.
use bdvr::digest::Digest;
use bdvr_desk::digest::Night;
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Role, div, px};
use jiff::ToSpan;
use jiff::civil::Date;

use super::{Summary, lead, words};
use crate::parts::named;
use crate::theme::{Theme, radius, size};

/// Семь дней по сегодняшний: сколько влито и скольких из влитого ждали человека.
fn days(digest: &Digest) -> Vec<(Date, usize, usize)> {
    let last = words::date(digest.until);
    let one = |back: i32| {
        let day = last.saturating_sub(back.days());
        let done: Vec<_> = digest.merged.iter().filter(|m| words::date(m.at) == day).collect();
        let called = done.iter().filter(|m| digest.waited.iter().any(|w| w.issue == m.issue)).count();
        (day, done.len(), called)
    };
    (0..7).rev().map(one).collect()
}

impl Summary {
    pub(super) fn week_view(&self, c: Theme, seen: &Night, cx: &mut Context<Self>) -> Div {
        let digest = &seen.digest;
        let all = div().flex().flex_col();
        if digest.merged.is_empty() {
            let head = lead(c, words::EMPTY_WEEK.into(), None);
            return all.child(head).child(self.todo(c, &seen.todo, cx));
        }
        let landed: Vec<_> = digest.landed.iter().map(|w| (w.title.clone(), w.base.clone())).collect();
        let head = words::head(true, digest.merged.len(), &landed);
        let said = words::said_week(digest.since, digest.waited.len());
        let columns = days(digest).into_iter().enumerate().map(|(i, (day, done, called))| {
            let squares = (0..done).map(|at| {
                let color = if at < called { c.you } else { c.blue };
                div().size(px(11.)).rounded(px(3.)).bg(color)
            });
            let pile = div().flex().flex_wrap_reverse().content_start().gap(px(3.)).min_h(px(190.)).p(px(6.));
            let pile = pile.rounded(px(radius::BUTTON)).bg(c.tile).children(squares.collect::<Vec<_>>());
            named(div().id(("digest-day", i)), Role::ListItem, words::day_said(day, done, called))
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(4.))
                .child(div().flex().justify_center().font_weight(FontWeight::SEMIBOLD).child(done.to_string()))
                .child(pile)
                .child(
                    div().flex().justify_center().text_size(px(size::SMALL)).text_color(c.dim).child(words::day(day)),
                )
        });
        let legend = |color, said: &'static str| {
            let square = div().size(px(11.)).rounded(px(3.)).bg(color);
            div().flex().items_center().gap(px(6.)).child(square).child(said)
        };
        let legends = div().flex().gap(px(14.)).pt(px(8.)).text_color(c.dim);
        let legends = legends.child(legend(c.blue, words::BY_ITSELF)).child(legend(c.you, words::CALLED));
        all.child(lead(c, head, Some(said)))
            .child(div().flex().gap(px(6.)).children(columns.collect::<Vec<_>>()))
            .child(legends)
    }
}
