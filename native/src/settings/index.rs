//! Все ключи раздела «Файл»: значение каждого и переход к его строке.
use bdvr::settings::{Entry, Layer, Origin, Section as Part, TABLE, Value, resolve};
use bdvr_desk::settings::Files;
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, Role, Stateful, div, px};

use super::{Control, Row, Settings, words};
use crate::parts::{named, reach};
use crate::theme::{Theme, size};

/// Порядок разделов в двух столбцах ключей.
const COLUMNS: [&[Part]; 2] = [
    &[Part::Queue, Part::Stops, Part::Git, Part::Tasks, Part::Models, Part::Effort, Part::Advisor, Part::Rate],
    &[Part::Review, Part::Checks, Part::Found, Part::Clean, Part::Session, Part::Ui, Part::Window, Part::Keys],
];

impl Settings {
    fn row_of(&self, key: &str) -> Option<(usize, &'static Row)> {
        self.sections
            .iter()
            .enumerate()
            .find_map(|(at, s)| s.groups.iter().flat_map(|g| g.rows).find(|r| r.key == key).map(|row| (at, row)))
    }

    /// Значение теми же словами, что в строке настройки.
    fn worded(&self, entry: &Entry, value: &Value) -> String {
        match self.row_of(entry.key) {
            Some((_, row)) => match (row.control, value) {
                (Control::Words(none), Value::Unset) => none.into(),
                _ => self.told(row, value),
            },
            None if *value == Value::Unset => words::unset(entry.key).into(),
            None if entry.key.ends_with("_minutes") => format!("{}\u{a0}мин", bdvr::words::shown(value)),
            None => bdvr::words::shown(value),
        }
    }

    pub(super) fn keys_list(&self, files: &Files, c: &Theme, cx: &mut Context<Self>) -> Div {
        let layers: Vec<Layer> =
            files.layers.iter().filter(|l| self.project || l.origin() != Origin::Project).cloned().collect();
        let changed = TABLE.iter().filter(|e| resolve(e, &layers).1 != Origin::Default).count();
        let all = words::all_keys(TABLE.len());
        let head = div()
            .flex()
            .flex_wrap()
            .justify_between()
            .gap(px(8.))
            .child(named(div().id("all-keys"), Role::Heading, all.clone()).font_weight(FontWeight::SEMIBOLD).child(all))
            .child(
                named(div().id("changed-keys"), Role::Label, words::changed(changed))
                    .text_size(px(12.))
                    .text_color(c.dim)
                    .child(words::changed(changed)),
            );
        let columns = COLUMNS.map(|parts| {
            let groups = parts.iter().map(|&part| {
                let entries = TABLE.iter().filter(move |e| e.section == part);
                let lines: Vec<AnyElement> = entries.map(|e| self.key_line(e, &layers, c, cx)).collect();
                let title = bdvr::words::section(part);
                div()
                    .flex()
                    .flex_col()
                    .pb(px(18.))
                    .child(div().pb(px(6.)).text_size(px(size::SMALL)).font_weight(FontWeight::SEMIBOLD).child(title))
                    .children(lines)
            });
            div().flex().flex_col().flex_1().min_w(px(250.)).children(groups)
        });
        div()
            .flex()
            .flex_col()
            .pt(px(20.))
            .gap(px(12.))
            .child(head)
            .child(div().flex().flex_wrap().items_start().gap_x(px(34.)).children(columns))
    }

    fn key_line(&self, entry: &'static Entry, layers: &[Layer], c: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let (value, origin) = resolve(entry, layers);
        let value = self.worded(entry, &value);
        let changed = origin != Origin::Default;
        let name = format!("{}: {value}", entry.key);
        let found = self.row_of(entry.key);
        let line: Stateful<Div> = div().id(entry.key);
        // У части ключей своей строки в окне нет: вести некуда.
        let line = match found {
            Some((at, row)) => reach(line, Role::Button, name, c.blue.opacity(0.7))
                .cursor_pointer()
                .hover(|d| d.bg(c.hl))
                .on_click(cx.listener(move |this, _, _, cx| this.go(at, Some(row.key), cx))),
            None => named(line, Role::Label, name),
        };
        line.flex()
            .justify_between()
            .items_center()
            .gap(px(10.))
            .h(px(23.))
            .child(div().flex_none().font_family("Menlo").text_size(px(10.6)).child(entry.key))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(size::SMALL))
                    .map(|d| match changed {
                        true => d.font_weight(FontWeight::SEMIBOLD),
                        false => d.text_color(c.dim),
                    })
                    .child(value),
            )
            .into_any_element()
    }
}
