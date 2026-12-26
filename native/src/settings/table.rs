//! Строки «сложность × чем делать»: три настройки в ряд, под названием — сколько такие задачи стоят.
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Role, Window, div, px};

use super::code::{self, COLUMNS};
use super::{Group, Settings, Tier};
use crate::parts::named;
use crate::theme::{Theme, radius, size};

/// Столбец названий и столбцы настроек: в узком окне сжимаются оба.
const NAMES: f32 = 200.;
const CELL: f32 = 150.;

impl Settings {
    pub(super) fn table(
        &mut self,
        group: &'static Group,
        tiers: &'static [Tier],
        c: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let line = || div().flex().gap(px(8.)).px(px(10.));
        let names = || div().w(px(NAMES)).min_w(px(128.)).flex_shrink(1.);
        let cell = || div().relative().flex().flex_col().w(px(CELL)).min_w(px(118.)).flex_shrink(1.);
        let head = COLUMNS.map(|name| cell().text_size(px(12.)).text_color(c.dim).child(name));
        let mut table = div().flex().flex_col().flex_none().pb(px(10.)).child(line().child(names()).children(head));
        for (tier, rows) in tiers.iter().zip(group.rows.chunks(COLUMNS.len())) {
            let usual = self.facts.levels.iter().find(|t| t.level == tier.level);
            let usual = usual.map(|t| code::usual(t.secs, t.tokens));
            let name = names()
                .pt(px(10.))
                .pb(px(6.))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(tier.name))
                .child(div().text_size(px(12.)).line_height(px(16.)).text_color(c.dim).child(tier.hint))
                .children(usual.map(|said| {
                    let label = format!("{}: {said}", tier.name);
                    let said = div().pt(px(4.)).text_size(px(size::SMALL)).text_color(c.dim).child(said);
                    named(div().id(("usual", tier.level as u32)), Role::Label, label).child(said)
                }));
            let mut cells = line().items_start().child(name);
            for row in rows {
                let now = self.seen(row);
                let value = now.as_ref().map(|n| self.told(row, &n.value)).unwrap_or_default();
                let picked = self.picked == Some(row.key);
                let control = now.as_ref().map(|now| self.control(row, now, c, window, cx));
                let mark = now.as_ref().and_then(|now| self.mark(row, now, c, cx));
                let inner = named(div().id(row.key), Role::ListItem, format!("{}, {value}", row.title))
                    .aria_selected(picked)
                    .flex()
                    .flex_col()
                    .py(px(4.))
                    .rounded(px(radius::GROUP))
                    .when(picked, |d| d.bg(c.wash))
                    .children(control)
                    .children(mark)
                    .on_click(cx.listener(move |this, _, _, cx| this.pick(row.key, cx)));
                cells = cells.child(cell().child(self.watched(row.key)).child(inner));
            }
            table = table.child(cells).children(rows.iter().filter_map(|row| self.under(row, c, cx)));
        }
        let measured = !self.facts.levels.is_empty();
        let from = div().px(px(10.)).pt(px(4.)).text_size(px(size::SMALL)).text_color(c.dim);
        table.children(measured.then(|| from.child(code::USUAL_FROM)))
    }
}
