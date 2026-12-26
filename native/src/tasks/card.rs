//! Карточка задачи на досках: значок, номер, метки, название и что с ней.
use bdvr::list::Mark;
use bdvr::view::Row;
use gpui::prelude::*;
use gpui::{BoxShadow, Div, FontWeight, SharedString, Stateful, div, point, px};

use super::row::glyph;
use crate::kanban::card::marks;
use crate::parts::icon;
use crate::theme::{Theme, size};

pub(super) fn card(row: &Row, slot: &str, marked: bool, c: Theme) -> Stateful<Div> {
    let you = row.mark == Mark::Yours;
    let (back, line) = match () {
        () if you => (c.you, c.you),
        () if row.mine.is_some() || row.mark == Mark::Own => (c.yousoft, c.you),
        () => (c.pop, c.line),
    };
    let (ink, dim) = if you { (c.yout, c.yout) } else { (c.ink, c.dim) };
    let (sign, tint) = glyph(row, c);
    let tint = if you { c.yout } else { tint };
    let head = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(6.))
        .gap_y(px(2.))
        .min_h(px(15.))
        .child(icon(sign, 14., tint))
        .child(div().line_height(px(15.)).font_weight(FontWeight::BOLD).child(row.number.clone()))
        .child(div().flex().gap(px(4.)).ml_auto().children(marks(row).into_iter().map(|m| icon(m, 13., dim))));
    let said = (!row.words.is_empty()).then(|| {
        div().text_size(px(size::SMALL)).line_height(px(size::SMALL_LINE)).text_color(dim).child(row.words.clone())
    });
    // Выбранная обведена вдвое толще.
    let ring = BoxShadow {
        color: c.ink,
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(1.),
        inset: false,
    };
    let mut shadows = c.shs();
    if marked {
        shadows.insert(0, ring);
    }
    let spoken = crate::kanban::words::spoken(&row.number, &row.title, &row.words);
    div()
        .id(SharedString::from(format!("board-{slot}")))
        .aria_label(SharedString::from(spoken))
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(3.))
        .px(px(9.))
        .py(px(8.))
        .rounded(px(9.))
        .border_1()
        .border_color(if marked { c.ink } else { line })
        .bg(back)
        .text_color(ink)
        .shadow(shadows)
        .child(head)
        .child(div().font_weight(FontWeight::MEDIUM).line_height(px(17.)).child(row.title.clone()))
        .children(said)
}
