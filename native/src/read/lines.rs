//! Справа в листе: путь файла, «Прочитал» и строки с номерами. Рисуются только видимые.
use std::rc::Rc;

use bdvr_desk::diff::{Line, Lines};
use gpui::prelude::*;
use gpui::{Context, Div, ListHorizontalSizingBehavior, div, px, uniform_list};

use super::{Sheet, words};
use crate::parts::{Button, Scroll};
use crate::theme::{Theme, size};

const ROW: f32 = 20.;
const NUMBER: f32 = 42.;
const SIGN: f32 = 16.;

/// Одна строка. Добавленное и убранное различают и знак, и цвет.
fn row(line: &Line, c: Theme) -> Div {
    let hunk = line.sign == '@';
    let number = line.new.or(line.old).map(|n| n.to_string()).unwrap_or_default();
    let (sign, color, back) = match line.sign {
        '+' => ("+", c.bluetx, Some(c.bluesoft)),
        '-' => ("−", c.youtx, Some(c.yousoft)),
        '@' => ("⋯", c.dim, None),
        _ => ("", c.dim, None),
    };
    div()
        .flex()
        .h(px(ROW))
        .min_w_full()
        .whitespace_nowrap()
        .when_some(back, |d, back| d.bg(back))
        .child(div().flex_none().w(px(NUMBER)).pr(px(9.)).text_right().text_color(c.dim).child(number))
        .child(div().flex_none().w(px(SIGN)).text_color(color).child(sign))
        .child(div().flex_none().pr(px(12.)).when(hunk, |d| d.text_color(c.dim)).child(line.text.clone()))
}

impl Sheet {
    pub(super) fn code(&self, c: Theme, cx: &mut Context<Self>) -> Div {
        let pane = div().flex().flex_col().flex_1().min_w_0().h_full().bg(c.pop);
        let Some(review) = &self.review else { return pane };
        let Some(file) = review.files.iter().find(|f| Some(f.path.as_str()) == self.picked()) else { return pane };
        let mut top = div().flex().flex_none().items_center().gap(px(8.)).min_h(px(40.)).pl(px(16.)).pr(px(10.)).child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .font_family("Menlo")
                .text_size(px(12.))
                .text_color(c.dim)
                .child(words::path(file)),
        );
        if file.place.is_some() {
            top = top.child(if file.read {
                div().text_size(px(size::SMALL)).text_color(c.dim).child(words::DONE).into_any_element()
            } else {
                let busy = self.inspector.read(cx).busy(&self.issue);
                Button::new("mark", &self.shared, words::READ)
                    .small()
                    .busy(busy.as_deref() == Some(format!("read:{}", file.key).as_str()))
                    .disabled(busy.is_some() || !self.seen(&file.path, &review.tip))
                    .on_click(cx.listener(|this, _, _, cx| this.mark(cx)))
                    .into_any_element()
            });
        }
        let shown = self.shown.as_ref().filter(|s| s.path == file.path);
        let lines = shown.and_then(|s| s.lines.as_ref());
        let note = |words: String, color| div().px(px(16.)).py(px(8.)).text_color(color).child(words);
        match lines {
            None => pane.child(top).child(note(words::READING.to_owned(), c.dim)),
            Some(Err(why)) => pane.child(top).child(note(why.clone(), c.youtx)),
            Some(Ok(lines)) if lines.lines.is_empty() => pane.child(top).child(note(words::NO_LINES.to_owned(), c.dim)),
            Some(Ok(lines)) => pane
                .child(top)
                .child(self.list(lines, shown.and_then(|s| s.longest), c))
                .children(lines.cut.then(|| note(words::CUT.to_owned(), c.dim))),
        }
    }

    fn list(&self, lines: &Rc<Lines>, longest: Option<usize>, c: Theme) -> Div {
        let all = Rc::clone(lines);
        let list = uniform_list("read-lines", lines.lines.len(), move |shown, _, _| {
            all.lines[shown].iter().map(|line| row(line, c)).collect()
        })
        .with_width_from_item(longest)
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
        .track_scroll(&self.scroll)
        .size_full()
        .font_family("Menlo")
        .text_size(px(12.))
        .line_height(px(ROW));
        let bar = Scroll::of(self.scroll.0.borrow().base_handle.clone()).bar(&c);
        div().relative().flex_1().min_h_0().child(list).child(bar)
    }
}
