//! «Если бы так было»: сколько раз позвала бы прошлыми ночами и что пропустила бы.
use bdvr::whatif::WhatIf;
use bdvr::words as core;
use gpui::prelude::*;
use gpui::{Div, FontWeight, Role, Stateful, div, px};

use super::{Auto, words};
use crate::parts::named;
use crate::theme::{Theme, radius, size};

/// Выше этого числа квадраты ужимаются: столбец не растёт без конца.
const SQUARES: usize = 8;

fn chart(c: Theme, seen: &WhatIf) -> Stateful<Div> {
    let top = seen.nights.iter().map(|n| n.would).max().unwrap_or(0).max(SQUARES);
    // 128 из макета — высота восьми квадратов по 13 с зазором 3.
    let high = (128. / top as f32 - 3.).clamp(2., 13.);
    let columns = seen.nights.iter().map(|night| {
        let square = || div().h(px(high)).rounded(px(3.));
        // Пропущенные макет рисует по ночам, а ядро ночь пропуска не знает: они только списком ниже.
        let all: Vec<Div> = (0..night.would).map(|_| square().bg(c.you)).collect();
        let day = words::night(night.day.weekday().to_monday_zero_offset() as usize, night.day.day());
        let stack = div().flex().flex_col_reverse().gap(px(3.)).min_h(px(128.)).children(all);
        let label = div().pt(px(5.)).text_center().text_size(px(size::SMALL)).text_color(c.dim).whitespace_nowrap();
        div().flex_1().min_w_0().child(stack).child(label.child(day))
    });
    let would = seen.nights.iter().map(|n| n.would.to_string()).collect::<Vec<_>>().join(", ");
    named(div().id("auto-chart"), Role::Image, format!("{}: {would}", words::CHART))
        .flex()
        .items_end()
        .gap(px(6.))
        .pt(px(16.))
        .children(columns)
}

fn said(id: &'static str, text: String) -> Stateful<Div> {
    named(div().id(id), Role::Label, text.clone()).child(text)
}

impl Auto {
    pub(super) fn aside(&self, c: Theme) -> Option<Div> {
        self.seen.as_ref()?;
        let tile = div().flex().flex_col().p(px(16.)).rounded(px(radius::BLOCK)).bg(c.tile);
        let tile = tile.child(div().text_color(c.dim).child(words::WHATIF));
        let Some(seen) = self.forecast.as_ref().filter(|f| !f.nights.is_empty()) else {
            return Some(tile.child(div().pt(px(8.)).child(words::NO_PAST)));
        };
        let title = said("auto-would", core::whatif_would(seen.would()));
        let title = title.text_size(px(22.)).line_height(px(27.)).font_weight(FontWeight::SEMIBOLD);
        let actual = said("auto-actual", core::whatif_actual(seen.nights.len(), seen.actual()));
        let tile = tile.child(title).child(actual.pt(px(4.)).text_color(c.dim)).child(chart(c, seen));
        let tile = tile.children(core::whatif_seen(seen.nights.len()).map(|short| div().pt(px(6.)).child(short)));
        if seen.missed.is_empty() {
            return Some(tile.child(div().pt(px(14.)).child(words::CLEAN)));
        }
        let head = said("auto-missed", core::whatif_missed(seen.missed.len()));
        let rows = seen.missed.iter().map(|missed| {
            let fix = core::whatif_fix(missed.fix);
            let title = div().flex_1().min_w_0().truncate().child(missed.title.clone());
            div()
                .flex()
                .justify_between()
                .gap(px(10.))
                .py(px(3.))
                .child(title)
                .child(div().text_color(c.dim).child(fix))
        });
        Some(tile.child(head.pt(px(14.)).font_weight(FontWeight::MEDIUM)).child(div().pt(px(4.)).children(rows)))
    }
}
