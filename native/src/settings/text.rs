//! Блок файла настроек: путь, кнопки и текст — с подсветкой или в поле правки.
use std::path::{Path, PathBuf};

use bdvr::config;
use bdvr_desk::settings::Files;
use gpui::prelude::*;
use gpui::{ClipboardItem, Context, Div, FontWeight, HighlightStyle, Role, StyledText, div, px};

use super::file::{EMPTY, Open};
use super::json::{self, Tone};
use super::{Settings, words};
use crate::parts::{Button, Icon, named};
use crate::theme::{Theme, radius};

fn path_of(home: &Path, project: &Path, shared: bool) -> Option<PathBuf> {
    match shared {
        true => config::project(project).ok(),
        false => Some(config::person(home)),
    }
}

impl Settings {
    pub(super) fn text_block(&self, files: &Files, c: &Theme, cx: &mut Context<Self>) -> Div {
        let editing = self.file.editing.as_ref();
        let path = path_of(&self.place.home, &self.place.project, self.project);
        let path = path.map(|p| match p.strip_prefix(&self.place.home) {
            Ok(under) => format!("~/{}", under.display()),
            Err(_) => p.display().to_string(),
        });
        let path = path.unwrap_or_default();
        let text = files.texts[usize::from(self.project)].clone();
        let about = match (&text, self.project) {
            (None, _) => words::FILE_ABSENT,
            (_, true) => words::FILE_PROJECT,
            (_, false) => words::FILE_PERSON,
        };
        let button = |id: &'static str, words: &'static str| Button::new(id, &self.shared, words).small().back(c.win);
        let buttons = match editing {
            None => vec![button("edit", words::EDIT).on_click(cx.listener(|this, _, window, cx| {
                this.edit_file(window, cx);
            }))],
            Some(_) => vec![
                button("save", words::SAVE).on_click(cx.listener(|this, _, _, cx| this.save_file(false, cx))),
                button("cancel", words::DONT).on_click(cx.listener(|this, _, _, cx| {
                    this.file = Open::default();
                    cx.notify();
                })),
            ],
        };
        let copied = path.clone();
        let copy = button("copy-path", "")
            .icon(Icon::Copy)
            .name(words::COPY_PATH)
            .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(copied.clone())));
        let head = div().flex().items_center().justify_between().gap(px(8.)).child(
            div()
                .min_w_0()
                .truncate()
                .font_family("Menlo")
                .font_weight(FontWeight::MEDIUM)
                .text_size(px(12.))
                .child(path),
        );
        let body = match editing {
            Some(editing) => div().font_family("Menlo").child(editing.input.clone()),
            None => {
                let text = text.unwrap_or_else(|| EMPTY.into());
                let text = text.trim_end().to_owned();
                let paint = |tone| match tone {
                    Tone::Key => c.ink,
                    Tone::Value => c.bluetx,
                    Tone::Mark => c.dim,
                };
                let tones: Vec<_> = json::tones(&text)
                    .into_iter()
                    .map(|(at, tone)| (at, HighlightStyle { color: Some(paint(tone)), ..Default::default() }))
                    .collect();
                div().font_family("Menlo").text_size(px(12.)).line_height(px(18.)).child(
                    named(div().id("file-text"), Role::Label, text.clone())
                        .child(StyledText::new(text).with_highlights(tones)),
                )
            }
        };
        div()
            .flex()
            .flex_col()
            .px(px(16.))
            .py(px(12.))
            .rounded(px(radius::GROUP))
            .bg(c.tile)
            .child(head.child(div().flex().flex_none().gap(px(6.)).children(buttons).child(copy)))
            .child(named(div().id("file-about"), Role::Label, about).text_size(px(12.)).text_color(c.dim).child(about))
            .child(body.pt(px(14.)))
    }
}
