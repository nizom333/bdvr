//! Верх и низ листа: название с «Открыть в редакторе» и «Осталось прочитать» с «Влить».
use crate::parts::reach;
use bdvr_desk::diff::{Kind, Mark, Review};
use gpui::prelude::*;
use gpui::{Context, FontWeight, Role, div, px};

use super::{Sheet, words};
use crate::inspector::Subject;
use crate::parts::{Button, Icon};
use crate::theme::Theme;

impl Sheet {
    pub(super) fn header(&self, c: Theme, title: String, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let dot = |color| div().size(px(12.)).rounded_full().bg(color);
        let close = dot(gpui::rgb(0xff5f57).into()).id("close");
        let close = reach(close, Role::Button, words::CLOSE, c.blue.opacity(0.7))
            .cursor_pointer()
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        let file = self
            .review
            .as_ref()
            .and_then(|r| r.files.iter().find(|f| Some(f.path.as_str()) == self.picked()).zip(r.editor));
        let editor = file.filter(|(f, _)| f.kind != Kind::Deleted).map(|(f, editor)| {
            let (issue, path, line) = (self.issue.clone(), f.path.clone(), first_line(f.place.as_ref()));
            let inspector = self.inspector.clone();
            Button::new("editor", &self.shared, words::open_in(editor)).icon(Icon::Ide).small().on_click(
                move |_, _, cx| {
                    inspector.update(cx, |inspector, cx| inspector.open_at(issue.clone(), path.clone(), line, cx));
                },
            )
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .h(px(44.))
            .pl(px(15.))
            .pr(px(10.))
            .child(close)
            .child(dot(c.tile2))
            .child(dot(c.tile2))
            .child(div().flex_1().min_w_0().truncate().pl(px(10.)).font_weight(FontWeight::SEMIBOLD).child(title))
            .children(editor)
    }

    /// Низ листа у того, что ждёт слияния: сколько осталось и «Влить».
    pub(super) fn footer(
        &self,
        c: Theme,
        subject: &Subject,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let merge = subject.merge?;
        let inspector = self.inspector.read(cx);
        // Коммит — только из того, что инспектор прочитал сейчас: показанное раньше не вливают.
        let current = inspector.current(&subject.issue, subject.since);
        let left = current.or(self.review.as_deref()).map(unread);
        let tip = current.filter(|r| unread(r) == 0 && merge).map(|r| r.tip.clone());
        let busy = inspector.busy(&subject.issue);
        let trouble = inspector.trouble(&subject.issue);
        let words = match (&trouble, left) {
            (Some(why), _) => why.to_string(),
            (None, None) => String::new(),
            (None, Some(0)) => words::ALL_READ.to_owned(),
            (None, Some(n)) => words::left(n),
        };
        let (since, to) = (subject.since, self.inspector.clone());
        let land = Button::new("sheet-land", &self.shared, crate::inspector::pass(subject.pass))
            .icon(Icon::Ok)
            .primary()
            .large()
            .busy(busy.as_deref() == Some("land"))
            .disabled(tip.is_none() || busy.is_some())
            .on_click(move |_, _, cx| {
                let Some(tip) = tip.clone() else { return };
                to.update(cx, |inspector, cx| inspector.approve(tip, since, cx));
            });
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(12.))
                .min_h(px(53.))
                .pl(px(16.))
                .pr(px(12.))
                .border_t_1()
                .border_color(c.line)
                .child(
                    div().flex_1().min_w_0().text_color(if trouble.is_some() { c.youtx } else { c.dim }).child(words),
                )
                .child(land),
        )
    }
}

fn unread(review: &Review) -> usize {
    review.files.iter().filter(|f| f.place.is_some() && !f.read).count()
}

/// Первая строка места: на ней открывается редактор.
fn first_line(mark: Option<&Mark>) -> u32 {
    let lines = mark.and_then(|m| m.lines.as_deref()).unwrap_or_default();
    lines.split(|c: char| !c.is_ascii_digit()).find_map(|n| n.parse().ok()).unwrap_or(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bdvr_desk::diff::Rule;

    #[test]
    fn the_editor_opens_on_the_first_line_of_the_place() {
        let mark = |lines: Option<&str>| Mark { rule: Rule::Advised, why: None, lines: lines.map(str::to_owned) };
        assert_eq!(first_line(Some(&mark(Some("12-18")))), 12);
        assert_eq!(first_line(Some(&mark(Some("40, 52-60")))), 40);
        assert_eq!(first_line(Some(&mark(None))), 1);
        assert_eq!(first_line(None), 1);
    }
}
