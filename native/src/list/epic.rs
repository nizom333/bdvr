//! Колонка «Эпик целиком»: что будет после задач со всем сразу; туда уходит влитое.
use bdvr::forecast::What;
use bdvr::spans::Stage;
use bdvr::view::{State, Step, StepName, View};
use gpui::prelude::*;
use gpui::{Div, FontWeight, canvas, div, px};
use jiff::Timestamp;

use super::words;
use crate::parts::{Icon, draw, icon, step_icon};
use crate::theme::{Theme, size};
use crate::words as say;

fn when(view: &View, step: &Step, now: Timestamp) -> String {
    let clock = |at: Timestamp| say::clock(at.as_second());
    match step.state {
        State::Now => return words::NOW.into(),
        State::You => return words::YOU.into(),
        State::Done => return step.to.map_or_else(|| words::DONE.into(), |to| words::at(&clock(to))),
        State::Ahead => {}
    }
    let yours = view.road.stops.contains(&step.name);
    if step.name == StepName::Live {
        return if yours { words::YOU_RELEASE.into() } else { String::new() };
    }
    let Some(forecast) = &view.forecast else { return String::new() };
    let stage = |want: Stage| {
        let mut all = forecast.places.iter().flatten();
        all.find(|a| matches!(&a.what, What::Stage(s) if *s == want)).map(|a| a.to)
    };
    let at = match step.name {
        StepName::Base => forecast.end,
        StepName::Review => stage(Stage::Review),
        StepName::Run => stage(Stage::Run),
        _ => None,
    };
    let mut said: Vec<String> = at.map(|at| words::about(&clock(at.on(now)))).into_iter().collect();
    if step.name == StepName::Base && yours {
        said.push(words::YOU_READ.into());
    }
    said.join(", ")
}

fn name(view: &View, step: StepName) -> String {
    match step {
        StepName::Base => view.road.base.clone(),
        StepName::Live => view.road.live.clone().unwrap_or_default(),
        StepName::Run => words::FULL_RUN.into(),
        StepName::Release => {
            let next = view.version.as_ref().and_then(|v| v.next.as_deref());
            let word = say::step(Some(step));
            next.map_or_else(|| word.into(), |next| format!("{word} {next}"))
        }
        _ => say::step(Some(step)).into(),
    }
}

fn item(c: &Theme, view: &View, step: &Step, first: bool, last: bool, compact: bool, now: Timestamp) -> Div {
    let (back, ink) = match step.state {
        State::You => (c.you, c.yout),
        State::Now => (c.btn, c.btnt),
        _ => (c.pop, c.dim),
    };
    let glyph = if step.state == State::Done { Icon::Ok } else { step_icon(step.name) };
    let tile = div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(size::STEP))
        .rounded(px(7.))
        .bg(back)
        .shadow(c.shs())
        .child(icon(glyph, 14., ink));
    // Пунктир от значка к значку.
    let left = if compact { 20. } else { 21. };
    let dim = c.dim.opacity(0.6);
    let rail = canvas(
        |_, _, _| {},
        move |area, (), window, _| {
            let (x, y) = (f32::from(area.origin.x) + left, f32::from(area.origin.y));
            if !first {
                draw::line(window, &[(x, y - 3.), (x, y + 24.)], 2., dim, Some([2., 2.]));
            }
            if !last {
                draw::line(window, &[(x, y + 47.), (x, y + f32::from(area.size.height))], 2., dim, Some([2., 2.]));
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full();
    let stop = view.road.stops.contains(&step.name).then(|| {
        div()
            .absolute()
            .top(px(2.))
            .left(px(if compact { 7. } else { 8. }))
            .w(px(26.))
            .h(px(4.))
            .rounded(px(2.))
            .bg(c.you)
    });
    let said = div()
        .min_w_0()
        .flex()
        .flex_col()
        .child(div().truncate().font_weight(FontWeight::SEMIBOLD).line_height(px(16.)).child(name(view, step.name)))
        .child(
            div()
                .text_size(px(size::SMALL))
                .line_height(px(size::SMALL_LINE))
                .text_color(if step.state == State::You { c.youtx } else { c.dim })
                .child(when(view, step, now)),
        );
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(9.))
        .h(px(71.))
        .px(px(9.))
        .when(compact, |d| d.justify_center().px_0())
        .rounded(px(4.))
        .bg(c.tile)
        .child(rail)
        .child(tile)
        .when(!compact, |d| d.child(said))
        .children(stop)
}

/// Нет шагов после задач — нет и колонки.
/// `fill` — плитки делят всю высоту строк рядом, а не стоят своим ростом.
pub(crate) fn column(
    c: &Theme,
    view: &View,
    compact: bool,
    fill: bool,
    now: Timestamp,
) -> Option<impl IntoElement + use<>> {
    let steps = view.queue.first()?.steps.get(4..).filter(|s| !s.is_empty())?;
    let head = if view.road.epic { words::WHOLE } else { words::ALL };
    let items = steps.iter().enumerate().map(move |(i, step)| {
        item(c, view, step, i == 0, i + 1 == steps.len(), compact, now).when(fill, |d| d.flex_1())
    });
    Some(
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(if compact { 40. } else { 166. }))
            .child(
                div()
                    .h(px(18.))
                    .mt(px(6.))
                    .mb(px(4.))
                    .pl(px(12.))
                    .truncate()
                    .text_size(px(size::SMALL))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(c.dim)
                    .when(compact, |d| d.invisible())
                    .child(head),
            )
            .child(
                div()
                    .id("epic-steps")
                    .flex()
                    .flex_col()
                    .when(fill, |d| d.flex_1())
                    .min_h_0()
                    .gap(px(3.))
                    .overflow_y_scroll()
                    .children(items),
            ),
    )
}
