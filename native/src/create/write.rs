//! Запись черновика в задачи проекта.
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use bdvr::compose;
use bdvr_desk::act::Way;
use bdvr_desk::create::{self, Check, Form, Keep};
use gpui::Context;
use gpui::prelude::*;

use super::draft::Kind;
use super::{Create, words};
use crate::state::Place;
use crate::words as say;

/// Отправленное и ещё без ответа: с чем сравнить форму и правил ли её человек.
pub(super) struct Unanswered {
    typed: String,
    edited: bool,
}

/// Чем кончилась запись.
enum Wrote {
    Alike(Check),
    Done,
    Refused(String),
}

impl Create {
    pub(super) fn write(&mut self, keep: Keep, cx: &mut Context<Self>) {
        let place = self.place(cx);
        let state = self.shared.state.read(cx);
        // Под пущенным временем на экране не настоящее: поручать по нему нечего.
        if state.seeing().is_some() || !self.draft.can(&keep, place.as_ref().map(|p| &p.project), cx) {
            return;
        }
        let source = state.source();
        let Some(Place { home, project }) = place else { return };
        let (draft, parts) = (self.draft.composed(cx), self.draft.parts(cx));
        let title = draft.title.clone();
        let unanswered = Rc::new(RefCell::new(Unanswered { typed: self.typed(cx), edited: false }));
        self.draft.unanswered.push(Rc::downgrade(&unanswered));
        self.draft.written = None;
        let agreed = self.draft.agreed.clone();
        let sent = self.draft.writing.next(project.clone(), title.clone());
        self.draft.writing.went(project.clone());
        self.draft.trouble = None;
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
            let _ = create.update(cx, |create, cx| {
                let written = matches!(done, Wrote::Done);
                let field = create.draft.title.read(cx).text().to_owned();
                let same = !unanswered.borrow().edited && unanswered.borrow().typed == create.typed(cx);
                // Дописанное после отправки в задачу не попало: стирать его нельзя.
                let clear = create.draft.writing.answered(&sent, written, &field) && same;
                let here = create.project.as_ref() == Some(&asked);
                // Записанное остаётся в форме: об этом говорят и в другом проекте, если после
                // этой отправки не было новой.
                if written && !clear && (here || create.draft.writing.latest(&sent)) {
                    create.draft.written = Some((asked.clone(), title.clone()));
                    create.draft.trouble = create.written(cx);
                }
                if written {
                    create.shared.state.read(cx).reread();
                }
                if clear {
                    create.clear(cx);
                }
                match done {
                    Wrote::Done if here && clear => create.leave(cx),
                    Wrote::Alike(check) if here => (create.draft.check, create.draft.checked) = (check, title),
                    Wrote::Done if here => create.recheck(cx),
                    Wrote::Refused(why) if here => create.draft.trouble = Some(why),
                    _ => {}
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Что в форме от человека. Последнюю ошибку проекта форма подставляет сама, поэтому вместо
    /// неё — приложенный им файл и выключатель.
    fn typed(&self, cx: &gpui::App) -> String {
        let draft = compose::Draft { log: None, ..self.draft.composed(cx) };
        format!("{:?}", (draft, self.draft.parts(cx), &self.draft.dropped, self.draft.with_log))
    }

    /// Что сказать о записанном, пока оно в форме.
    fn written(&self, cx: &gpui::App) -> Option<String> {
        let (project, title) = self.draft.written.as_ref().filter(|_| !self.draft.named(cx).is_empty())?;
        if self.project.as_ref() == Some(project) {
            return Some(words::WRITTEN_BEFORE.into());
        }
        let folder = project.file_name().map(Path::new).unwrap_or(project);
        Some(words::written_elsewhere(title, &folder.to_string_lossy()))
    }

    /// Записанное уходит из формы.
    fn clear(&mut self, cx: &mut Context<Self>) {
        for field in [self.draft.title.clone(), self.draft.details.clone(), self.draft.own.clone()] {
            field.update(cx, |field, cx| field.set_text("", cx));
        }
        self.draft.written = None;
        self.draft.criteria.clear();
        (self.draft.way, self.draft.with_log) = (Way::Rule, true);
        self.kind(Kind::Task, cx);
        (self.draft.complexity, self.draft.risky, self.draft.shot) = (None, false, None);
        self.forget(cx);
    }

    /// Всё, что было о прежнем проекте или прежней задаче.
    pub(super) fn forget(&mut self, cx: &mut Context<Self>) {
        let before = self.typed(cx);
        let draft = &mut self.draft;
        (draft.epic, draft.dropped, draft.proposal, draft.asking) = (None, None, None, None);
        (draft.agreed, draft.trouble, draft.checking) = (None, None, None);
        draft.check = Check { alike: None, soon: None };
        draft.form = Form { log: None, epics: Vec::new() };
        draft.files.clear();
        draft.parts.clear();
        // Стёртое здесь — не правка человека: ждущие ответа сравнивают уже с тем, что осталось.
        let after = self.typed(cx);
        self.draft.unanswered.retain(|unanswered| {
            let Some(unanswered) = unanswered.upgrade() else { return false };
            let mut unanswered = unanswered.borrow_mut();
            unanswered.edited |= unanswered.typed != before;
            unanswered.typed.clone_from(&after);
            true
        });
        self.draft.trouble = self.written(cx);
        cx.notify();
    }
}
