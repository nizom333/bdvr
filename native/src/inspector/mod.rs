//! Карточка выбранной задачи справа.
mod words;

use std::collections::HashMap;

use bdvr::view::State as Step;
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, SharedString, Window, div, px};

use crate::parts::{Part, Scroll, Shared, tone_of};
use crate::theme::{Theme, radius, size};
use crate::words as say;

pub const WIDTH: f32 = size::INSPECTOR;

pub struct Inspector {
    shared: Shared,
    /// Своё место прокрутки у каждой задачи.
    scrolls: HashMap<String, Scroll>,
}

impl Inspector {
    pub fn new(shared: Shared, cx: &mut Context<Self>) -> Self {
        cx.observe(&shared.state, |_, _, cx| cx.notify()).detach();
        Self { shared, scrolls: HashMap::new() }
    }
}

impl Part for Inspector {}

fn head(words: &'static str, c: &Theme) -> Div {
    div().pt_3().pb_1().text_size(px(size::SMALL)).font_weight(FontWeight::SEMIBOLD).text_color(c.dim).child(words)
}

fn fact(name: &'static str, value: String, c: &Theme) -> Div {
    div()
        .flex()
        .justify_between()
        .gap_3()
        .py(px(3.))
        .child(div().flex_none().text_color(c.dim).child(name))
        .child(div().min_w_0().truncate().child(value))
}

impl Render for Inspector {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.shared.theme(window);
        let state = self.shared.state.read(cx);
        let Some(row) = state.row() else { return div() };
        // Пока карточка не прочитана, видно то, что есть в строке; прежняя задача под новым названием не показывается.
        let card = state.card();
        let now = state.now();
        let (back, ink) = c.cube(tone_of(row));
        let steps = row.steps.iter().filter(|s| s.state != Step::Ahead).map(|s| {
            let secs = s.time.secs + s.time.since.map_or(0, |t| now.duration_since(t).as_secs());
            fact(say::step(Some(s.name)), if secs > 0 { say::lasted(secs) } else { String::new() }, &c)
        });
        let ask = card.and_then(|k| k.ask.as_ref()).map(|ask| {
            div()
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .rounded(px(radius::CARD))
                .bg(c.you)
                .text_color(c.yout)
                .child(div().text_size(px(size::TITLE)).font_weight(FontWeight::BOLD).child(ask.title.clone()))
                .when(!ask.details.is_empty(), |d| d.child(ask.details.chars().take(400).collect::<String>()))
                .children(ask.options.iter().map(|o| {
                    div().p_2().rounded(px(radius::BUTTON_SMALL)).bg(c.pop).text_color(c.ink).child(o.clone())
                }))
        });
        let facts = card.map(|k| {
            div().children(k.model.clone().map(|m| fact(words::MODEL, m, &c))).children(
                k.tokens.map(|t| fact(words::TOKENS, words::of(&say::tokens(t.spent), &say::tokens(t.cap)), &c)),
            )
        });
        let files = card.and_then(|k| k.changes.as_ref()).filter(|x| !x.files.is_empty()).map(|x| {
            div().child(head(words::CHANGES, &c)).children(x.files.iter().take(8).map(|f| {
                let name = f.path.rsplit('/').next().unwrap_or(&f.path).to_owned();
                div()
                    .flex()
                    .justify_between()
                    .gap_3()
                    .py(px(3.))
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .child(div().flex_none().text_color(c.dim).child(format!("+{} −{}", f.added, f.removed)))
            }))
        });
        let feed = card.filter(|k| !k.events.is_empty()).map(|k| {
            div().child(head(words::FEED, &c)).children(k.events.iter().map(|e| {
                div()
                    .flex()
                    .gap_2()
                    .py(px(3.))
                    .child(div().flex_none().text_color(c.dim).child(say::clock(e.at.as_second())))
                    .child(div().flex_1().min_w_0().child(e.text.clone()))
            }))
        });
        let number = div()
            .px(px(7.))
            .py(px(2.))
            .rounded(px(radius::BADGE))
            .bg(back)
            .text_color(ink)
            .font_weight(FontWeight::BOLD)
            .child(row.number.clone());
        let body = div()
            .flex()
            .flex_col()
            .gap_1()
            .p_4()
            .pt_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_color(c.dim)
                    .child(number)
                    .child(SharedString::from(row.id.clone())),
            )
            .child(
                div()
                    .text_size(px(size::HEAD))
                    .line_height(px(21.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(row.title.clone()),
            )
            .child(div().text_color(c.dim).child(row.words.clone()))
            .children(ask)
            .child(head(words::PATH, &c))
            .children(steps)
            .children(facts)
            .children(files)
            .children(feed);
        let scroll = self.scrolls.entry(row.id.clone()).or_default();
        div().size_full().flex().flex_col().pt(px(44.)).bg(c.side).child(scroll.area("inspector", &c, body))
    }
}
