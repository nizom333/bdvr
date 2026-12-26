//! Правая сторона доски: куда готовые задачи идут дальше — ветка эпика, основная и выпуск.
use bdvr::view::{Road, StepName, Unreleased, View};
use gpui::prelude::*;
use gpui::{Div, FontWeight, SharedString, Stateful, div, px};
use jiff::Timestamp;

use super::{order, words};
use crate::parts::{Icon, icon};
use crate::theme::{Theme, radius, size};
use crate::words as say;

const WIDTH: f32 = 212.;

/// Заголовок над доской и над стеком: значок и жирные слова, дальше — приглушённое.
pub fn heading(c: &Theme, glyph: Icon, words: &'static str) -> Div {
    let title = div().font_weight(FontWeight::SEMIBOLD).child(words);
    let head = div().flex().flex_none().items_center().gap(px(7.)).h(px(18.)).px(px(4.)).overflow_hidden();
    head.child(icon(glyph, 14., c.ink)).child(title)
}

fn small(c: &Theme, words: impl Into<SharedString>) -> Div {
    div().text_size(px(size::SMALL)).line_height(px(size::SMALL_LINE)).text_color(c.dim).child(words.into())
}

type Look = (Icon, gpui::Hsla);

fn block(c: &Theme, id: &'static str, (glyph, ink): Look, name: String, sub: Option<String>) -> Stateful<Div> {
    let title = div().flex().items_center().gap(px(7.)).h(px(18.)).font_weight(FontWeight::SEMIBOLD);
    div()
        .id(id)
        .aria_label(SharedString::from(format!("{name} {}", sub.clone().unwrap_or_default()).trim().to_owned()))
        .flex()
        .flex_col()
        .flex_none()
        .rounded(px(radius::BLOCK))
        .bg(c.tile)
        .px(px(11.))
        .py(px(9.))
        .child(title.child(icon(glyph, 14., ink)).child(div().truncate().child(name)))
        .children(sub.map(|sub| small(c, sub).pl(px(21.))))
}

fn chip(c: &Theme, number: &str, done: bool) -> Div {
    let (back, edge, ink) = if done { (c.btn, c.btn, c.btnt) } else { (c.pop, c.dim, c.ink) };
    div()
        .flex()
        .items_center()
        .justify_center()
        .min_w(px(24.))
        .h(px(22.))
        .px(px(3.))
        .rounded(px(5.))
        .border_1()
        .border_color(edge)
        .bg(back)
        .text_color(ink)
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(number.to_owned())
}

/// Название эпика и номера его задач: влитые залиты.
fn done_box(c: &Theme, view: &View) -> Div {
    let name = view.progress.as_ref().and_then(|p| p.title.clone()).unwrap_or_else(|| words::WHOLE.to_owned());
    let count = view.queue.iter().filter(|r| order::landed(r)).count();
    let mut numbers: Vec<_> = view.queue.iter().collect();
    // По номеру, а не по месту в очереди: «10» после «9».
    numbers.sort_by_key(|r| (r.number.parse::<u64>().unwrap_or(u64::MAX), r.number.clone()));
    div()
        .flex()
        .flex_col()
        .gap(px(7.))
        .mt(px(8.))
        .mx(px(-6.))
        .mb(px(3.))
        .px(px(9.))
        .pt(px(8.))
        .pb(px(9.))
        .rounded(px(radius::GROUP))
        .border_1()
        .border_color(c.line)
        .bg(c.pop)
        .child(
            div()
                .flex()
                .justify_between()
                .gap(px(6.))
                .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(name))
                .child(small(c, words::of(count, view.queue.len())).flex_none().text_color(c.ink)),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(2.5))
                .children(numbers.iter().map(|r| chip(c, &r.number, order::landed(r)))),
        )
}

