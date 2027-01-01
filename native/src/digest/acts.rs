//! Кнопки «Итогов»: поручения, возвраты и файл. Всё идёт в фоне.
use bdvr::decided::Back;
use bdvr_desk::act::{self, Act};
use bdvr_desk::digest as core;
use gpui::prelude::*;
use gpui::{Context, Entity, FocusHandle, Focusable, Window};

use super::{Summary, words};
use crate::parts::{Input, Typed};
use crate::state::Digester;

/// Что сейчас делается с кнопками.
#[derive(Default)]
pub(super) struct Doing {
    /// Идущее действие; второе пока не начать.
    pub(super) going: Option<String>,
    /// Ждёт согласия на откат: чей и что спросить.
    pub(super) confirm: Option<(String, String, Vec<Back>)>,
    /// Пишут ответ агенту этой задачи.
    pub(super) reply: Option<(String, Entity<Input>)>,
    /// Что открыло поле ответа: туда клавиатура и возвращается.
    pub(super) from: Option<FocusHandle>,
}

impl Doing {
    /// Вопрос и ответ с прошлого захода не всплывают; идущее действие помним.
    pub(super) fn leave(&mut self) {
        *self = Self { going: self.going.take(), ..Self::default() };
    }
}

impl Summary {
    /// `key` — чья кнопка ждёт; `issue` — задача, что после успеха уходит из ждущих.
    fn run(
        &mut self,
        key: String,
        issue: Option<String>,
        work: impl FnOnce(&dyn Digester) -> act::Result<()> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(source) = self.shared.state.read(cx).digester() else { return };
        if self.doing.going.is_some() {
            return;
        }
        (self.doing.confirm, self.doing.reply, self.error) = (None, None, None);
        self.doing.going = Some(key);
        let project = self.project.clone();
        let done = cx.background_spawn(async move { work(source.as_ref()) });
        cx.spawn(async move |this, cx| {
            let done = done.await;
            let _ = this.update(cx, |this, cx| {
                if this.project != project {
                    return;
                }
                this.doing.going = None;
                match done {
                    Ok(()) => {
                        if let Some(seen) = &mut this.seen {
                            seen.todo.retain(|one| one.issue != issue);
                        }
                    }
                    Err(why) => this.error = Some(crate::words::refusal(&why)),
                }
                this.load(cx);
                this.shared.state.update(cx, |state, _| state.reread());
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn errand(&mut self, key: String, issue: Option<String>, act: Act, cx: &mut Context<Self>) {
        self.run(key, issue, move |source| source.act(act), cx);
    }

    pub(super) fn take_back(&mut self, key: String, backs: Vec<Back>, cx: &mut Context<Self>) {
        self.run(key, None, move |source| source.back(&backs), cx);
    }

    /// Поле ответа под карточкой задачи.
    pub(super) fn reply(&mut self, issue: String, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| Input::new(&self.shared, words::REPLY_HINT, cx).placeholder(words::REPLY_HINT));
        cx.subscribe(&input, |this: &mut Self, _, typed: &Typed, cx| {
            if *typed == Typed::Submit {
                this.send(cx);
            }
        })
        .detach();
        self.doing.from = window.focused(cx);
        input.focus_handle(cx).focus(window, cx);
        self.doing.reply = Some((issue, input));
        cx.notify();
    }

    pub(super) fn send(&mut self, cx: &mut Context<Self>) {
        let Some((issue, input)) = &self.doing.reply else { return };
        let (issue, text) = (issue.clone(), input.read(cx).text().trim().to_owned());
        if text.is_empty() {
            return;
        }
        self.errand(issue.clone(), Some(issue.clone()), Act::Answer { issue, text }, cx);
    }

    /// «Сохранить итоги…»: где, спрашивает система.
    pub(super) fn save(&mut self, cx: &mut Context<Self>) {
        let Some(seen) = &self.seen else { return };
        let (text, until) = (core::text(&seen.digest), seen.digest.until);
        let folder = self.project.clone().unwrap_or_default();
        let project = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "bdvr".into());
        let chosen = cx.prompt_for_new_path(&folder, Some(&words::file(&project, until)));
        cx.spawn(async move |this, cx| {
            // Отменили выбор — сохранять нечего.
            let Ok(Ok(Some(path))) = chosen.await else { return };
            let done = cx.background_spawn(async move { std::fs::write(path, text) }).await;
            let _ = this.update(cx, |this, cx| {
                match done {
                    Ok(()) => this.saved = true,
                    Err(why) => this.error = Some(why.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
