//! «Делаю сам»: копия задачи, проверка на лету и сдача.
use std::path::Path;

use bdvr::view::Mine;
use bdvr_desk::act::{self, Act, Way};
use gpui::prelude::*;
use gpui::{ClipboardItem, Context, Div, FontWeight, div, px};

use super::ask::heading;
use super::{Inspector, Seen, note, white, words};
use crate::parts::{Button, Icon, icon};
use crate::theme::{radius, size};

impl Inspector {
    /// Запуск чужой программы и git — в стороне от кадра; отказ остаётся под задачей `issue`.
    pub(super) fn elsewhere(
        &mut self,
        issue: String,
        run: impl FnOnce(&Path, &Path) -> Result<(), String> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(place) = self.shared.state.read(cx).place() else { return };
        let (home, project) = (place.home.clone(), place.project.clone());
        self.trouble = None;
        let done = cx.background_spawn(async move { run(&home, &project) });
        cx.spawn(async move |this, cx| {
            if let Err(why) = done.await {
                this.update(cx, |this, cx| {
                    this.trouble = Some((issue, why));
                    cx.notify();
                })?;
            }
            anyhow::Ok(())
        })
        .detach();
    }

    pub(super) fn mine(&mut self, seen: &Seen, mine: &Mine, cx: &mut Context<Self>) -> Div {
        let c = seen.c;
        let id = seen.row.id.clone();
        let minutes = seen.now.duration_since(mine.since).as_secs();
        let head = heading(&c, Icon::Me, words::MINE, Some(words::minutes(minutes)));
        let mut own =
            div().flex().flex_col().gap(px(8.)).p(px(11.)).rounded(px(radius::BLOCK)).bg(c.yousoft).child(head);
        if let Some(folder) = &mine.folder {
            let copy = folder.clone();
            let open = id.clone();
            own = own
                .child(div().child(words::READY))
                .child(div().font_family("Menlo").text_size(px(size::SMALL)).child(folder.clone()))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(5.))
                        .child(Button::new("editor", &self.shared, words::EDITOR).small().primary().on_click(
                            cx.listener(move |this, _, _, cx| {
                                let issue = open.clone();
                                this.elsewhere(
                                    issue.clone(),
                                    move |home, project| {
                                        act::perform(home, project, Act::Folder { issue })
                                            .map_err(|e| crate::words::refusal(&e))
                                    },
                                    cx,
                                );
                            }),
                        ))
                        .child(Button::new("path", &self.shared, words::COPY_PATH).small().on_click(cx.listener(
                            move |this, _, _, cx| {
                                let Some(place) = this.shared.state.read(cx).place() else { return };
                                let path = place.project.join(&copy).display().to_string();
                                cx.write_to_clipboard(ClipboardItem::new_string(path));
                            },
                        ))),
                );
        } else if mine.flaw.is_none() {
            own = own.child(div().child(words::PREPARING));
        }
        own = own.children(mine.flaw.clone().map(|flaw| div().text_color(c.youtx).child(flaw)));

        let mut block = div().flex().flex_col().gap(px(8.)).child(own);
        if mine.folder.is_some() {
            let glyph = match mine.passed {
                None => Icon::Clock,
                Some(true) => Icon::Ok,
                Some(false) => Icon::Warn,
            };
            block = block
                .child(div().px(px(5.)).font_weight(FontWeight::SEMIBOLD).child(words::WATCH))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(5.))
                        .child(icon(glyph, 14., c.dim))
                        .child(words::check(mine.passed)),
                )
                .children((!mine.tail.is_empty() && mine.passed != Some(true)).then(|| {
                    let tail = mine.tail.clone();
                    white(&c).px(px(10.)).py(px(8.)).font_family("Menlo").text_size(px(size::SMALL)).child(tail)
                }))
                .child(
                    Button::new("submit", &self.shared, words::SUBMIT)
                        .primary()
                        .large()
                        .busy(seen.busy.as_deref() == Some("submit"))
                        .disabled(seen.busy.is_some())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.tell("submit", false, |issue| Act::Submit { issue }, cx);
                        })),
                );
        }
        block
            .child(
                Button::new("give", &self.shared, words::GIVE)
                    .icon(Icon::Robot)
                    .busy(seen.busy.as_deref() == Some("give"))
                    .disabled(seen.busy.is_some())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.tell("give", false, |issue| Act::Mode { issues: vec![issue], mode: Way::Rule }, cx);
                    })),
            )
            .child(note(words::FOOT, c.dim))
    }
}
