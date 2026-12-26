//! Слева: поиск и разделы.
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, KeyDownEvent, Role, Stateful, div, px};

use super::{Section, Settings, Side, words};
use crate::parts::{Icon, icon, reach};
use crate::theme::{Theme, radius, size};

impl Settings {
    pub(super) fn rail(&self, c: &Theme, cx: &mut Context<Self>) -> Div {
        let sections = self.sections.iter().enumerate();
        let (path, around): (Vec<_>, Vec<_>) = sections.partition(|(_, s)| s.side != Side::Around);
        let line = (!path.is_empty() && !around.is_empty())
            .then(|| div().flex_none().mx(px(8.)).my(px(8.)).h(px(1.)).bg(c.line));
        let first = path.first().map(|(at, _)| *at);
        let path: Vec<_> = path.into_iter().map(|(at, s)| self.section(at, s, first != Some(at), c, cx)).collect();
        let around: Vec<_> = around.into_iter().map(|(at, s)| self.section(at, s, false, c, cx)).collect();
        let list = div().flex().flex_col().children(path).children(line).children(around);
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(172.))
            .gap(px(9.))
            .child(self.finder(c, cx))
            .child(div().flex_1().min_h_0().child(self.rail_scroll.area("sections", c, list)))
    }

    fn finder(&self, c: &Theme, cx: &mut Context<Self>) -> Div {
        // Раньше поля: иначе стрелки достанутся его курсору.
        let keys = cx.listener(|this: &mut Self, e: &KeyDownEvent, _, cx| {
            match e.keystroke.key.as_str() {
                "up" => this.walk(-1, cx),
                "down" => this.walk(1, cx),
                _ => return,
            }
            cx.stop_propagation();
        });
        let clear = (!self.asked(cx).is_empty()).then(|| {
            reach(div().id("clear"), Role::Button, words::FIND_CLEAR, c.blue.opacity(0.7))
                .flex_none()
                .p(px(2.))
                .rounded(px(radius::BADGE))
                .child(icon(Icon::X, 12., c.dim))
                .on_click(cx.listener(|this, _, _, cx| this.clear_search(cx)))
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(7.))
            .h(px(size::BUTTON))
            .px(px(9.))
            .rounded(px(radius::BUTTON))
            .bg(c.tile2)
            .capture_key_down(keys)
            .child(icon(Icon::Search, 13., c.dim))
            .child(div().flex_1().min_w_0().child(self.search.clone()))
            .children(clear)
    }

    fn section(
        &self,
        at: usize,
        section: &'static Section,
        joined: bool,
        c: &Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let on = at == self.at && self.asked(cx).is_empty();
        let ink = if on { c.btnt } else { c.ink };
        let glyph = match section.side {
            Side::Around => div().flex().flex_none().w(px(20.)).justify_center().child(icon(section.glyph, 16., ink)),
            side => {
                let (back, mark) = match side {
                    _ if on => (c.btnt, c.btn),
                    Side::Agent => (c.blue, c.bluet),
                    _ => (c.btn, c.btnt),
                };
                let tile = div().flex().flex_none().size(px(20.)).items_center().justify_center();
                tile.rounded(px(radius::BADGE)).bg(back).child(icon(section.glyph, 13., mark))
            }
        };
        let hover = c.hl;
        // Черта от прежнего шага: разделы стоят в порядке пути задачи.
        let link =
            joined.then(|| div().absolute().left(px(15.)).top(px(-6.)).w(px(2.)).h(px(10.)).bg(c.ink.opacity(0.22)));
        reach(div().id(("section", at)), Role::Tab, section.name, c.blue.opacity(0.7))
            .aria_selected(on)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(7.))
            .h(px(size::BUTTON))
            .px(px(6.))
            .rounded(px(radius::BUTTON_SMALL))
            .font_weight(FontWeight::MEDIUM)
            .text_color(ink)
            .when(on, |d| d.bg(c.btn))
            .when(!on, |d| d.hover(move |d| d.bg(hover)))
            .children(link)
            .child(glyph)
            .child(section.name)
            .on_click(cx.listener(move |this, _, _, cx| this.go(at, None, cx)))
    }
}
