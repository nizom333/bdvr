//! Чем меняют значение: переключатель, отрезки, список, шаг, текст и слова.
use std::cell::Cell;
use std::rc::Rc;

use bdvr::settings::Value;
use gpui::prelude::*;
use gpui::{AnyElement, Bounds, ClickEvent, Context, Div, Focusable, FontWeight, Role, Window, canvas, div, px};

use super::edit::entry;
use super::seen::Seen;
use super::{Control, Row, Settings, words};
use crate::parts::{Button, Icon, Item, Place, Segmented, Switch, icon, menu, reach};
use crate::theme::{Theme, radius};

/// Высота выбора из списка, поля и шага.
const TALL: f32 = 26.;

impl Settings {
    /// Значение словами строки: «модель аккаунта», а не `account`.
    pub(super) fn told(&self, row: &Row, value: &Value) -> String {
        let text = match value {
            Value::Unset => {
                return match row.control {
                    Control::Step { unset, .. } if !unset.is_empty() => unset.into(),
                    _ => words::NOT_SET.into(),
                };
            }
            value => bdvr::words::shown(value),
        };
        match row.control {
            Control::Segments(names) | Control::Select(names) | Control::Effort(names) => {
                names.iter().find(|(v, _)| *v == text).map_or(text, |(_, name)| (*name).to_owned())
            }
            Control::Cards(names) => names.iter().find(|n| n.0 == text).map_or(text, |n| n.1.to_owned()),
            Control::Step { unit, .. } if !unit.is_empty() => format!("{text}\u{a0}{unit}"),
            _ => text,
        }
    }

    pub(super) fn control(
        &mut self,
        row: &'static Row,
        now: &Seen,
        c: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if now.locked.is_some() {
            let value = div().max_w(px(240.)).truncate().child(self.told(row, &now.value));
            let line = div().flex().items_center().gap(px(6.)).text_color(c.dim);
            return line.child(icon(Icon::Lock, 13., c.dim)).child(value).into_any_element();
        }
        let this = cx.entity();
        let shown = bdvr::words::shown(&now.value);
        match row.control {
            Control::Switch => Switch::new(row.key, &self.shared, row.title, now.value == Value::Bool(true))
                .on_change(move |on, _, cx| {
                    this.update(cx, |this, cx| this.set(row, Some(Value::Bool(on)), false, cx));
                })
                .into_any_element(),
            Control::Segments(all) => {
                let chosen = all.iter().position(|(v, _)| *v == shown).unwrap_or(usize::MAX);
                let mut parts = Segmented::new(row.key, &self.shared, chosen).roomy();
                for (_, name) in all {
                    parts = parts.choice(*name, None).called(format!("{}: {name}", row.title));
                }
                parts
                    .on_pick(move |i, _, cx| this.update(cx, |this, cx| this.set_text(row, all[i].0, cx)))
                    .into_any_element()
            }
            Control::Select(_) | Control::Effort(_) if self.naming == Some(row.key) => {
                self.typing(row, 180., c, window, cx)
            }
            Control::Select(_) | Control::Effort(_) => self.select(row, now, c, cx),
            // Карточки строка рисует под собой сама.
            Control::Cards(_) => div().into_any_element(),
            Control::Step { by, from, unset, .. } => self.step(row, now, (by, from, !unset.is_empty()), c, cx),
            Control::Text(_) => self.typing(row, 240., c, window, cx),
            Control::Words(_) => self.words(row, now, c, window, cx),
        }
    }

    fn typing(
        &mut self,
        row: &'static Row,
        wide: f32,
        c: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let input = self.field(row, window, cx);
        let on = input.focus_handle(cx).is_focused(window);
        div()
            .w(px(wide))
            .max_w_full()
            .px(px(9.))
            .py(px(3.))
            .rounded(px(radius::BUTTON_SMALL))
            .border_1()
            .border_color(if on { c.blue } else { c.tile2 })
            .bg(c.tile2)
            .child(input)
            .into_any_element()
    }

    fn select(&self, row: &'static Row, now: &Seen, c: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let entry = entry(row);
        let options = entry.options();
        let chosen = bdvr::words::shown(&now.value);
        let mut names: Vec<(String, bool)> =
            options.iter().map(|o| (self.told(row, &Value::Text((*o).into())), *o == chosen)).collect();
        // Набранное раньше имя видно и в списке: иначе в нём не было бы выбранного.
        if entry.free() && now.value != Value::Unset && !names.iter().any(|n| n.1) {
            names.push((chosen, true));
        }
        let at: Rc<Cell<Bounds<gpui::Pixels>>> = Rc::clone(self.selects.borrow_mut().entry(row.key).or_default());
        let seen = Rc::clone(&at);
        let said = self.told(row, &now.value);
        let (free, count) = (entry.free(), options.len());
        let open = cx.listener(move |this: &mut Self, _: &ClickEvent, window, cx| {
            this.pick(row.key, cx);
            let mut items: Vec<Item> = names.iter().map(|(w, on)| Item::new(w.clone()).chosen(*on)).collect();
            let own = items.len();
            if free {
                items.push(Item::new(words::OWN).line());
            }
            let (settings, options) = (cx.entity(), options.clone());
            let take = move |i: usize, window: &mut Window, cx: &mut gpui::App| {
                settings.update(cx, |this, cx| match i {
                    i if i < count => this.set_text(row, options[i], cx),
                    i if i == own => this.name_own(row, window, cx),
                    _ => {}
                });
            };
            menu(&this.shared, Place::Under(at.get()), items, take, window, cx);
        });
        // «По таблице» и «уровень модели» — не сила: черт им не из чего взять.
        let shown = bdvr::words::shown(&now.value);
        let bars = matches!(row.control, Control::Effort(_)).then(|| bars(&shown, c)).flatten();
        let hover = c.hovered(c.win, 0.15);
        reach(div().id(row.key), Role::ComboBox, format!("{}: {said}", row.title), c.blue.opacity(0.7))
            .relative()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .h(px(TALL))
            .min_w(px(118.))
            .max_w(px(260.))
            .pl(px(10.))
            .pr(px(7.))
            .rounded(px(radius::BUTTON_SMALL))
            .bg(c.tile2)
            .hover(move |d| d.bg(hover))
            .font_weight(FontWeight::MEDIUM)
            .child(canvas(move |b, _, _| seen.set(b), |_, _, _, _| {}).absolute().top_0().left_0().size_full())
            .children(bars)
            .child(div().flex_1().min_w_0().truncate().child(said))
            .child(icon(Icon::Chevron, 14., c.dim))
            .on_click(open)
            .into_any_element()
    }

