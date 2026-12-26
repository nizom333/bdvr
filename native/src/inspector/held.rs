//! Остановка перед слиянием: что прочитать самому и «Влить».
use bdvr::view::{Ask, Card};
use bdvr_desk::act::Act;
use bdvr_desk::diff::{self, File, Review};
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, SharedString, div, px};
use jiff::Timestamp;

use super::{Inspector, Seen, note, white, words};
use crate::parts::Button;
use crate::theme::Theme;

/// Прочитанные изменения.
pub(super) struct Read {
    /// Задача и остановка, у которой читали: у новой остановки коммит уже другой.
    pub(super) stamp: (String, Option<Timestamp>),
    /// Снимок, при котором читали.
    shot: u64,
    found: Result<Review, String>,
}

impl Inspector {
    /// Что прочитать самому и «Влить».
    pub(super) fn held(&mut self, seen: &Seen, card: &Card, ask: &Ask, cx: &mut Context<Self>) -> Div {
        let (since, busy) = (ask.since, seen.busy.as_deref());
        let (block, tip) = self.unread_places(seen.c, busy, &card.id, since, cx);
        let ready = tip.filter(|_| ask.retry);
        block.child(self.land_button(words::LAND.into(), ready, busy, since, cx))
    }

    /// «Влить»: `tip` — прочитанный коммит, без него кнопка выключена.
    pub(super) fn land_button(
        &mut self,
        name: SharedString,
        tip: Option<String>,
        busy: Option<&str>,
        since: Option<Timestamp>,
        cx: &mut Context<Self>,
    ) -> Button {
        Button::new("land", &self.shared, name)
            .primary()
            .large()
            .busy(busy == Some("land"))
            .disabled(tip.is_none() || busy.is_some())
            .on_click(cx.listener(move |this, _, _, cx| {
                let Some(tip) = tip.clone() else { return };
                this.tell("land", true, |issue| Act::Land { issue, tip, since }, cx);
            }))
    }

    /// Места, что читать самому, у остановки `since`; коммит — когда всё прочитано.
    pub(super) fn unread_places(
        &mut self,
        c: Theme,
        busy: Option<&str>,
        issue: &str,
        since: Option<Timestamp>,
        cx: &mut Context<Self>,
    ) -> (Div, Option<String>) {
        self.read_changes(issue, since, cx);
        let stamp = (issue.to_owned(), since);
        let review = self.review.as_ref().filter(|r| r.stamp == stamp).map(|r| &r.found);
        let mut block = div().flex().flex_col().gap(px(4.));
        let mut ready = None;
        match review {
            Some(Ok(review)) => {
                let unread: Vec<&File> = review.files.iter().filter(|f| f.place.is_some() && !f.read).collect();
                if !unread.is_empty() {
                    block = block.child(div().font_weight(FontWeight::SEMIBOLD).child(words::YOURSELF));
                }
                for (i, file) in unread.iter().enumerate() {
                    let (path, key) = (file.path.clone(), file.key.clone());
                    let tag = format!("read:{key}");
                    let spinning = busy == Some(tag.as_str());
                    let id = issue.to_owned();
                    let name = div()
                        .id(("place", i))
                        .aria_label(path.clone())
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .cursor_pointer()
                        .child(path.clone())
                        .on_click(cx.listener(move |this, _, _, cx| this.open_file(id.clone(), path.clone(), cx)));
                    let read = Button::new(("read", i), &self.shared, words::READ)
                        .small()
                        .busy(spinning)
                        .disabled(busy.is_some())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let key = key.clone();
                            this.tell(format!("read:{key}"), false, |_| Act::Read { key }, cx);
                        }));
                    block = block.child(
                        white(&c).flex().items_center().gap(px(8.)).pl(px(10.)).p(px(4.)).child(name).child(read),
                    );
                }
                if unread.is_empty() {
                    ready = Some(review.tip.clone());
                }
            }
            Some(Err(why)) => block = block.child(note(why.clone(), c.yout)),
            None => block = block.child(note(words::READING, c.yout)),
        }
        (block, ready)
    }

    /// Прочитанное больше не о том, что в ветке: читать заново.
    pub(super) fn forget_review(&mut self) {
        (self.review, self.reading) = (None, false);
        // Ответ начатого раньше чтения уже не нужен.
        self.reads += 1;
    }

    /// Изменения читает git: не на кадре.
    fn read_changes(&mut self, issue: &str, since: Option<Timestamp>, cx: &mut Context<Self>) {
        let stamp = (issue.to_owned(), since);
        let shot = self.shared.state.read(cx).shot();
        // Не прочлось — пробуем снова с каждым новым снимком: ошибка могла быть разовой.
        let done = self.review.as_ref().is_some_and(|r| r.stamp == stamp && (r.found.is_ok() || r.shot == shot));
        if done || self.reading {
            return;
        }
        let Some(place) = self.shared.state.read(cx).place() else { return };
        let (home, project, id) = (place.home.clone(), place.project.clone(), issue.to_owned());
        self.reading = true;
        let asked = self.reads;
        let read = cx
            .background_spawn(async move { diff::review(&home, &project, &id).map_err(|e| crate::words::refusal(&e)) });
        cx.spawn(async move |this, cx| {
            let found = read.await;
            this.update(cx, |this, cx| {
                if this.reads != asked {
                    return;
                }
                this.review = Some(Read { stamp, shot, found });
                this.reading = false;
                cx.notify();
            })
        })
        .detach();
    }

    fn open_file(&mut self, issue: String, path: String, cx: &mut Context<Self>) {
        self.elsewhere(
            issue.clone(),
            move |home, project| {
                diff::open_file(home, project, &issue, &path, 1).map_err(|e| crate::words::refusal(&e))
            },
            cx,
        );
    }
}
