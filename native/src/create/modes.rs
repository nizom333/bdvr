//! Режимы задачи и путь, которым она дойдёт до веток.
use crate::parts::reach;
use bdvr::view::StepName;
use bdvr_desk::act::Way;
use gpui::prelude::*;
use gpui::{Context, Div, Role, div, px};

use super::{Create, aside::head, words};
use crate::inspector::MODES;
use crate::parts::{Icon, icon, step_icon};
use crate::theme::{Theme, radius, size};

/// В том же порядке, что слова режимов в инспекторе.
pub(crate) const WAYS: [(Way, Icon); 5] = [
    (Way::Rule, Icon::Rule),
    (Way::Auto, Icon::Auto),
    (Way::Stop, Icon::Stop),
    (Way::Step, Icon::Step),
    (Way::Mine, Icon::Me),
];

/// Шаги в значке строки режима.
const DOTS: usize = 5;

fn bar(c: Theme) -> Div {
    div().flex_none().w(px(3.)).h(px(12.)).rounded(px(radius::BAR)).bg(c.you)
}

impl Create {
    /// Остановится ли задача по правилу проекта перед слиянием.
    fn ruled(&self, cx: &gpui::App) -> bool {
        let view = self.shared.state.read(cx).view();
        self.draft.risky && view.is_some_and(|v| v.road.stops.contains(&StepName::Base))
    }

    /// «Звать меня: всегда»: задачу без своей метки очередь ведёт по шагам.
    fn always(&self, cx: &gpui::App) -> bool {
        self.shared.state.read(cx).view().is_some_and(|v| v.always)
    }

    pub(super) fn hint(&self, cx: &gpui::App) -> &'static str {
        match self.draft.way {
            Way::Rule if self.always(cx) => words::HINT_STEP,
            Way::Rule if self.ruled(cx) => words::HINT_STOP,
            Way::Rule | Way::Auto => words::HINT_AUTO,
            Way::Stop => words::HINT_STOP,
            Way::Step => words::HINT_STEP,
            Way::Mine => words::HINT_MINE,
        }
    }

    pub(super) fn modes(&self, c: Theme, cx: &mut Context<Self>) -> Div {
        let (ruled, always) = (self.ruled(cx), self.always(cx));
        let mut list = div().flex().flex_col().gap(px(3.));
        for (i, ((way, glyph), name)) in WAYS.into_iter().zip(MODES).enumerate() {
            let chosen = way == self.draft.way;
            let (back, ink) = if chosen { (c.btn, c.btnt) } else { (c.pop, c.ink) };
            let mut dots = div().flex().flex_none().items_center().gap(px(4.));
            for dot in 0..DOTS {
                let stop = match way {
                    Way::Stop => dot == DOTS - 1,
                    Way::Step => dot == 0 || dot == DOTS - 1,
                    Way::Rule => always && dot == 0 || (always || ruled) && dot == DOTS - 1,
                    Way::Auto | Way::Mine => false,
                };
                dots = dots.children(stop.then(|| bar(c)));
                let own = way == Way::Mine && dot == 0;
                let (size, color) = if own { (8., c.you) } else { (4., ink.opacity(0.45)) };
                dots = dots.child(div().size(px(size)).rounded_full().bg(color));
            }
            let row = reach(div().id(("mode", i)), Role::RadioButton, name, c.blue.opacity(0.7))
                .aria_selected(chosen)
                .flex()
                .items_center()
                .gap(px(9.))
                .h(px(34.))
                .px(px(12.))
                .rounded(px(if chosen { radius::CARD } else { radius::BADGE }))
                .bg(back)
                .text_color(ink)
                .child(icon(glyph, 15., ink))
                .child(div().flex_1().child(name))
                .child(dots)
                .on_click(self.act(cx, move |create, cx| {
                    create.draft.way = way;
                    create.recheck(cx);
                    cx.notify();
                }));
            list = list.child(self.spot(format!("mode-{i}"), row));
        }
        list
    }

    /// Шаги задачи очереди и ветка, в которую она вольётся; без задач пути показать не из чего.
    pub(super) fn road(&self, c: Theme, cx: &gpui::App) -> Option<Div> {
        let view = self.shared.state.read(cx).view()?;
        let steps = &view.queue.first()?.steps;
        let mut path = div().flex().items_center().px(px(12.));
        for (i, step) in steps.iter().enumerate() {
            if i > 0 {
                let dot = || div().size(px(2.)).rounded_full().bg(c.faint);
                let line = div().flex().flex_1().min_w_0().items_center().justify_center().gap(px(2.));
                path = path.child(line.child(dot()).child(dot()));
            }
            let name = step.name;
            let stops = match name {
                StepName::Live => view.road.stops.contains(&StepName::Live),
                StepName::Base => self.ruled(cx),
                StepName::Merge => self.draft.way == Way::Stop || self.draft.way == Way::Rule && self.always(cx),
                _ => false,
            };
            path = path.children(stops.then(|| bar(c).h(px(26.)).w(px(4.))));
            let live = name == StepName::Live;
            let ink = match name {
                _ if live => c.btnt,
                StepName::Code => c.blue,
                _ => c.ink,
            };
            let tile = div().flex().items_center().justify_center().size(px(26.)).rounded(px(radius::BUTTON_SMALL));
            let tile = tile.bg(if live { c.btn } else { c.pop }).shadow(c.shs());
            path = path.child(tile.child(icon(step_icon(name), 15., ink)));
        }
        let into = &view.road.base;
        let version = view.version.as_ref().and_then(|v| v.next.as_deref());
        let live = view.road.live.as_ref().map(|_| version.unwrap_or_default());
        let caption = div().text_size(px(size::SMALL)).text_color(c.dim).child(words::goes(into, live));
        Some(div().flex().flex_col().gap(px(8.)).child(head(words::WHERE)).child(path).child(caption))
    }
}
