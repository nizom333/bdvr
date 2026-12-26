//! «Звать меня»: у каждого варианта свой прогноз при выбранном числе задач сразу.
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, SharedString, div, px};

use super::{Start, words};
use crate::state::Call;
use crate::theme::{Theme, radius};
use crate::words as say;

const LEVELS: [Call; 3] = [Call::Trouble, Call::Important, Call::Always];

/// Что написано на карточке: имя, конец, сколько раз позовут и куда вольётся.
pub struct Card {
    pub name: &'static str,
    bars: usize,
    pub end: String,
    pub calls: String,
    into: String,
    pub chosen: bool,
    level: Call,
}

impl Start {
    pub fn cards(&self, cx: &gpui::App) -> Vec<Card> {
        let state = self.shared.state.read(cx);
        let now = state.now();
        let starting = state.starting();
        let Some(start) = starting.start() else { return Vec::new() };
        LEVELS
            .into_iter()
            .zip(words::CARDS)
            .map(|(level, (name, bars))| {
                let forecast = starting.forecast(level);
                let calls = match forecast {
                    None => String::new(),
                    Some(f) if f.person.is_empty() => words::NEVER.into(),
                    Some(f) => words::calls(f.person.len()),
                };
                let end = forecast.and_then(|f| f.end);
                let end = end.map_or_else(|| "—".into(), |end| say::clock(end.on(now).as_second()));
                let into = words::into(&start.view.road.base);
                Card { name, bars, end, calls, into, chosen: starting.level() == level, level }
            })
            .collect()
    }

    pub(super) fn calls(&self, c: &Theme, cx: &mut Context<Self>) -> Div {
        let parallel = self.shared.state.read(cx).starting().parallel();
        let cards = self.cards(cx).into_iter().enumerate().map(|(i, card)| {
            let (back, ink, dim) = match card.chosen {
                true => (c.btn, c.btnt, c.btnt),
                false => (c.tile, c.ink, c.ink),
            };
            let bar = |wide: f32, high: f32, color| div().w(px(wide)).h(px(high)).rounded(px(radius::BAR)).bg(color);
            let bars = match card.bars {
                0 => vec![bar(9., 2., c.faint)],
                n => (0..n).map(|_| bar(3., 11., c.you)).collect(),
            };
            let line = |left: gpui::AnyElement, right: gpui::AnyElement| {
                div().flex().items_center().justify_between().gap(px(8.)).child(left).child(right)
            };
            let name = div()
                .flex()
                .items_center()
                .gap(px(6.))
                .min_w_0()
                .font_weight(FontWeight::SEMIBOLD)
                .child(div().min_w_0().truncate().child(card.name))
                .child(div().flex().flex_none().gap(px(2.)).children(bars));
            let end = div().flex_none().font_weight(FontWeight::SEMIBOLD).child(card.end.clone());
            let state = self.shared.state.clone();
            let level = card.level;
            div()
                .id(("card", i))
                .aria_label(SharedString::from(format!("{}, {}, {}", card.name, card.calls, card.end)))
                .flex()
                .flex_col()
                .justify_center()
                .flex_1()
                .min_w_0()
                .gap(px(1.))
                .h(px(75.))
                .px(px(14.))
                .rounded(px(4.))
                .when(i == 0, |d| d.rounded_l(px(12.)))
                .when(i == 2, |d| d.rounded_r(px(12.)))
                .bg(back)
                .text_color(ink)
                .when(!card.chosen, |d| d.hover(|d| d.bg(c.tile.blend(c.hl))))
                .child(line(name.into_any_element(), end.into_any_element()))
                .child(line(
                    div().truncate().text_color(dim).child(card.calls).into_any_element(),
                    div().flex_none().text_color(dim).child(card.into).into_any_element(),
                ))
                .on_click(move |_, _, cx| {
                    state.update(cx, |state, cx| {
                        state.choose(parallel, level);
                        cx.notify();
                    })
                })
        });
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(div().w(px(80.)).flex_none().font_weight(FontWeight::SEMIBOLD).child(words::CALL_ME))
            .child(div().flex().flex_1().min_w_0().gap(px(3.)).children(cards))
    }
}
