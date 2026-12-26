//! Свои клавиши действий: сетка в разделе «Терминал» и приём новой клавиши.
use bdvr::settings::Value;
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, KeyDownEvent, Role, div, px};

use super::{Row, Settings, words};
use crate::parts::{named, reach};
use crate::theme::{Theme, radius};

const SERVICE: &str = "Стрелки, Enter, Tab, пробел, h j k l, q и ? служебные, их не переназначить.";

impl Settings {
    /// Клавиши по две в ряд.
    pub(super) fn key_grid(
        &mut self,
        rows: &'static [Row],
        c: &Theme,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut grid = div().flex().flex_col().flex_none().px(px(10.));
        for pair in rows.chunks(2) {
            let mut line = div().flex().items_start().gap(px(36.));
            for row in pair {
                let now = self.seen(row);
                let value = now.as_ref().map(|n| self.told(row, &n.value)).unwrap_or_default();
                let picked = self.picked == Some(row.key);
                let mark = now.as_ref().and_then(|now| self.mark(row, now, c, cx));
                let control = now.as_ref().map(|now| self.control(row, now, c, window, cx));
                let top = div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .h(px(36.))
                    .child(div().flex_1().min_w_0().truncate().child(row.title))
                    .children(mark)
                    .child(div().flex_none().on_any_mouse_down(|_, _, cx| cx.stop_propagation()).children(control));
                // Отказ и вопрос рисуются с отступом строки со значком, в столбце он лишний.
                let under = self.under(row, c, cx).map(|d| d.pl_0().pr_0().mt_0());
                let cell = named(div().id(row.key), Role::ListItem, format!("{}, {value}", row.title))
                    .aria_selected(picked)
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .border_t_1()
                    .border_color(c.line)
                    .when(picked, |d| d.bg(c.wash))
                    .map(|d| self.watched(row.key, d, cx))
                    .child(top)
                    .children(under)
                    .on_click(cx.listener(move |this, _, _, cx| this.pick(row.key, cx)));
                line = line.child(cell);
            }
            // Нечётная не растягивается на весь ряд.
            grid = grid.child(line.children((pair.len() == 1).then(|| div().flex_1())));
        }
        grid.child(div().pt(px(12.)).text_size(px(12.)).text_color(c.dim).child(SERVICE))
    }

    /// Клавиша действия: нажали на неё, и следующая набранная встанет на её место.
    pub(super) fn key_cap(&self, row: &'static Row, value: &Value, c: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let catching = self.catching.is_some_and(|r| r.key == row.key);
        let value = bdvr::words::shown(value);
        let name = match catching {
            true => format!("{}: нажмите клавишу", row.title),
            false => format!("{}: клавиша {value}", row.title),
        };
        let hover = c.hovered(c.win, 0.15);
        reach(div().id((row.key, 6u32)), Role::Button, name, c.blue.opacity(0.7))
            .flex()
            .items_center()
            .justify_center()
            .h(px(26.))
            .min_w(px(30.))
            .px(px(7.))
            .rounded(px(radius::BUTTON_SMALL))
            .bg(if catching { c.blue } else { c.tile2 })
            .text_color(if catching { c.bluet } else { c.ink })
            .when(!catching, |d| d.hover(move |d| d.bg(hover)))
            .font_family("Menlo")
            .text_size(px(12.))
            .font_weight(FontWeight::MEDIUM)
            .child(if catching { "нажмите…".to_owned() } else { value })
            .on_click(cx.listener(move |this, _, window, cx| {
                this.pick(row.key, cx);
                (this.catching, this.said) = (Some(row), None);
                window.focus(&this.focus, cx);
            }))
            .into_any_element()
    }

    /// Новая клавиша действия. Занятую и служебную не берёт настройка и говорит, чья она.
    pub(super) fn catch(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let Some(row) = self.catching else { return };
        let key = &event.keystroke;
        // Сочетание с ⌘ — это команда окну, а не новая клавиша.
        if key.modifiers.platform || key.modifiers.control {
            self.catching = None;
            return cx.notify();
        }
        cx.stop_propagation();
        let typed = match key.key.as_str() {
            "escape" => None,
            "enter" | "tab" | "up" | "down" | "left" | "right" => {
                self.catching = None;
                return self.refuse(row.key, words::SERVICE_KEY, cx);
            }
            "space" => Some(" ".to_owned()),
            name => {
                let typed = key.key_char.clone().filter(|c| c.chars().count() == 1).or_else(|| {
                    let c = (name.chars().count() == 1).then(|| name.to_owned())?;
                    Some(if key.modifiers.shift { c.to_uppercase() } else { c })
                });
                // Shift и F-клавиши сами по себе ничего не набирают: ждём дальше.
                let Some(typed) = typed else { return };
                Some(typed)
            }
        };
        self.catching = None;
        cx.notify();
        let now = self.seen(row).map(|now| bdvr::words::shown(&now.value));
        if let Some(typed) = typed.filter(|t| now.as_ref() != Some(t)) {
            self.set_text(row, &typed, cx);
        }
    }
}
