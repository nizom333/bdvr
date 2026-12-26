//! Слева в листе: что прочитать самому, с причиной, и что проверила программа.
use crate::parts::reach;
use bdvr_desk::diff::File;
use gpui::prelude::*;
use gpui::{Context, Div, ElementId, FontWeight, Role, Stateful, div, px};

use super::{Sheet, words};
use crate::parts::{Icon, icon};
use crate::theme::{Theme, radius, size};

const WIDTH: f32 = 236.;

impl Sheet {
    pub(super) fn files(&self, c: Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let mut list = div()
            .id("read-files")
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(2.))
            .w(px(WIDTH))
            .h_full()
            .overflow_y_scroll()
            .p(px(8.))
            .bg(c.side);
        let Some(review) = &self.review else { return list };
        let head = |glyph: Icon, name: &'static str, color| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(7.))
                .px(px(9.))
                .py(px(4.))
                .text_size(px(size::SMALL))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color)
                .child(icon(glyph, 13., color))
                .child(name)
        };
        // Файлы, что читать самому, приходят первыми: порядок тот же, по которому ходят стрелки.
        type Rows<'a> = Vec<(usize, &'a File)>;
        let (yours, checked): (Rows, Rows) = review.files.iter().enumerate().partition(|(_, f)| f.place.is_some());
        if !yours.is_empty() {
            list = list.child(head(Icon::Show, words::YOURSELF, c.youtx));
        }
        list = list.children(yours.into_iter().map(|(i, file)| self.file(i, file, c, cx)));
        if !checked.is_empty() {
            list = list.child(head(Icon::Final, words::CHECKED, c.dim).mt(px(8.)));
        }
        list.children(checked.into_iter().map(|(i, file)| self.file(i, file, c, cx)))
    }

    fn file(&self, i: usize, file: &File, c: Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let picked = self.picked() == Some(file.path.as_str());
        let path = file.path.clone();
        let name = file.path.rsplit('/').next().unwrap_or(&file.path).to_owned();
        let (ink, dim) = if picked { (c.btnt, c.btnt.opacity(0.75)) } else { (c.ink, c.dim) };
        let title = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(name))
            .children((file.place.is_some() && file.read).then(|| icon(Icon::Ok, 13., ink)));
        let sum = div().flex_none().text_color(dim).child(format!("+{} −{}", file.added, file.removed));
        let body = match &file.place {
            Some(mark) => div().child(title).child(
                div()
                    .text_size(px(size::SMALL))
                    .line_height(px(size::SMALL_LINE))
                    .text_color(dim)
                    .child(words::reason(mark).to_owned()),
            ),
            None => div().flex().gap(px(8.)).child(div().flex_1().min_w_0().child(title)).child(sum),
        };
        let row = div().id(ElementId::from(("file", i)));
        reach(row, Role::Button, file.path.clone(), c.blue.opacity(0.7))
            .aria_selected(picked)
            .flex_none()
            .px(px(9.))
            .py(px(6.))
            .rounded(px(radius::CARD))
            .text_color(ink)
            .cursor_pointer()
            .when(picked, |d| d.bg(c.btn))
            .when(!picked, |d| d.hover(|d| d.bg(c.hovered(c.side, 0.06))))
            .child(body)
            .on_click(cx.listener(move |this, _, _, cx| this.pick(path.clone(), cx)))
    }
}
