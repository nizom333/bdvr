//! Шаг: «−», значение и «+».
use std::rc::Rc;

use bdvr::settings::Value;
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, SharedString, div, px};

use super::controls::TALL;
use super::edit::entry;
use super::seen::Seen;
use super::{Control, Row, Settings, words};
use crate::parts::{Button, Icon};
use crate::theme::{Theme, radius};

/// Что делает «−» или «+»; `None` — дальше некуда.
pub(super) type Press = Option<Rc<dyn Fn(&mut Settings, &mut Context<Settings>)>>;

impl Settings {
    /// «−», значение и «+» под общим именем `title`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn stepper(
        &self,
        id: &'static str,
        title: &str,
        value: Div,
        down: Press,
        up: Press,
        c: &Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let button = |n: u32, glyph: Icon, name: SharedString, press: Press, cx: &mut Context<Self>| {
            Button::new((id, n), &self.shared, "").icon(glyph).name(name).small().disabled(press.is_none()).on_click(
                cx.listener(move |this, _, _, cx| {
                    if let Some(press) = &press {
                        press(this, cx);
                    }
                }),
            )
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(TALL))
            .rounded(px(radius::BUTTON_SMALL))
            .bg(c.tile2)
            .child(button(6, Icon::Less, words::less(title).into(), down, cx))
            .child(value.flex().min_w(px(88.)).px(px(4.)).gap(px(4.)).font_weight(FontWeight::MEDIUM))
            .child(button(7, Icon::Plus, words::more(title).into(), up, cx))
    }

    fn press(row: &'static Row, next: Option<Option<Value>>) -> Press {
        let next = next?;
        Some(Rc::new(move |this: &mut Self, cx: &mut Context<Self>| this.set(row, next.clone(), false, cx)))
    }

    /// Раз в сколько эпиков: шаг по одному, ноль — никогда.
    pub(super) fn every(&self, row: &'static Row, now: &Seen, c: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let n = now.value.int().unwrap_or_default();
        let to = |n: u32| Self::press(row, Some(Some(Value::Int(n))));
        let down = n.checked_sub(1).and_then(to);
        let value = div().child(div().flex_1().text_center().child(words::every(n)));
        self.stepper(row.key, row.title, value, down, to(n.saturating_add(1)), c, cx).into_any_element()
    }

    /// `steps` — на сколько шаг, с чего начать незаданное и можно ли «−» вернуться к незаданному.
    pub(super) fn step(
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
            // Ниже наименьшего — незаданное, если к нему есть дорога.
            entry.parse(&next.to_string()).ok().map(Some).or_else(|| (back && !up).then_some(None))
        };
        let Control::Step { unit, .. } = row.control else { unreachable!("шаг только у шага") };
        let said = match now.value {
            Value::Int(n) => n.to_string(),
            _ => self.told(row, &now.value),
        };
        let dim = |words: &'static str| div().font_weight(FontWeight::NORMAL).text_color(c.dim).child(words);
        let value = div()
            .children((unit == "$").then(|| dim(unit)))
            .child(div().flex_1().text_right().child(said))
            .children((unit != "$" && !unit.is_empty() && matches!(now.value, Value::Int(_))).then(|| dim(unit)));
        let (down, up) = (Self::press(row, to(false)), Self::press(row, to(true)));
        self.stepper(row.key, row.title, value, down, up, c, cx).into_any_element()
    }
}
