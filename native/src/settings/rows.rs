//! Строки раздела и найденного: у всех настроек они одни.
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{Bounds, Context, Div, FontWeight, Pixels, Role, ScrollHandle, Window, canvas, div, px};

use super::edit::{Said, entry};
use super::find::matching;
use super::{Control, Row, Settings, View, words};
use crate::parts::{Button, Icon, icon, named, reach, scroll, tip};
use crate::theme::{Theme, radius, size};

/// Где строки нарисованы: по этому к выбранной прокручивают.
pub(super) type Drawn = Rc<RefCell<HashMap<&'static str, Bounds<Pixels>>>>;

impl Settings {
    /// Строки на экране по порядку: раздела или найденные.
    pub(super) fn rows(&self, cx: &gpui::App) -> Vec<(usize, &'static Row)> {
        match self.asked(cx) {
            "" => self.sections[self.at].groups.iter().flat_map(|g| g.rows).map(|r| (self.at, r)).collect(),
            asked => matching(self.sections, asked),
        }
    }

    pub(super) fn section_rows(&mut self, at: usize, c: &Theme, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let mut list = div().flex().flex_col().pb(px(10.));
        for (i, group) in self.sections[at].groups.iter().enumerate() {
            let title = (!group.title.is_empty()).then(|| {
                let title = named(div().id(group.title), Role::Heading, group.title);
                title.px(px(10.)).pb(px(3.)).when(i > 0, |d| d.pt(px(21.))).font_weight(FontWeight::SEMIBOLD)
            });
            list = list.children(title.map(|t| t.child(group.title)));
            list = match group.view {
                View::Start => list.child(self.start(c, cx)),
                View::Project => list.child(self.readiness(c, cx)),
                View::File => list.child(self.file_view(c, window, cx)),
                View::Lists(shown) => list.child(self.lists(shown, c, cx)),
                View::Check => list.child(self.script(c, cx)),
                View::Week => list.child(self.week(&group.rows[0], c, window, cx)),
                View::Accounts => list.child(self.accounts(&group.rows[0], c, cx)),
                View::Table(tiers) => list.child(self.table(group, tiers, c, window, cx)),
                View::Themes => list.child(self.themes(&group.rows[0], c, cx)),
                View::Keys => list.child(self.key_grid(group.rows, c, window, cx)),
                View::Rows | View::Notify | View::Schedule => {
                    // Без своего названия группа после названной слилась бы с ней.
                    if group.title.is_empty() && i > 0 && !self.sections[at].groups[i - 1].title.is_empty() {
                        list = list.child(div().h(px(18.)).flex_none());
                    }
                    let scheduled = matches!(group.view, View::Schedule);
                    if scheduled {
                        list = list.child(self.schedules(c, cx));
                    }
                    for (n, row) in group.rows.iter().enumerate() {
                        list = list.child(self.row(at, row, n > 0 || scheduled, false, c, window, cx));
                    }
                    match group.view {
                        View::Notify => list.child(self.calls(&group.rows[1], c, cx)),
                        _ => list,
                    }
                }
            };
        }
        list
    }

    pub(super) fn found_rows(&mut self, c: &Theme, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let mut list = div().flex().flex_col().pb(px(10.));
        for (n, (at, row)) in self.rows(cx).into_iter().enumerate() {
            list = list.child(self.row(at, row, n > 0, true, c, window, cx));
        }
        list
    }

    #[allow(clippy::too_many_arguments)]
    fn row(
        &mut self,
        at: usize,
        row: &'static Row,
        lined: bool,
        found: bool,
        c: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let now = self.seen(row);
        let value = now.as_ref().map(|n| self.told(row, &n.value)).unwrap_or_default();
        let picked = self.picked == Some(row.key);
        // Строка с карточками — не строка, а заголовок над ними: без значка.
        let cards = match row.control {
            Control::Cards(all) => Some(self.cards(row, all, now.as_ref(), c, cx)),
            _ => None,
        };
        let glyph = div()
            .flex()
            .flex_none()
            .size(px(26.))
            .items_center()
            .justify_center()
            .rounded(px(radius::BUTTON_SMALL))
            .bg(c.tile2)
            .child(icon(row.glyph, 15., c.ink));
        let hint = match found {
            true => format!("{} · {}", self.sections[at].name, row.hint),
            false => row.hint.to_owned(),
        };
        let low = hint.is_empty();
        // В расписании строки без значков: они в одном ряду с расписаниями из доски.
        // В разделе «Окно» на образце значков нет.
        let bare = matches!(row.control, Control::Every) || row.key.starts_with("window.");
        let plain = cards.is_some() || bare && !found;
        // Расход рядом с потолком — только в самом разделе: в найденном ему нет места.
        let meter = (!found).then(|| self.meter(row.key, c)).flatten();
        let metered = meter.is_some();
        // Расходы у потолков стоят столбцом: название при них одной ширины.
        let text = div()
            .min_w_0()
            .map(|d| if meter.is_some() { d.w(px(230.)).flex_shrink(1.) } else { d.flex_1() })
            .child(div().font_weight(FontWeight::MEDIUM).child(row.title))
            .children((!low).then(|| div().text_size(px(12.)).text_color(c.dim).child(hint)));
        let control = now.as_ref().map(|now| self.control(row, now, c, window, cx));
        let mark = now.as_ref().and_then(|now| self.mark(row, now, c, cx));
        let line = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .min_h(px(if low { 42. } else { 52. }))
            .when(!low, |d| d.py(px(8.)))
            .px(px(10.))
            .children((!plain && meter.is_none()).then_some(glyph))
            .child(text)
            .children(meter)
            .children(mark)
            // Нажатое на самой настройке — не щелчок по строке: в найденном он увёл бы в раздел.
            // Без `flex_1` у названия управление к правому краю ничто не прижимает.
            .children(metered.then(|| div().flex_1()))
            .child(div().flex_none().on_any_mouse_down(|_, _, cx| cx.stop_propagation()).children(control));
        named(div().id(row.key), Role::ListItem, format!("{}, {value}", row.title))
            .aria_selected(picked)
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .rounded(px(radius::GROUP))
            .when(picked, |d| d.bg(c.wash))
            .child(self.watched(row.key))
            .when(cards.is_some(), |d| d.pt(px(6.)))
            .when(lined && cards.is_none(), |d| {
                d.child(div().absolute().top_0().left(px(10.)).right(px(10.)).h(px(1.)).bg(c.line))
            })
            .child(line)
            .children(cards)
            .children(self.under(row, c, cx))
            .on_click(cx.listener(move |this, _, _, cx| match found {
                true => this.go(at, Some(row.key), cx),
                false => this.pick(row.key, cx),
            }))
    }

