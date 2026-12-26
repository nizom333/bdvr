//! Лимит подписки: 5 часов и неделя. Чего нет в снимке, той строки нет.
use bdvr::view::{Limit, View};
use gpui::prelude::*;
use gpui::{Div, FontWeight, div, pattern_slash, px, relative};
use jiff::Timestamp;

use super::words;
use crate::theme::{Theme, radius, size};
use crate::words as say;

const WEEK_HOURS: i64 = 7 * 24;

/// Какая доля окна лимита длиной `hours` прошла к `now`.
pub fn elapsed(limit: &Limit, hours: i64, now: Timestamp) -> f32 {
    let left = (limit.resets.as_second() - now.as_second()) as f32;
    (1. - left / (hours * 3600) as f32).clamp(0., 1.)
}

fn row(label: &'static str, limit: &Limit, pace: Option<f32>, compact: bool, c: &Theme) -> Div {
    let used = limit.used.min(100) as f32 / 100.;
    let fill = div().h_full().w(relative(used)).rounded_full();
    // Кончившийся лимит заштрихован: цвет один и тот же, а видно и без него.
    let fill = if limit.used >= 100 { fill.bg(pattern_slash(c.blue, 3., 2.)) } else { fill.bg(c.blue) };
    let track = div().w_full().h(px(5.)).rounded_full().bg(c.ink.opacity(0.13)).child(fill);
    let mark =
        pace.map(|at| div().absolute().left(relative(at)).top(px(-3.)).w(px(2.)).h(px(11.)).rounded(px(1.)).bg(c.ink));
    let meter = div().relative().flex_1().min_w_0().child(track).children(mark);
    let used = format!("{}%", limit.used);
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .when(!compact, |d| d.h(px(18.)).child(div().flex_none().w(px(52.)).child(label)))
        .when(compact, |d| d.py(px(4.)))
        .child(meter)
        .when(!compact, |d| {
            d.child(div().flex().flex_none().justify_end().min_w(px(34.)).font_weight(FontWeight::SEMIBOLD).child(used))
        })
}

pub(super) fn block(view: &View, now: Timestamp, compact: bool, c: &Theme) -> Option<Div> {
    if view.five_hours.is_none() && view.week.is_none() {
        return None;
    }
    let five = view.five_hours.as_ref().map(|l| row(words::FIVE_HOURS, l, None, compact, c));
    let week = view.week.as_ref().map(|l| row(words::WEEK, l, Some(elapsed(l, WEEK_HOURS, now)), compact, c));
    let resets = view.five_hours.as_ref().filter(|_| !compact).map(|limit| {
        let clock = say::clock(limit.resets.as_second());
        let said = if limit.used >= 100 { words::spent(&clock) } else { words::resets(&clock) };
        div().mt(px(5.)).line_height(px(16.)).text_size(px(size::SMALL)).text_color(c.dim).child(said)
    });
    let head = (!compact).then(|| {
        let head = div().mb(px(1.)).line_height(px(size::SMALL_LINE)).text_size(px(size::SMALL));
        head.font_weight(FontWeight::SEMIBOLD).child(words::LIMIT)
    });
    let block = div().flex_none().m(px(8.)).rounded(px(radius::GROUP)).bg(c.wash);
    let block = if compact { block.px(px(6.)).py(px(8.)) } else { block.px(px(10.)).pt(px(9.)).pb(px(5.)) };
    Some(block.children(head).children(five).children(week).children(resets))
}
