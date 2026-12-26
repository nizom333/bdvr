//! Строка под путём: где задача, что происходит и что дальше. И полоса о кончившемся лимите.
use bdvr::list::Mark;
use bdvr::view::{AskKind, Card, Mode, Row, State, StepName, View};
use gpui::prelude::*;
use gpui::{Div, FontWeight, div, px};

use super::{road, words};
use crate::parts::{Icon, icon, step_icon};
use crate::theme::{Theme, radius, size};

/// Шире этого строка под путём умещается в одну; уже — под неё всегда держат две, иначе середина прыгает от задачи
/// к задаче.
const ONE_LINE: f32 = 800.;

pub(super) fn tall(room: f32) -> f32 {
    if room < ONE_LINE { 2. * size::LINE } else { size::LINE }
}

/// Подписка кончилась и из-за этого стоят агенты: когда обновится.
pub(super) fn limit(view: &View) -> Option<i64> {
    let spent = view.five_hours.as_ref().filter(|l| l.used >= 100)?;
    view.queue.iter().any(|r| r.paused.is_some()).then(|| spent.resets.as_second())
}

/// Что происходит с задачей; `card` — её карточка, если уже прочитана.
fn said(view: &View, row: &Row, card: Option<&Card>) -> String {
    let asks = card.and_then(|c| c.ask.as_ref()).is_some_and(|a| a.answers && a.kind == AskKind::Question);
    let plan = row.mode == Mode::Step
        && row.mark == Mark::Yours
        && row.step == Some(0)
        && !row.asks
        && row.stops.contains(&StepName::Code);
    if row.mine.is_some() {
        words::YOURS.into()
    } else if plan {
        words::PLAN_READY.into()
    } else if asks && view.running && row.mark == Mark::Yours {
        words::ASKED.into()
    } else if let Some(at) = limit(view).filter(|_| row.paused.is_some()) {
        words::limit_line(at)
    } else {
        words::sentence(&row.words)
    }
}

pub(super) fn line(view: &View, row: &Row, card: Option<&Card>, c: Theme, room: f32) -> Div {
    let steps = &row.steps;
    let at = road::current(steps);
    // Ждут «Влить» весь эпик: речь уже не об одной задаче.
    let land = view.land.as_ref().filter(|_| steps.get(at).is_some_and(|s| s.state == State::You));
    let land = land.filter(|_| steps[at].name == StepName::Base);
    let (head, said) = match land {
        Some(land) => {
            let why = if land.sent { Some(words::LAND_SENT.to_owned()) } else { land.why.clone() };
            (
                words::whole_step(view.road.epic, at + 1, steps.len()),
                why.map_or_else(|| words::LAND.into(), |w| words::sentence(w.trim_end_matches('.'))),
            )
        }
        None => (words::task_step(&row.number, at + 1, steps.len()), said(view, row, card)),
    };
    let next = steps.get(at + 1).map(|step| {
        div()
            .flex()
            .items_center()
            .gap_1()
            .text_color(c.dim)
            .child(words::NEXT)
            .child(icon(step_icon(step.name), 13., c.dim))
            .child(words::step(step.name, view.road.live.is_some()))
    });
    let one = room >= ONE_LINE;
    div()
        .flex()
        .when(!one, |d| d.flex_wrap().content_start())
        .gap_x_2()
        .h(px(tall(room)))
        .line_height(px(size::LINE))
        .overflow_hidden()
        .pl(px(2.))
        .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(head))
        .child(div().min_w_0().when(one, |d| d.truncate()).child(said))
        .children(next.map(|next| next.flex_none()))
}

pub(super) fn banner(at: i64, c: Theme) -> Div {
    div()
        .flex()
        .items_center()
        .gap_3()
        .min_h(px(38.))
        .px(px(14.))
        .py_1()
        .rounded(px(radius::CARD))
        .bg(c.tile2)
        .child(icon(Icon::Wait, 15., c.ink))
        .child(div().font_weight(FontWeight::MEDIUM).child(words::limit_over()))
        .child(div().min_w_0().truncate().text_color(c.dim).child(words::limit_goes_on(at)))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn of(screen: &str, id: &str) -> String {
        #[derive(serde::Deserialize)]
        struct Screen {
            view: View,
            cards: BTreeMap<String, Card>,
        }
        let screen: Screen = serde_json::from_str(screen).expect("данные макета");
        let row = screen.view.queue.iter().find(|r| r.id == id).expect("задача");
        said(&screen.view, row, screen.cards.get(id))
    }

    #[test]
    fn the_line_says_why_the_task_stands() {
        let main = include_str!("../../demo/Main.json");
        assert_eq!(of(main, "shop-pay.3"), words::ASKED);
        // Упавшую проверку тоже можно поправить словом, но это не вопрос агента.
        assert_eq!(of(include_str!("../../demo/Stopped.json"), "shop-pay.4"), "Три попытки не помогли.");
        let limit = of(include_str!("../../demo/Limit.json"), "shop-pay.4");
        assert!(limit.starts_with("Пауза до ") && limit.contains("лимит «5 часов»"), "{limit}");
    }
}
