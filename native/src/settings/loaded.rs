//! Низ раздела «Проект»: скиллы очереди и что попадает в начало каждой сессии.
use bdvr_desk::project::{Project, Stands};
use gpui::prelude::*;
use gpui::{AnyElement, Div, FontWeight, Role, div, px};

use super::{Settings, words};
use crate::parts::named;
use crate::theme::{Theme, size};

impl Settings {
    pub(super) fn skills(&self, found: &Project, c: &Theme) -> Div {
        let rows = found.skills.iter().map(|(name, stands)| {
            let stands = words::stands(*stands);
            let ink = if stands == words::stands(Stands::Yes) { c.dim } else { c.ink };
            named(div().id(*name), Role::ListItem, format!("{name}, {stands}"))
                .flex()
                .gap(px(10.))
                .py(px(8.))
                .border_t_1()
                .border_color(c.line)
                .child(div().w(px(120.)).flex_none().font_family("Menlo").text_size(px(size::SMALL)).child(*name))
                .child(div().flex_1().min_w_0().text_color(c.dim).child(words::purpose(name)))
                .child(div().flex_none().text_color(ink).child(stands))
        });
        column(words::SKILLS).children(rows)
    }

    pub(super) fn loaded(&self, found: &Project, c: &Theme) -> Div {
        let rows = found.report.loaded.iter().enumerate().map(|(n, file)| {
            let lines = words::lines(file.lines);
            named(div().id(("loaded", n)), Role::ListItem, format!("{}, {lines}", file.path))
                .flex()
                .justify_between()
                .gap(px(10.))
                .py(px(8.))
                .border_t_1()
                .border_color(c.line)
                .child(
                    div().min_w_0().truncate().font_family("Menlo").text_size(px(size::SMALL)).child(file.path.clone()),
                )
                .child(div().flex_none().text_color(c.dim).child(lines))
        });
        let total = words::total(found.report.lines, bdvr::setup::MAX_LINES);
        let total: AnyElement = named(div().id("total"), Role::Label, total.clone())
            .pt(px(6.))
            .text_size(px(12.))
            .text_color(c.dim)
            .child(total)
            .into_any_element();
        column(words::LOADED).children(rows).child(total)
    }
}

fn column(title: &'static str) -> Div {
    let title = named(div().id(title), Role::Heading, title).pb(px(6.)).font_weight(FontWeight::SEMIBOLD).child(title);
    div().flex().flex_col().flex_1().min_w(px(260.)).child(title)
}
