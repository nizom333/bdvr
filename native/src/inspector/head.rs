//! Шапка инспектора, строка о ходе и край, за который его тянут.
use gpui::prelude::*;
use gpui::{
    App, ClickEvent, Context, DispatchPhase, Div, FontWeight, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Window,
};
use gpui::{canvas, div, px};

use super::{Inspector, Resized, Seen, mode, words};
use crate::parts::menu::{Item, menu};
use crate::parts::popup::Place;
use crate::parts::{Button, Icon, icon, tone_of};
use crate::popped::Kind;

impl Inspector {
    pub(super) fn header(&self, seen: &Seen, cx: &mut Context<Self>) -> Div {
        let (c, row) = (&seen.c, &seen.row);
        let level = row.complexity.map(|l| {
            use bdvr::rate::Level;
            let glyph = match l {
                Level::Simple => Icon::Simple,
                Level::Medium => Icon::Medium,
                Level::Hard => Icon::Hard,
            };
            (glyph, words::level(l))
        });
        let about = match level {
            Some((_, level)) => format!("{}, {level}", words::task(&row.number)),
            None => words::task(&row.number),
        };
        let mark = |glyph: Icon, name: &'static str| {
            div().id(name).aria_label(name).flex_none().child(icon(glyph, 15., c.dim))
        };
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .px(px(5.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .h(px(20.))
                    .child(div().flex_1().min_w_0().truncate().text_color(c.dim).child(about))
                    .when(row.risky, |d| d.child(mark(Icon::Money, words::MONEY)))
                    .children(level.map(|(glyph, name)| mark(glyph, name)))
                    .children(self.popout(seen, cx))
                    .children(self.more(seen, cx))
                    .child(
                        Button::new("hide", &self.shared, "")
                            .icon(Icon::Insp)
                            .name(words::HIDE)
                            .small()
                            .on_click(cx.listener(|this, _, _, cx| this.toggle(cx))),
                    ),
            )
            .child(
                div()
                    .text_size(px(17.))
                    .line_height(px(22.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(row.title.clone()),
            )
    }

    /// «Отдельное окно» задачи очереди.
    fn popout(&self, seen: &Seen, cx: &mut Context<Self>) -> Option<Button> {
        let id = seen.row.id.clone();
        let state = self.shared.state.clone();
        let button = Button::new("popout", &self.shared, "").icon(Icon::Win).name(crate::words::POPOUT).small();
        self.shared
            .state
            .read(cx)
            .queued(&id)
            .then(|| button.on_click(move |_, _, cx| state.update(cx, |state, cx| state.popout(&id, Kind::Task, cx))))
    }

    /// Меню задачи с сессией: то, чему не нашлось места в кнопках.
    fn more(&self, seen: &Seen, cx: &mut Context<Self>) -> Option<Button> {
        let session = seen.card.as_ref()?.session.clone()?;
        let issue = seen.row.id.clone();
        let button = Button::new("more", &self.shared, "").icon(Icon::More).name(words::MORE).small();
        Some(button.on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
            let (to, issue, session) = (cx.entity(), issue.clone(), session.clone());
            let pick = move |_, _: &mut Window, cx: &mut App| {
                to.update(cx, |this, cx| this.terminal_app(issue.clone(), Some(session.clone()), cx))
            };
            let items = vec![Item::new(words::IN_TERMINAL_APP).icon(Icon::Term)];
            menu(&this.shared, Place::At(e.position()), items, pick, window, cx);
        })))
    }

    pub(super) fn status(&self, seen: &Seen) -> Option<Div> {
        if seen.asking || seen.row.mine.is_some() {
            return None;
        }
        let words = seen.card.as_ref().map_or(&seen.row.words, |k| &k.words).clone();
        let steps = mode::own_steps(&seen.row).count();
        let at = seen.card.as_ref().and_then(|k| k.step).or(seen.row.step);
        let step = at.filter(|&at| usize::from(at) < steps).map(|at| words::step_of(at + 1, steps));
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(5.))
                .text_color(seen.c.dim)
                // В окне задачи нет списка рядом: цвет дела стоит здесь.
                .children(self.aside.then(|| {
                    let color = seen.c.cube(tone_of(&seen.row)).0;
                    div().flex_none().size(px(8.)).rounded(px(2.5)).bg(color)
                }))
                .child(div().flex_1().min_w_0().when(self.aside, |d| d.text_color(seen.c.ink)).child(words))
                .children(step.map(|s| div().flex_none().child(s))),
        )
    }

    /// Край панели: тянуть — ширина, дважды щёлкнуть — как было.
    pub(super) fn edge(&self, cx: &mut Context<Self>) -> Div {
        let this = cx.entity();
        let follow = canvas(
            |_, _, _| {},
            move |area, _, window, cx| {
                if !this.read(cx).dragging {
                    return;
                }
                let (moved, right) = (this.clone(), f32::from(area.right()));
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    if phase != DispatchPhase::Bubble || e.pressed_button != Some(MouseButton::Left) {
                        return;
                    }
                    moved.update(cx, |this, cx| {
                        this.panel.drag(right - f32::from(e.position.x));
                        cx.emit(Resized);
                        cx.notify();
                    });
                });
                let done = this.clone();
                window.on_mouse_event(move |_: &MouseUpEvent, _, _, cx| {
                    done.update(cx, |this, cx| {
                        this.dragging = false;
                        this.panel.save();
                        cx.notify();
                    });
                });
            },
        );
        let grip = div()
            .id("inspector-edge")
            .aria_label(words::RESIZE)
            .absolute()
            .top_0()
            .bottom_0()
            .left_0()
            .w(px(5.))
            .cursor_col_resize()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if e.click_count > 1 {
                        this.panel.reset();
                        cx.emit(Resized);
                    } else {
                        this.dragging = true;
                    }
                    cx.notify();
                }),
            );
        div().absolute().top_0().left_0().size_full().child(follow.absolute().size_full()).child(grip)
    }
}
