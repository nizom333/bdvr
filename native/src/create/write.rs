//! Запись черновика в задачи проекта.
//!
//! Отправленный черновик целиком уходит из формы, и его проект закрыт до ответа: сравнивать форму с
//! отправленным незачем. Записан — забыт, не записан — вернулся в форму своего проекта с причиной.
use std::path::PathBuf;

use bdvr_desk::create::{self, Check, Form, Keep};
use gpui::Context;
use gpui::prelude::*;

use super::Create;
use super::draft::Draft;
use crate::state::Place;
use crate::words as say;

/// Чем кончилась запись.
enum Wrote {
    Alike(Check),
    Done,
    Refused(String),
}

impl Create {
    /// Черновик этого проекта, на запись которого ещё нет ответа.
    pub(super) fn sent(&self) -> Option<&Draft> {
        self.project.as_ref().and_then(|p| self.sent.get(p))
    }

    pub(super) fn write(&mut self, keep: Keep, cx: &mut Context<Self>) {
        let place = self.place(cx);
        let state = self.shared.state.read(cx);
        // Под пущенным временем на экране не настоящее: поручать по нему нечего.
        if state.seeing().is_some() || self.sent().is_some() || !self.draft.can(&keep, cx) {
            return;
        }
        let source = state.source();
        let Some(Place { home, project }) = place else { return };
        let (draft, parts) = (self.draft.composed(cx), self.draft.parts(cx));
        let agreed = self.draft.agreed.clone();
        // Вместо отправленного — набранное, отложенное ради него, иначе пустая форма.
        let next = match self.loose.take() {
            Some(loose) => *loose,
            None => Draft::new(&self.shared, cx),
        };
        let mut sent = std::mem::replace(&mut self.draft, next);
        sent.quiet();
        sent.trouble = None;
        self.sent.insert(project.clone(), sent);
        self.park = true;
        let asked = project.clone();
        let done = cx.background_spawn(async move {
            // Похожую показывают до записи, даже если набирали быстрее, чем её искали.
            if let Some(check) = source.map(|s| s.check(&draft))
                && check.alike.as_ref().is_some_and(|a| agreed != Some((draft.title.clone(), a.id.clone())))
            {
                return Wrote::Alike(check);
            }
            match create::write(&home, &project, &draft, &parts, keep) {
                Ok(_) => Wrote::Done,
                Err(refusal) => Wrote::Refused(say::refusal(&refusal)),
            }
        });
        cx.spawn(async move |create, cx| {
            let done = done.await;
            // Окно уже закрыто — говорить некому.
            let _ = create.update(cx, |create, cx| create.answered(asked, done, cx));
        })
        .detach();
        cx.notify();
    }

    fn answered(&mut self, asked: PathBuf, done: Wrote, cx: &mut Context<Self>) {
        let Some(mut sent) = self.sent.remove(&asked) else { return };
        let here = self.project.as_ref() == Some(&asked);
        cx.notify();
        match done {
            Wrote::Done => {
                self.shared.state.read(cx).reread();
                if here {
                    self.leave(cx);
                }
                return;
            }
            Wrote::Alike(check) => (sent.checked, sent.check) = (sent.named(cx), check),
            Wrote::Refused(why) => sent.trouble = Some(why),
        }
        if here {
            self.loose = Some(Box::new(std::mem::replace(&mut self.draft, sent)));
            self.grab = true;
        } else {
            self.kept.insert(asked, sent);
        }
    }

    /// Сменили проект. Набранное и не отправленное идёт за человеком, вернувшееся с отказом остаётся
    /// за своим проектом.
    pub(super) fn moved(&mut self, from: Option<PathBuf>, cx: &mut Context<Self>) {
        if let Some(loose) = self.loose.take() {
            let mut own = std::mem::replace(&mut self.draft, *loose);
            own.quiet();
            if let Some(from) = from {
                self.kept.insert(from, own);
            }
        }
        self.forget(cx);
        if let Some(own) = self.project.as_ref().and_then(|p| self.kept.remove(p)) {
            self.loose = Some(Box::new(std::mem::replace(&mut self.draft, own)));
        }
    }

    /// Всё, что набранное узнало о прежнем проекте.
    fn forget(&mut self, cx: &mut Context<Self>) {
        let draft = &mut self.draft;
        draft.quiet();
        (draft.epic, draft.dropped, draft.proposal) = (None, None, None);
        (draft.agreed, draft.trouble) = (None, None);
        draft.check = Check { alike: None, soon: None };
        draft.form = Form { log: None, epics: Vec::new() };
        draft.files.clear();
        draft.parts.clear();
        cx.notify();
    }
}
