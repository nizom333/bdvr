//! Внизу о выбранной строке: что она делает, когда подействует, откуда значение и какой командой его поменять.
use bdvr::settings::{self, Origin, Value};
use gpui::prelude::*;
use gpui::{ClipboardItem, Div, FontWeight, HighlightStyle, Role, StyledText, div, px};

use super::edit::entry;
use super::seen::command;
use super::{Row, Settings, words};
use crate::parts::{Icon, icon, named, reach, tip};
use crate::theme::{Theme, radius, size};

/// Одна ступень: чьё значение, какое и действует ли оно.
struct Rung {
    whose: String,
    value: String,
    acts: bool,
}

impl Settings {
    pub(super) fn foot(&self, row: &'static Row, c: &Theme) -> Option<Div> {
        let now = self.seen(row)?;
        let why = format!("{}. {}", row.title, row.why);
        let bold = HighlightStyle { font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() };
        let why = StyledText::new(why).with_highlights([(0..row.title.len() + 1, bold)]);
        let small = || div().text_size(px(size::SMALL)).line_height(px(size::SMALL_LINE)).text_color(c.dim);
        let mut effect = vec![words::when(row.when).to_owned()];
        if !self.project
            && let Some(own) = self.own_there(row)
        {
            effect.push(words::own_there(&self.project_name(), &self.told(row, &own)));
        }
        if self.project && entry(row).only_stronger && now.locked.is_none() && !now.idle {
            effect.push(words::STRONGER.into());
        }
        if entry(row).personal() && !self.project {
            effect.push(words::PERSONAL.into());
        }
        let line = command(entry(row), now.here.as_ref(), self.project);
        let (copied, hover) = (line.clone(), c.ink);
        let copy = reach(div().id("command"), Role::Button, words::COPY, c.blue.opacity(0.7))
            .flex()
            .items_center()
            .gap(px(7.))
            .max_w_full()
            .rounded(px(radius::END))
            .hover(move |d| d.text_color(hover))
            .font_family("Menlo")
            .child(div().min_w_0().truncate().child(line))
            .child(icon(Icon::Copy, 12., c.dim))
            .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(copied.clone())));
        let copy = tip::hint(copy, &self.shared.tip, vec![words::COPY.into()]);
        let text = div()
            .flex_1()
            .min_w_0()
            .child(why)
            .child(small().pt(px(3.)).child(effect.join(" ")))
            .child(small().flex().pt(px(7.)).child(copy));
        Some(
            div()
                .flex()
                .flex_none()
                .items_start()
                .gap(px(22.))
                .min_h(px(116.))
                .p(px(10.))
                .pl(px(14.))
                .rounded(px(radius::FOOT))
                .bg(c.tile)
                .child(text)
                .child(self.ladder(row, c)),
        )
    }

    /// Своё значение проекта, из-за которого общее в нём не видно.
    pub(super) fn own_there(&self, row: &Row) -> Option<Value> {
        let (value, origin) = settings::resolve(entry(row), &self.files.as_ref()?.layers);
        (origin == Origin::Project).then_some(value)
    }

    fn rungs(&self, row: &Row) -> Vec<Rung> {
        let (entry, Some(files)) = (entry(row), &self.files) else { return Vec::new() };
        let acting = settings::resolve(entry, &files.layers).1;
        let told = |value: Option<Value>| value.map_or_else(|| words::NOT_SET.into(), |v| self.told(row, &v));
        let of = |origin| settings::written(&files.layers, origin, entry);
        let rung = |whose: String, value: String, origin| Rung { whose, value, acts: acting == origin };
        let own = of(Origin::Project);
        let own = (self.project || own.is_some()).then(|| {
            let value = if entry.personal() { words::NEVER.into() } else { told(own) };
            rung(words::only(&self.project_name()), value, Origin::Project)
        });
        let person = rung(words::EVERYWHERE.into(), told(of(Origin::Person)), Origin::Person);
        let default = settings::resolve(entry, &[]).0;
        let default = rung(words::DEFAULT.into(), self.told(row, &default), Origin::Default);
        own.into_iter().chain([person, default]).collect()
    }

    fn ladder(&self, row: &Row, c: &Theme) -> Div {
        let rungs = self.rungs(row).into_iter().map(|r| {
            let (back, ink) = if r.acts { (c.btn, c.btnt) } else { (c.seg, c.ink) };
            named(div().id(r.whose.clone()), Role::ListItem, format!("{}, {}", r.whose, r.value))
                .aria_selected(r.acts)
                .max_w(px(130.))
                .px(px(9.))
                .py(px(4.))
                .rounded(px(if r.acts { radius::BUTTON } else { radius::END }))
                .bg(back)
                .text_color(ink)
                .text_size(px(size::SMALL))
                .line_height(px(size::SMALL_LINE))
                .child(div().truncate().child(r.whose))
                .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(r.value))
        });
        div().flex().flex_none().gap(px(3.)).children(rungs)
    }
}
