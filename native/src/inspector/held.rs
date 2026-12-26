//! Остановка перед слиянием: что прочитать самому и «Влить».
use bdvr::view::{Ask, Card};
use bdvr_desk::act::Act;
use bdvr_desk::diff::{self, File};
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Window, div, px};

use super::{Inspector, Seen, note, white, words};
use crate::parts::Button;

impl Inspector {
    /// Что прочитать самому и «Влить».
    pub(super) fn held(
        &mut self,
        seen: &Seen,
        card: &Card,
        ask: &Ask,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        self.read_changes(&card.id, window, cx);
        let c = seen.c;
        let review = self.review.as_ref().filter(|r| r.0 == card.id).map(|r| &r.1);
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
                    let busy = seen.busy.as_deref() == Some(tag.as_str());
                    let id = card.id.clone();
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
                        .busy(busy)
                        .disabled(seen.busy.is_some())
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
        let since = ask.since;
        let ready = ready.filter(|_| ask.retry);
        let land = Button::new("land", &self.shared, words::LAND)
            .primary()
            .large()
            .busy(seen.busy.as_deref() == Some("land"))
            .disabled(ready.is_none() || seen.busy.is_some())
            .on_click(cx.listener(move |this, _, _, cx| {
                let Some(tip) = ready.clone() else { return };
                this.tell("land", true, |issue| Act::Land { issue, tip, since }, cx);
            }));
        block.child(land)
    }

    /// Изменения читает git: не на кадре.
    fn read_changes(&mut self, issue: &str, _: &mut Window, cx: &mut Context<Self>) {
        let done = self.review.as_ref().is_some_and(|r| r.0 == issue);
        if done || self.reading.is_some() {
            return;
        }
        let Some(place) = self.shared.state.read(cx).place() else { return };
        let (home, project, id) = (place.home.clone(), place.project.clone(), issue.to_owned());
        self.reading = Some(id.clone());
        let read = cx
            .background_spawn(async move { diff::review(&home, &project, &id).map_err(|e| crate::words::refusal(&e)) });
        let issue = issue.to_owned();
        cx.spawn(async move |this, cx| {
            let review = read.await;
            this.update(cx, |this, cx| {
                this.review = Some((issue, review));
                this.reading = None;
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
