//! Поручения инспектора: что ушло в очередь, что она ответила и поле ответа.
use bdvr_desk::act::Act;
use gpui::prelude::*;
use gpui::{Context, Entity};

use super::{Inspector, key_of, land::land_key};
use crate::parts::Input;
use crate::state::Errand;

/// Что сейчас передаётся.
pub(super) struct Asked {
    pub(super) issue: String,
    /// Какая кнопка крутится.
    pub(super) tag: String,
    /// Вопрос, который это поручение закрывает.
    pub(super) answers: Option<String>,
}

impl Inspector {
    /// Отправляет поручение о выбранной задаче; `tag` — кнопка, `answers` — оно закрывает вопрос.
    pub(super) fn tell(
        &mut self,
        tag: impl Into<String>,
        answers: bool,
        act: impl FnOnce(String) -> Act,
        cx: &mut Context<Self>,
    ) {
        let state = self.shared.state.read(cx);
        let Some(issue) = state.picked().map(str::to_owned) else { return };
        let land = state.land();
        // Свежая карточка ещё не пришла: на экране прежняя из памяти, отвечать по ней нельзя.
        // Влитие эпика карточки не имеет.
        if land.is_none() && state.view().and_then(|v| v.card.as_ref()).is_some_and(|k| k.id != issue) {
            return;
        }
        let ask = state.card().and_then(|k| k.ask.as_ref());
        let key = || land.map(land_key).or_else(|| ask.map(|a| key_of(&issue, a)));
        let answers = answers.then(key).flatten();
        if answers.as_ref().is_some_and(|k| self.told.contains(k)) {
            return;
        }
        let act = act(issue.clone());
        if self.shared.state.update(cx, |state, cx| state.send(act, cx)) {
            self.asked = Some(Asked { issue, tag: tag.into(), answers });
            self.trouble = None;
            cx.notify();
        }
    }

    /// Пришёл ответ очереди.
    pub(super) fn answered(&mut self, cx: &mut Context<Self>) {
        if self.asked.is_none() {
            return;
        }
        let errand = self.shared.state.read(cx).errand().cloned();
        if errand == Some(Errand::Waiting) {
            return;
        }
        let Some(asked) = self.asked.take() else { return };
        match errand {
            Some(Errand::Accepted) => {
                self.told.extend(asked.answers);
                // Прочитанное место изменило список: читать заново.
                if asked.tag.starts_with("read") {
                    self.forget_review();
                }
            }
            Some(Errand::Refused(why)) => {
                // «Влить» и замечание отказывают, когда в ветке уже не то, что прочитано.
                if asked.tag == "land" || asked.tag == "return" {
                    self.forget_review();
                }
                self.trouble = Some((asked.issue, why));
            }
            _ => {}
        }
    }

    /// Поле ответа на вопрос `key`; `Enter` отправляет набранное.
    pub(super) fn reply(&mut self, key: &str, hint: &'static str, cx: &mut Context<Self>) -> Entity<Input> {
        if let Some((input, _)) = self.replies.get(key) {
            return input.clone();
        }
        let shared = self.shared.clone();
        let input = cx.new(|cx| Input::new(&shared, hint, cx).placeholder(hint).popped());
        let typed = cx.subscribe(&input, |this, input, event: &crate::parts::Typed, cx| {
            if *event == crate::parts::Typed::Submit {
                this.say("send", input.read(cx).text().to_owned(), cx);
            }
            cx.notify();
        });
        self.replies.insert(key.to_owned(), (input.clone(), typed));
        input
    }

    pub(super) fn say(&mut self, tag: &str, text: String, cx: &mut Context<Self>) {
        let text = text.trim().to_owned();
        if text.is_empty() {
            return;
        }
        let Some(land) = self.shared.state.read(cx).land() else {
            return self.tell(tag, true, |issue| Act::Answer { issue, text }, cx);
        };
        // Эпик не спрашивает: замечание возвращает его, и только с коммитом, что прочитан.
        let Some(tip) = self.current(&land.id, land.since).map(|r| r.tip.clone()) else { return };
        let tag = if tag == "send" { "return" } else { tag };
        self.tell(tag, true, |issue| Act::Return { issue, tip, text }, cx);
    }
}
