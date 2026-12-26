//! Шаг: «−», значение и «+».
use bdvr::settings::Value;
use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, div, px};

use super::controls::TALL;
use super::edit::entry;
use super::seen::Seen;
use super::{Control, Row, Settings, words};
use crate::parts::{Button, Icon};
use crate::theme::{Theme, radius};

impl Settings {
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
        let value = div().flex().min_w(px(88.)).px(px(4.)).gap(px(4.)).font_weight(FontWeight::MEDIUM);
        let Control::Step { unit, .. } = row.control else { unreachable!("шаг только у шага") };
        let said = match now.value {
            Value::Int(n) => n.to_string(),
            _ => self.told(row, &now.value),
        };
        let dim = |words: &'static str| div().font_weight(FontWeight::NORMAL).text_color(c.dim).child(words);
        let value = value
            .children((unit == "$").then(|| dim(unit)))
            .child(div().flex_1().text_right().child(said))
            .children((unit != "$" && !unit.is_empty() && matches!(now.value, Value::Int(_))).then(|| dim(unit)));
        div()
            .flex()
            .items_center()
            .h(px(TALL))
            .rounded(px(radius::BUTTON_SMALL))
            .bg(c.tile2)
            .child(button(6, false, cx))
            .child(value)
            .child(button(7, true, cx))
            .into_any_element()
    }
}
