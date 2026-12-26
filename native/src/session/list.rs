//! Слева от терминала: задачи очереди и то, по чему выбранную считают готовой.
use crate::parts::reach;
use bdvr::list::Mark;
use bdvr::view::{Card, Row};
use gpui::prelude::*;
use gpui::{AnyElement, ClickEvent, Context, Div, FontWeight, Role, SharedString, div, px};

use super::{Asked, Session, words};
use crate::list::said;
use crate::parts::{Button, Icon, icon};
use crate::theme::{Theme, radius, size};

pub(super) const WIDE: f32 = 272.;

/// Плитка задачи: подложка и значок на ней; без подложки — только рамка.
pub(super) fn tile(c: &Theme, row: &Row) -> Div {
    let (back, ink, glyph) = match row.mark {
        Mark::Yours => (Some(c.you), c.yout, Icon::Ask),
        Mark::Works if row.program => (Some(c.btn), c.btnt, Icon::Tests),
        Mark::Works => (Some(c.blue), c.bluet, Icon::Code),
        Mark::Done => (None, c.dim, Icon::Ok),
        Mark::Ready => (None, c.dim, Icon::Wait),
        Mark::Waits => (None, c.dim, Icon::Link),
        Mark::Own => (None, c.dim, Icon::Me),
        Mark::Later => (None, c.dim, Icon::Later),
    };
    // Сделанное — галка в тёмной рамке, ждущее — в бледной.
    let (ink, edge) = match row.mark {
        Mark::Done => (c.ink, c.ink),
        _ => (ink, c.dim.opacity(0.5)),
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(26.))
        .rounded(px(radius::BUTTON_SMALL))
        .when_some(back, |d, back| d.bg(back))
        .when(back.is_none(), |d| d.border_1().border_color(edge))
        .child(icon(glyph, 14., ink))
}

impl Session {
    fn task(&self, at: usize, row: &Row, c: Theme, cx: &mut Context<Self>) -> AnyElement {
        let state = self.shared.state.read(cx);
        let chosen = state.picked() == Some(row.id.as_str());
        let under = said(row, state.now());
        let name = SharedString::from(format!("{} {}, {under}", row.number, row.title));
        let dim = matches!(row.mark, Mark::Ready | Mark::Waits | Mark::Own | Mark::Later);
        let id = row.id.clone();
        let to = self.shared.state.clone();
        let words = div()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .line_height(px(17.))
                    .child(SharedString::from(format!("{} {}", row.number, row.title))),
            )
            .child(
                div()
                    .truncate()
                    .text_size(px(size::SMALL))
                    .line_height(px(size::SMALL_LINE))
                    .text_color(if chosen { c.btnt.opacity(0.7) } else { c.dim })
                    .child(under),
            );
        reach(div().id(("task", at)), Role::Button, name, c.blue.opacity(0.7))
            .aria_selected(chosen)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .min_h(px(46.))
            .px(px(8.))
            .py(px(4.))
            .rounded(px(radius::GROUP))
            .map(|d| match chosen {
                true => d.bg(c.btn).text_color(c.btnt),
                false => d.text_color(if dim { c.dim } else { c.ink }).hover(move |d| d.bg(c.hl)),
            })
            .child(tile(&c, row))
            .child(words)
            .on_click(move |_, _, cx| {
                to.update(cx, |state, cx| {
                    state.pick(id.clone());
                    cx.notify();
                })
            })
            .into_any_element()
    }

    fn criteria(&self, card: &Card, c: Theme, cx: &mut Context<Self>) -> Option<Div> {
        let files = card.changes.as_ref().map(|ch| ch.files.as_slice()).unwrap_or_default();
        if card.criteria.is_empty() && files.is_empty() {
            return None;
        }
        let one = |words: &String| {
            let mark = div().flex_none().size(px(8.)).mt(px(4.)).rounded(px(2.5)).border_1().border_color(c.dim);
            div().flex().gap(px(9.)).child(mark).child(div().flex_1().min_w_0().child(words.clone()))
        };
        let head = div().font_weight(FontWeight::SEMIBOLD).child(words::ready(&card.number));
        let changes = (!files.is_empty()).then(|| {
            let added: u32 = files.iter().map(|f| f.added).sum();
            let removed: u32 = files.iter().map(|f| f.removed).sum();
            let button = Button::new("changes", &self.shared, format!("{}  +{added} −{removed}", words::CHANGES))
                .icon(Icon::Diff)
                .on_click(cx.listener(|_, e: &ClickEvent, _, cx| cx.emit(Asked::Changes(e.position()))));
            div().flex().flex_col().mt(px(4.)).child(button)
        });
        Some(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap(px(8.))
                .mt(px(12.))
                .px(px(9.))
                .line_height(px(18.))
                .when(!card.criteria.is_empty(), |d| {
                    d.child(head).child(div().flex().flex_col().gap(px(5.)).children(card.criteria.iter().map(one)))
                })
                .children(changes),
        )
    }

    pub(super) fn list(&self, c: Theme, cx: &mut Context<Self>) -> Div {
        let state = self.shared.state.read(cx);
        let rows = state.view().map(|v| v.queue.clone()).unwrap_or_default();
        let card = state.card().filter(|card| state.picked() == Some(card.id.as_str())).cloned();
        let tasks: Vec<_> = rows.iter().enumerate().map(|(at, row)| self.task(at, row, c, cx)).collect();
        let criteria = card.and_then(|card| self.criteria(&card, c, cx));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(WIDE))
            .min_h_0()
            .pb(px(8.))
            .child(
                div().id("tasks").flex().flex_col().flex_1().min_h_0().gap(px(1.)).overflow_y_scroll().children(tasks),
            )
            .children(criteria)
    }
}
