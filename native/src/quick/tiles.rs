//! Плитки режимов: значок, имя и путь задачи с местами, где она остановится.
use bdvr_desk::act::Way;
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Role, div, px};

use super::Quick;
use crate::create::WAYS;
use crate::inspector::MODES;
use crate::parts::{icon, reach};
use crate::theme::{Theme, radius};

/// Путь — четыре отрезка по шесть точек, между третьим и четвёртым — слияние.
const PARTS: usize = 4;
const DOTS: usize = 6;
const INSET: f32 = 11.;

fn path(way: Way, c: Theme) -> Div {
    let mut line = div().absolute().left(px(INSET)).right(px(INSET)).top(px(35.)).h(px(2.)).flex();
    for part in 0..PARTS {
        let mut dots = div().flex_1().flex().justify_between();
        // Свой отрезок закрыт полосой: точек под ней нет.
        if way != Way::Mine || part > 0 {
            dots = dots.children((0..DOTS).map(|_| div().flex_none().size(px(2.)).bg(c.faint)));
        }
        line = line.child(dots);
    }
    let stop = || div().absolute().top(px(-5.)).w(px(3.)).h(px(12.)).rounded(px(radius::BAR)).bg(c.you);
    let merge = || stop().left(gpui::relative(0.75)).ml(px(-1.5));
    match way {
        Way::Rule | Way::Auto => line,
        Way::Stop => line.child(merge()),
        Way::Step => line.child(stop().left(px(-1.))).child(merge()),
        Way::Mine => {
            let own = div().absolute().left(px(1.)).top(px(-3.)).w(px(25.)).h(px(8.));
            line.child(own.rounded(px(radius::BAR)).bg(c.you))
        }
    }
}

impl Quick {
    pub(super) fn tiles(&self, c: Theme, cx: &mut Context<Self>) -> Div {
        let mut row = div().flex().flex_none().gap(px(3.)).h(px(52.));
        for (i, ((way, glyph), name)) in WAYS.into_iter().zip(MODES).enumerate() {
            let chosen = way == self.way;
            // В тёмном обычная плитка с панелью одного цвета.
            let plain = if c.dark { c.tile2 } else { c.tile };
            let (back, ink) = if chosen { (c.btn, c.btnt) } else { (plain, c.ink) };
            let corner = |outer: bool| px(if outer { radius::CARD } else { radius::JOINT });
            let (left, right) = (corner(i == 0), corner(i + 1 == WAYS.len()));
            let tile = reach(div().id(("mode", i)), Role::RadioButton, name, c.blue.opacity(0.7))
                .aria_selected(chosen)
                .relative()
                .flex_1()
                .min_w_0()
                .rounded_tl(left)
                .rounded_bl(left)
                .rounded_tr(right)
                .rounded_br(right)
                .bg(back)
                .text_color(ink)
                .font_weight(FontWeight::MEDIUM)
                .child(
                    div()
                        .absolute()
                        .left(px(INSET))
                        .top(px(7.))
                        .flex()
                        .items_center()
                        .gap(px(7.))
                        .child(icon(glyph, 14., ink))
                        .child(name),
                )
                .child(path(way, c))
                .on_click(cx.listener(move |quick, _, _, cx| {
                    quick.way = way;
                    cx.notify();
                }));
            row = row.child(tile);
        }
        row
    }
}