    /// Вместо списка — поле для полного имени.
    fn name_own(&mut self, row: &'static Row, window: &mut Window, cx: &mut Context<Self>) {
        self.fields.remove(row.key);
        self.naming = Some(row.key);
        let input = self.field(row, window, cx);
        window.focus(&input.focus_handle(cx), cx);
        cx.notify();
    }

    /// `steps` — на сколько шаг, с чего начать незаданное и можно ли «−» вернуться к незаданному.
    fn step(
        &self,
        row: &'static Row,
        now: &Seen,
        (by, from, back): (u32, u32, bool),
        c: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let entry = entry(row);
        // `Some(None)` — убрать настройку, `None` — дальше некуда.
        let to = |up: bool| {
            let next = match now.value {
                Value::Unset if back && !up => return None,
                Value::Int(n) if back && !up && n <= by => return Some(None),
                Value::Int(n) if up => n.saturating_add(by),
                // Последний шаг вниз короче: с 3 по пяти — на 1, а не в отказ.
                Value::Int(n) if n > by => n - by,
                Value::Int(n) if n > 1 => 1,
                Value::Int(1) if !up => 0,
                Value::Int(_) => return None,
                _ => from,
            };
            entry.parse(&next.to_string()).ok().map(Some)
        };
        let button = |id: u32, up: bool, cx: &mut Context<Self>| {
            let (glyph, name) =
                if up { (Icon::Plus, words::more(row.title)) } else { (Icon::Less, words::less(row.title)) };
            let next = to(up);
            Button::new((row.key, id), &self.shared, "")
                .icon(glyph)
                .name(name)
                .small()
                .disabled(next.is_none())
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(next) = next.clone() {
                        this.set(row, next, false, cx);
                    }
                }))
        };
        let value = div().min_w(px(88.)).pr(px(4.)).text_right().font_weight(FontWeight::MEDIUM);
        div()
            .flex()
            .items_center()
            .h(px(TALL))
            .rounded(px(radius::BUTTON_SMALL))
            .bg(c.tile2)
            .child(button(6, false, cx))
            .child(value.child(self.told(row, &now.value)))
            .child(button(7, true, cx))
            .into_any_element()
    }

    fn words(
        &mut self,
        row: &'static Row,
        now: &Seen,
        c: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let text = if let Value::Text(text) = &now.value { text.to_string() } else { String::new() };
        let all: Vec<String> = text.split(',').filter(|w| !w.is_empty()).map(str::to_owned).collect();
        let wide = if all.is_empty() { 240. } else { 130. };
        let chips = all.iter().enumerate().map(|(i, word)| {
            let rest: Vec<String> = all.iter().filter(|w| *w != word).cloned().collect();
            let drop = cx.listener(move |this: &mut Self, _: &ClickEvent, _, cx| match rest.is_empty() {
                // Пустого списка у настройки не бывает: последнее слово убирает её саму.
                true => this.set(row, None, false, cx),
                false => this.set_text(row, &rest.join(","), cx),
            });
            self.chip((row.key, 10 + i as u32), word, c, drop)
        });
        let chips: Vec<_> = chips.collect();
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_end()
            .gap(px(5.))
            .max_w(px(320.))
            .children(chips)
            .child(self.typing(row, wide, c, window, cx))
            .into_any_element()
    }

    /// Слово списка с крестиком.
    pub(super) fn chip(
        &self,
        id: (&'static str, u32),
        word: &str,
        c: &Theme,
        drop: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
    ) -> Div {
        let cross = reach(div().id(id), Role::Button, words::remove(word), c.blue.opacity(0.7))
            .p(px(2.))
            .rounded(px(radius::BADGE))
            .child(icon(Icon::X, 11., c.dim))
            .on_click(drop);
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .h(px(22.))
            .pl(px(8.))
            .pr(px(4.))
            .rounded(px(radius::BADGE))
            .bg(c.tile2)
            .text_size(px(12.))
            .child(word.to_owned())
            .child(cross)
    }
}

/// Пять черт: сколько из них тёмных, столько и силы.
fn bars(value: &str, c: &Theme) -> Option<Div> {
    let level = ["low", "medium", "high", "xhigh", "max"].iter().position(|v| *v == value)? + 1;
    let bars = (0..5).map(|i| {
        let ink = if i < level { c.ink } else { c.ink.opacity(0.24) };
        div().w(px(3.)).h(px(6. + 2. * i as f32)).rounded(px(1.)).bg(ink)
    });
    Some(div().flex().flex_none().items_end().gap(px(2.)).children(bars))
}