    /// Запоминает, где настройка нарисована, и прокручивает к ней, когда просили.
    pub(super) fn watched(&self, key: &'static str) -> impl IntoElement + use<> {
        let (drawn, wanted, handle) = (Rc::clone(&self.drawn), Rc::clone(&self.wanted), self.scroll.handle.clone());
        canvas(
            move |bounds, window, cx| {
                drawn.borrow_mut().insert(key, bounds);
                if wanted.get() == Some(key) {
                    wanted.set(None);
                    scroll::reveal(&handle, &ScrollHandle::new(), bounds);
                    window.defer(cx, |window, _| window.refresh());
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// Пометка, чьё это значение, и «вернуть».
    pub(super) fn mark(
        &self,
        row: &'static Row,
        now: &super::seen::Seen,
        c: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let words = match (&now.here, &now.locked) {
            (_, Some(_)) if entry(row).personal() => words::FOR_ALL.to_owned(),
            (None, _) => return None,
            _ if now.idle => words::IDLE.to_owned(),
            _ if self.project => words::only_mark(&self.project_name()),
            _ => words::CHANGED.to_owned(),
        };
        let back = now.here.is_some().then(|| {
            let said = words::back_to(&self.told(row, &now.under));
            let (hover, name) = (c.hl2, format!("{said}, {}", row.title));
            let back = reach(div().id((row.key, 1u32)), Role::Button, name, c.blue.opacity(0.7))
                .flex()
                .size(px(22.))
                .items_center()
                .justify_center()
                .rounded(px(radius::BADGE))
                .hover(move |d| d.bg(hover))
                .child(icon(Icon::Again, 14., c.ink))
                .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, _, cx| this.set(row, None, false, cx)));
            tip::hint(back, &self.shared.tip, vec![said.into()])
        });
        let words = div().text_size(px(size::SMALL)).text_color(c.dim).child(words);
        Some(div().flex().flex_none().items_center().gap(px(2.)).child(words).children(back))
    }

    /// Отказ, вопрос об ослаблении или причина, почему отсюда не поменять.
    pub(super) fn under(&self, row: &'static Row, c: &Theme, cx: &mut Context<Self>) -> Option<Div> {
        let below = div().pl(px(46.)).pr(px(10.)).pb(px(9.));
        match self.said.as_ref().filter(|(key, _)| *key == row.key).map(|(_, said)| said) {
            Some(Said::Refused(why)) => {
                let why = named(div().id((row.key, 2u32)), Role::Alert, why.clone()).child(why.clone());
                Some(below.text_size(px(12.)).text_color(c.youtx).child(why))
            }
            Some(Said::Weakens(value)) => {
                let (name, value) = (self.project_name(), value.clone());
                let asked = words::weakens(self.project.then_some(name.as_str()));
                let keep = Button::new((row.key, 3u32), &self.shared, words::KEEP).small().back(c.yout.opacity(0.12));
                let keep = keep.on_click(cx.listener(|this, _, _, cx| {
                    this.said = None;
                    cx.notify();
                }));
                let weaken = Button::new((row.key, 4u32), &self.shared, words::WEAKEN).small().primary();
                let weaken = weaken.on_click(cx.listener(move |this, _, _, cx| this.set(row, value.clone(), true, cx)));
                let card = named(div().id((row.key, 5u32)), Role::AlertDialog, asked.clone())
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .p(px(10.))
                    .pl(px(15.))
                    .rounded(px(radius::PANEL))
                    .bg(c.you)
                    .text_color(c.yout)
                    .child(div().flex_1().min_w(px(200.)).font_weight(FontWeight::MEDIUM).child(asked))
                    .child(keep)
                    .child(weaken)
                    .on_any_mouse_down(|_, _, cx| cx.stop_propagation());
                Some(below.child(card))
            }
            None => {
                let now = self.seen(row)?;
                if let Some(why) = now.locked.or_else(|| now.idle.then(|| words::STRONGER.into())) {
                    return Some(below.text_size(px(12.)).text_color(c.dim).child(why));
                }
                // Общее значение в этом проекте не видно: у него своё.
                let own = self.own_there(row).filter(|_| !self.project)?;
                let own = words::own_here(&self.project_name(), &self.told(row, &own));
                Some(below.mt(px(-6.)).text_size(px(12.)).child(own))
            }
        }
    }
}
