//! Похожая задача: строка записи показывает её до записи.
use std::time::Duration;

use bdvr::compose::{Alike, Draft};
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Task, div, px};

use super::{Picked, Tasks, words};
use crate::theme::Theme;

/// Пауза в наборе, после которой ищут похожую: как в старом окне (`tasks/Write.vue`).
const SETTLE: Duration = Duration::from_millis(250);

#[derive(Default)]
pub(super) struct Similar {
    /// Для какого названия уже есть ответ.
    asked: String,
    found: Option<Alike>,
    /// О каком названии уже предупредили по `Enter`: следующий записывает.
    warned: String,
    looking: Option<Task<()>>,
    /// `Enter` нажат раньше ответа.
    submit: bool,
}

impl Tasks {
    /// Ищет похожую на набранное; `now` — без паузы.
    pub(super) fn look_alike(&mut self, now: bool, cx: &mut Context<Self>) {
        let title = self.write.read(cx).text().trim().to_owned();
        self.similar.submit = false;
        if title == self.similar.asked {
            self.similar.looking = None;
            return;
        }
        let source = self.shared.state.read(cx).source();
        let Some(source) = source.filter(|_| !title.is_empty()) else {
            (self.similar.asked, self.similar.found, self.similar.looking) = (title, None, None);
            return;
        };
        self.similar.looking = Some(cx.spawn(async move |this, cx| {
            if !now {
                cx.background_executor().timer(SETTLE).await;
            }
            let draft = Draft { title: title.clone(), ..Draft::default() };
            let check = cx.background_executor().spawn(async move { source.check(&draft) }).await;
            let _ = this.update(cx, |this, cx| {
                (this.similar.asked, this.similar.found) = (title, check.alike);
                if std::mem::take(&mut this.similar.submit) {
                    this.add(cx);
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// `true` — `Enter` пока не записывает: ответа нет или о похожей ещё не предупредили.
    pub(super) fn holds(&mut self, title: &str, cx: &mut Context<Self>) -> bool {
        if self.similar.asked != title {
            self.look_alike(true, cx);
            if self.similar.asked != title {
                self.similar.submit = true;
                return true;
            }
        }
        let warns = self.similar.found.is_some() && self.similar.warned != title;
        if warns {
            title.clone_into(&mut self.similar.warned);
            cx.notify();
        }
        warns
    }

    /// Что нашлось похожего на набранное сейчас.
    pub fn alike<'a>(&'a self, cx: &'a gpui::App) -> Option<&'a Alike> {
        let typed = self.write.read(cx).text().trim();
        self.similar.found.as_ref().filter(|_| self.similar.asked == typed)
    }

    pub(super) fn alike_note(&self, c: Theme, cx: &mut Context<Self>) -> Option<Div> {
        let alike = self.alike(cx)?;
        let (id, said) = (alike.id.clone(), words::alike(&alike.title, alike.done));
        let open = div().id("alike-open").flex_none().cursor_pointer().text_color(c.ink);
        let open = open.font_weight(FontWeight::SEMIBOLD).underline().child(words::OPEN_ALIKE);
        let open = open.on_click(cx.listener(move |tasks, _, _, cx| {
            tasks.picked = Picked::only(&id);
            tasks.reveal(&id, cx);
            tasks.picked_anew(cx);
        }));
        let note = div().flex().flex_wrap().items_center().gap_x(px(8.)).px(px(4.)).text_color(c.youtx);
        Some(note.child(div().min_w_0().child(said)).child(open))
    }
}
