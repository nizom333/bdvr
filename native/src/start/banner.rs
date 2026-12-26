//! Задача без критериев: очередь её не возьмёт, и это видно до запуска.
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, HighlightStyle, StyledText, div, px};

use super::{Start, words};
use crate::parts::Button;
use crate::theme::Theme;

impl Start {
    /// Какую задачу называет полоса: выбранную, если она из пропущенных, иначе первую.
    fn unclear(&self, cx: &gpui::App) -> Option<(String, String, usize)> {
        let state = self.shared.state.read(cx);
        let starting = state.starting();
        let unclear = &starting.start()?.unclear;
        let id = unclear.iter().find(|id| Some(id.as_str()) == state.picked()).or(unclear.first())?;
        let row = starting.view()?.queue.iter().find(|r| &r.id == id)?;
        Some((id.clone(), row.title.clone(), unclear.len() - 1))
    }

    /// Что сказано в полосе: задача и предложенное ей — для тестов.
    pub fn banner(&self, cx: &gpui::App) -> Option<(String, Vec<String>)> {
        let (id, title, _) = self.unclear(cx)?;
        let offered = self.shared.state.read(cx).starting().offered(&id).map(<[String]>::to_vec);
        Some((words::no_criteria(&title), offered.unwrap_or_default()))
    }

    pub(super) fn unclear_banner(&self, c: &Theme, cx: &mut Context<Self>) -> Option<Div> {
        let (id, title, others) = self.unclear(cx)?;
        let starting = self.shared.state.read(cx).starting();
        let offered = starting.offered(&id).map(<[String]>::to_vec);
        let busy = starting.proposing() || starting.sending();
        let name = words::no_criteria(&title);
        let bold = HighlightStyle { font_weight: Some(FontWeight::SEMIBOLD), ..HighlightStyle::default() };
        let marks = vec![(0..name.len(), bold)];
        let said = div()
            .flex_1()
            .min_w_0()
            .child(StyledText::new(format!("{name} {}", words::skipped(others))).with_highlights(marks))
            .children(offered.iter().flatten().map(|one| div().text_color(c.dim).child(format!("• {one}"))));
        let state = self.shared.state.clone();
        let shown = id.clone();
        let show = Button::new("unclear-show", &self.shared, words::SHOW).small().on_click(move |_, _, cx| {
            state.update(cx, |state, cx| {
                state.pick(shown.clone());
                state.show_inspector();
                cx.notify();
            })
        });
        let state = self.shared.state.clone();
        let take = Button::new("unclear-take", &self.shared, if offered.is_some() { words::KEEP } else { words::TAKE })
            .small()
            .primary()
            .busy(busy)
            .on_click(move |_, _, cx| state.update(cx, |state, cx| state.criteria(id.clone(), cx)));
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .ml(px(88.))
                .min_h(px(48.))
                .px(px(14.))
                .py(px(6.))
                .rounded(px(10.))
                .bg(c.yousoft)
                .child(said)
                .child(show)
                .child(take),
        )
    }
}
