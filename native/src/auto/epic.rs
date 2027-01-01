//! Под таблицей: путь «Эпик целиком», свой вид и что значит черта.
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Role, Stateful, div, px};

use super::when::{Cols, piece, road};
use super::{Auto, words};
use crate::parts::{Button, Icon, icon, named, reach, tip};
use crate::theme::{Theme, radius, size};

impl Auto {
    /// «Эпик целиком»: путь общей ветки до выпуска.
    pub(super) fn epic(&self, c: Theme, cols: Cols, cx: &mut Context<Self>) -> Div {
        let Some(seen) = &self.seen else { return div() };
        let (hold, base) = (seen.hold, seen.base.clone());
        let step = |glyph: Icon, name: String, mark: Option<Stateful<Div>>| {
            let pic = div().size(px(24.)).rounded(px(7.)).bg(c.win).shadow(c.shs()).flex().items_center();
            let pic = pic.justify_center().child(icon(glyph, 14., c.ink));
            let name = div().max_w_full().truncate().text_size(px(size::SMALL)).line_height(px(14.)).child(name);
            let all = div().relative().flex_1().min_w_0().flex().flex_col().items_center().gap(px(3.));
            all.child(pic).child(name).children(mark)
        };
        let bar = || div().w(px(4.)).h(px(26.)).rounded(px(2.));
        let spot = |id: &'static str| div().id(id).absolute().left(px(-9.)).top(px(-5.)).w(px(18.)).h(px(36.));
        let land = words::land_name(hold, &base);
        let toggle = reach(spot("auto-land"), Role::Button, land.clone(), c.blue.opacity(0.7))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(radius::BUTTON_SMALL))
            .hover(move |d| d.bg(c.tile2))
            .on_click(cx.listener(move |this, _, _, cx| this.hold(!hold, cx)))
            .child(bar().when(hold, |b| b.bg(c.you)));
        let toggle = tip::hint(toggle, &self.shared.tip, vec![land.into(), words::LAND_EVERYWHERE.into()]);
        let path = piece(c, (false, false), (true, true)).flex_none().w(px(cols.path())).py(px(9.)).items_start();
        let path = path
            .relative()
            // Точки пути за значками: их середина на высоте значка.
            .child(div().absolute().left(px(26.)).right(px(26.)).top(px(9.)).h(px(24.)).child(road(c)))
            .child(step(Icon::Review, words::REVIEW.into(), None))
            .child(step(Icon::Final, words::FINAL.into(), None))
            .child(step(Icon::Develop, base.clone(), Some(toggle)));
        let path = match &seen.release {
            None => path,
            Some(live) => {
                let why = words::release_stop(live);
                let fixed = named(spot("auto-release"), Role::Image, why.clone()).flex().items_center();
                let fixed =
                    tip::hint(fixed.justify_center().child(bar().bg(c.you)), &self.shared.tip, vec![why.into()]);
                path.child(step(Icon::Release, words::RELEASE.into(), Some(fixed))).child(step(
                    Icon::Main,
                    live.clone(),
                    None,
                ))
            }
        };
        let badge = div().flex_none().size(px(26.)).rounded(px(7.)).bg(c.win).flex().items_center().justify_center();
        let title = div().min_w_0().text_size(px(size::FONT)).font_weight(FontWeight::MEDIUM).child(words::EPIC);
        let kind = piece(c, (true, false), (true, true)).flex_1().min_w_0().px(px(12.)).gap(px(10.));
        let kind = kind.child(badge.child(icon(Icon::Epic, 16., c.ink))).child(title);
        let said = words::epic_said(hold, &base, seen.release.is_some());
        let said = named(div().id("auto-epic-said"), Role::Label, said.clone()).min_w_0().flex_1().child(said);
        let said = piece(c, (false, true), (true, true)).flex_none().w(px(cols.answer)).px(px(15.)).child(said);
        let said = said.font_weight(FontWeight::MEDIUM);
        div().flex().gap(px(3.)).mt(px(9.)).min_h(px(62.)).child(kind).child(path).child(said)
    }

    /// Свой вид, подсказка и что значит черта.
    pub(super) fn below(&self, c: Theme, cx: &mut Context<Self>) -> Div {
        let own = Button::new("auto-new", &self.shared, words::OWN).icon(Icon::Plus);
        let own = own.on_click(cx.listener(|this, _, window, cx| this.open_form(None, window, cx)));
        let hint = div().flex_1().min_w(px(240.)).text_color(c.dim).child(words::HINT);
        let add = div().flex().flex_wrap().items_center().gap(px(14.)).pt(px(14.)).child(own).child(hint);
        let legend = div().flex().items_center().gap(px(8.)).pt(px(14.)).text_color(c.dim);
        let legend = legend.child(div().w(px(4.)).h(px(16.)).rounded(px(2.)).bg(c.you)).child(words::LEGEND);
        div().flex().flex_col().child(add).children(self.form_view(c, cx)).child(legend)
    }
}
