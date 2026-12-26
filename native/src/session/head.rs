//! Над терминалом и под ним: чья сессия, что с ней сделать, спрашивает ли агент и что будет, если закрыть.
use bdvr::view::Card;
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, div, px};

use super::list::tile;
use super::{Asked, Session, words};
use crate::parts::{Button, Icon, icon};
use crate::popped::Kind;
use crate::state::Room;
use crate::theme::{Theme, radius, size};

/// Ширина панели, начиная с которой у кнопок шапки есть слова.
const BARE: f32 = 760.;

impl Session {
    pub(super) fn head(&self, card: &Card, c: Theme, cx: &mut Context<Self>) -> Div {
        let state = self.shared.state.read(cx);
        let row = state.view().and_then(|v| v.queue.iter().find(|r| r.id == card.id));
        let model = card.model.as_deref().or(card.planned.model.as_deref());
        // Отдельное окно называет задачу своим заголовком.
        let about = words::about(if self.windowed { "" } else { &card.number }, model, &card.words);
        let titles = div()
            .flex_1()
            .min_w_0()
            .when(!self.windowed, |d| {
                d.child(
                    div()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(14.))
                        .line_height(px(18.))
                        .child(card.title.clone()),
                )
            })
            .child(
                div()
                    .truncate()
                    .text_size(px(if self.windowed { size::FONT } else { size::SMALL }))
                    .line_height(px(size::SMALL_LINE))
                    .text_color(c.dim)
                    .child(about),
            );
        // Уже этого три кнопки со словами не встают рядом с названием: остаются значки с подсказкой.
        let bare = !self.windowed && self.width() < BARE;
        let button = |id: &'static str, said: &'static str| {
            let words = if bare { "" } else { said };
            let button = Button::new(id, &self.shared, words);
            if bare { button.name(said) } else { button }
        };
        let copy = card.session.clone().map(|session| {
            let said = if self.copied { words::COPIED } else { words::COPY };
            button("copy-command", said)
                .icon(Icon::Copy)
                .on_click(cx.listener(move |this, _, _, cx| this.copy(session.clone(), cx)))
        });
        let full = button("full", if self.full { words::LIST } else { words::FULL })
            .icon(if self.full { Icon::Side } else { Icon::Full })
            .on_click(cx.listener(|this, _, _, cx| this.toggle_full(cx)));
        let to = self.shared.state.clone();
        let close = Button::new("close-terminal", &self.shared, "").icon(Icon::X).name(words::CLOSE).quiet().on_click(
            move |_, _, cx| {
                to.update(cx, |state, cx| {
                    state.go_to(Room::Queue);
                    cx.notify();
                })
            },
        );
        let bar = div().flex().flex_none().items_center().gap(px(10.));
        if self.windowed {
            let popin = Button::new("popin", &self.shared, words::POPIN)
                .icon(Icon::Side)
                .on_click(cx.listener(|_, _, _, cx| cx.emit(Asked::Popin)));
            let mark = row.map(|row| tile(&c, row));
            return bar
                .h(px(44.))
                .pt(px(6.))
                .pb(px(8.))
                .pl(px(14.))
                .pr(px(8.))
                .when_some(mark, ParentElement::child)
                .child(titles)
                .children(copy)
                .child(popin);
        }
        let id = card.id.clone();
        let popout = card.session.is_some().then(|| {
            button("popout", crate::words::POPOUT).icon(Icon::Win).on_click(cx.listener(move |this, _, _, cx| {
                this.shared.state.update(cx, |state, cx| {
                    state.popout(&id, Kind::Session, cx);
                    // Терминал уехал в своё окно: здесь его место занимает очередь.
                    state.go_to(Room::Queue);
                    cx.notify();
                });
            }))
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .h(px(50.))
            // Во весь экран слева вверху лежат кнопки окна Mac (`traffic_light_position` в main.rs).
            .pl(px(if self.full && cfg!(target_os = "macos") { 86. } else { 12. }))
            .pr(px(8.))
            .children(row.map(|row| tile(&c, row)))
            .child(titles)
            .children(copy)
            .children(popout)
            .child(full)
            .child(close)
    }

    pub(super) fn banners(&self, card: &Card, c: Theme, cx: &Context<Self>) -> Vec<Div> {
        let state = self.shared.state.read(cx);
        let running = state.view().is_some_and(|v| v.running);
        let banner = |glyph: Icon, said: String| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(10.))
                .mx(px(6.))
                .mb(px(6.))
                .px(px(10.))
                .min_h(px(30.))
                .rounded(px(radius::BUTTON))
                .bg(c.yousoft)
                .text_color(c.youtx)
                .font_weight(FontWeight::MEDIUM)
                .child(icon(glyph, 14., c.youtx))
                .child(div().flex_1().min_w_0().child(said))
        };
        let asks = card.ask.as_ref().filter(|a| a.answers);
        let mut all = Vec::new();
        match asks {
            Some(_) if self.answered(card) => all.push(banner(Icon::Ok, words::SENT.into())),
            Some(_) => {
                let said = if running { words::ASKS } else { words::ASKS_STOPPED };
                all.push(banner(Icon::Ask, said.into()));
            }
            None => {}
        }
        all.extend(self.said(cx).map(|why| banner(Icon::Warn, why.to_owned())));
        all
    }

    pub(super) fn foot(&self, card: &Card, session: &str, c: Theme) -> Div {
        let asked = card.ask.as_ref().is_some_and(|a| a.answers) && !self.answered(card);
        let short: String = session.chars().take(8).collect();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .min_h(px(36.))
            .pl(px(12.))
            .pr(px(12.))
            .child(icon(Icon::Model, 14., c.dim))
            .child(div().flex_1().min_w_0().child(if asked { words::KEPT } else { words::GOES }))
            .child(
                div()
                    .flex_none()
                    .font_family("Menlo")
                    .text_size(px(12.))
                    .text_color(c.dim)
                    .child(format!("claude attach {short}")),
            )
    }
}