fn stages(c: &Theme, view: &View) -> Vec<Div> {
    let has = |name| view.queue.first().is_some_and(|r| r.steps.iter().any(|s| s.name == name));
    let rows = [(StepName::Review, Icon::Review, words::REVIEW), (StepName::Run, Icon::Final, words::RUN)];
    let row = |(_, glyph, name): (StepName, Icon, &'static str)| {
        let row = div().flex().flex_none().items_center().gap(px(7.)).h(px(31.)).text_color(c.dim);
        row.child(icon(glyph, 14., c.dim)).child(name)
    };
    rows.into_iter().filter(|r| has(r.0)).map(row).collect()
}

fn waiting(c: &Theme, item: &Unreleased, now: Timestamp) -> Div {
    let (glyph, name) = match &item.epic {
        Some(epic) => (Icon::Epic, epic.clone()),
        None => (Icon::Bug, say::bugs(item.bugs)),
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(7.))
        .h(px(27.))
        .px(px(8.))
        .rounded(px(radius::BUTTON_SMALL))
        .border_1()
        .border_color(c.line)
        .bg(c.pop)
        .child(icon(glyph, 14., c.ink))
        .child(div().flex_1().min_w_0().truncate().child(name))
        .child(small(c, words::day(item.since, now)).flex_none())
}

/// Перед этим слиянием очередь остановится.
fn stop(c: &Theme, road: &Road, before: StepName) -> Option<Div> {
    let mark = div().w(px(26.)).h(px(4.)).rounded(px(2.)).bg(c.you);
    // Черта стоит в промежутке между блоками и своего места не занимает.
    road.stops.contains(&before).then(|| div().h(px(0.)).pl(px(12.)).child(mark.relative().top(px(-4.))))
}

pub fn stack(c: &Theme, view: &View, now: Timestamp) -> Div {
    let road = &view.road;
    let next = heading(c, Icon::Epic, words::next_step(road.epic));
    let name = match road.branch {
        Some(_) if road.epic => words::EPIC_BRANCH.to_owned(),
        Some(_) => words::SHARED_BRANCH.to_owned(),
        None => road.base.clone(),
    };
    let glyph = if road.epic { Icon::Epic } else { Icon::Branch };
    let shared = block(c, "stack-branch", (glyph, c.ink), name, road.branch.clone())
        .flex_1()
        .child(done_box(c, view))
        .children(stages(c, view));
    let has_base = view.queue.iter().any(|r| r.steps.iter().any(|s| s.name == StepName::Base));
    let base = (has_base && road.branch.is_some()).then(|| {
        let sub = road.live.as_ref().map(|_| words::WAITS_RELEASE.to_owned());
        let rows = view.unreleased.iter().map(|item| waiting(c, item, now));
        block(c, "stack-base", (Icon::Develop, c.ink), road.base.clone(), sub).when(!view.unreleased.is_empty(), |b| {
            b.pb(px(6.)).child(div().flex().flex_col().gap(px(4.)).mt(px(7.)).mx(px(-6.)).children(rows))
        })
    });
    let release = road.live.as_ref().map(|live| {
        let name = words::release(view.version.as_ref());
        let release = block(c, "stack-release", (Icon::Release, c.ink), name, Some(words::YOU_RELEASE.to_owned()));
        let sub = words::live(view.version.as_ref());
        let main = block(c, "stack-live", (Icon::Main, c.btnt), live.clone(), None)
            .bg(c.btn)
            .text_color(c.btnt)
            .child(small(c, sub).pl(px(21.)).text_color(c.btnt.opacity(0.72)));
        [release, main]
    });
    let column = div().flex().flex_col().flex_none().w(px(WIDTH)).h_full().min_h_0().gap(px(4.));
    let [release, live] = release.map_or([None, None], |[r, l]| [Some(r), Some(l)]);
    column
        .child(next)
        .child(shared)
        .children(stop(c, road, StepName::Base))
        .children(base)
        .children(release)
        .children(stop(c, road, StepName::Live))
        .children(live)
}
