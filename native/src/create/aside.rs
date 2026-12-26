//! Правая колонка: режим, эпик, путь по веткам, когда начнётся и будет готова, и кнопки записи.
use bdvr::forecast::Moment;
use bdvr_desk::create::Keep;
use gpui::prelude::*;
use gpui::{Context, Div, ElementId, FontWeight, SharedString, div, px};

use super::{Create, Kind, words};
use crate::parts::{Button, Choice, Icon};
use crate::theme::{Theme, radius, size};

pub(super) fn head(words: &'static str) -> Div {
    div().font_weight(FontWeight::SEMIBOLD).child(words)
}

fn fact(c: Theme, name: &'static str, value: impl IntoElement) -> Div {
    let line = div().flex().items_center().justify_between().gap(px(8.)).min_h(px(24.));
    line.child(div().flex_none().text_color(c.ink).child(name)).child(value)
}

/// Меньше минуты от часов окна — это «сейчас».
fn when(moment: Moment, now: i64) -> String {
    match moment.at.as_second() - now < 60 {
        true => words::NOW.into(),
        false => crate::words::clock(moment.at.as_second()),
    }
}

impl Create {
    fn choose(
        &self,
        id: impl Into<ElementId>,
        items: Vec<SharedString>,
        chosen: usize,
        cx: &Context<Self>,
        pick: impl Fn(&mut Self, usize) + 'static,
    ) -> Choice {
        let create = cx.weak_entity();
        Choice::new(id, &self.shared, items, chosen, move |i, _, cx| {
            // Формы уже нет — выбирать нечего.
            let _ = create.update(cx, |create, cx| {
                pick(create, i);
                create.recheck(cx);
                cx.notify();
            });
        })
    }

    fn epic(&self, c: Theme, cx: &Context<Self>) -> Div {
        let epics = &self.draft.form.epics;
        let chosen = epics.iter().position(|e| self.draft.epic.as_ref() == Some(&e.id)).map_or(0, |i| i + 1);
        let names = std::iter::once(words::NO_EPIC.into()).chain(epics.iter().map(|e| e.title.clone().into()));
        let choice = self.choose("epic", names.collect(), chosen, cx, |create, i| {
            let epic = i.checked_sub(1).and_then(|i| create.draft.form.epics.get(i));
            create.draft.epic = epic.map(|e| e.id.clone());
        });
        fact(c, words::EPIC, choice).font_weight(FontWeight::SEMIBOLD)
    }

    fn facts(&self, c: Theme, cx: &Context<Self>) -> Div {
        let strong = |said: String| div().flex_none().font_weight(FontWeight::SEMIBOLD).child(said);
        let mut facts = div().flex().flex_col().gap(px(4.)).pt(px(10.)).border_t_1().border_color(c.line);
        if let Some((start, done)) = self.draft.soon() {
            let now = self.shared.state.read(cx).now().as_second();
            let (start, end) = (when(start, now), when(done, now));
            let end = if end == words::NOW { end } else { words::around(&end) };
            facts = facts.child(fact(c, words::STARTS, strong(start))).child(fact(c, words::DONE, strong(end)));
        }
        if self.draft.kind != Kind::Big {
            let levels = self.draft.complexity;
            let chosen = words::LEVELS.iter().position(|l| Some(l.0) == levels).map_or(0, |i| i + 1);
            let names = std::iter::once(words::RATED).chain(words::LEVELS.iter().map(|l| l.1));
            let choice = self.choose("complexity", names.map(Into::into).collect(), chosen, cx, |create, i| {
                create.draft.complexity = i.checked_sub(1).map(|i| words::LEVELS[i].0);
            });
            facts = facts.child(fact(c, words::COMPLEXITY, choice));
        }
        facts.child(fact(c, words::MODEL, div().text_color(c.dim).child(words::BY_LEVEL)))
    }

    fn buttons(&self, cx: &mut Context<Self>) -> Div {
        // Под пущенным временем на экране не настоящее: записывать по нему нечего.
        let seen = self.shared.state.read(cx).seeing().is_some();
        let button = |create: &Self, id: &'static str, words, glyph, keep: fn() -> Keep, cx: &mut Context<Self>| {
            Button::new(id, &create.shared, words)
                .icon(glyph)
                .large()
                .disabled(seen || !create.draft.can(&keep(), cx))
                .on_click(create.act(cx, move |create, cx| create.write(keep(), cx)))
        };
        let hot = self.draft.kind == Kind::Bug && self.draft.urgent;
        let glyph = if hot { Icon::Hot } else { Icon::Queue };
        let queue = button(self, "write", words::QUEUE, glyph, || Keep::Queue, cx).primary();
        let aside = button(self, "write-aside", words::ASIDE, Icon::Ok, || Keep::Aside, cx);
        let later = button(self, "write-later", words::LATER, Icon::Later, || Keep::Later, cx);
        let pair = div().flex().gap(px(8.)).child(div().flex_1().flex().flex_col().child(aside));
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(self.spot("write", queue))
            .child(pair.child(div().flex().flex_col().child(later)))
    }

    pub(super) fn aside(&mut self, c: Theme, cx: &mut Context<Self>) -> Div {
        let mut aside = div().flex().flex_col().gap(px(8.)).p(px(16.)).rounded(px(radius::PANEL)).bg(c.tile);
        aside = aside.child(head(words::MODE)).child(self.modes(c, cx));
        let hint = div().text_size(px(size::FONT)).line_height(px(size::LINE)).child(self.hint(cx));
        aside = aside.child(hint);
        if self.draft.kind != Kind::Big {
            aside = aside.child(self.epic(c, cx));
        }
        aside = aside.children(self.road(c, cx)).child(self.facts(c, cx));
        let missing = self.draft.missing(cx).map(|m| div().text_color(c.youtx).py(px(6.)).child(m));
        aside.children(missing).child(self.buttons(cx))
    }
}
