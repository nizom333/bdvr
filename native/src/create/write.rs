//! Запись черновика в задачи проекта.
use std::path::Path;

use bdvr::tasks::Door;
use bdvr_desk::act::{self, Act, Way};
use bdvr_desk::create::{self, Check, Form, Keep};
use gpui::Context;
use gpui::prelude::*;

use super::draft::Kind;
use super::{Create, words};
use crate::state::Place;
use crate::words as say;

/// Чем кончилась запись.
enum Wrote {
    Alike(Check),
    /// ID и то, что не удалось после записи.
    Done(String, Option<String>),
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
        let (draft, parts, way) = (self.draft.composed(cx), self.draft.parts(cx), self.draft.way);
        let title = draft.title.clone();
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
                Ok(id) => {
                    let failed = moded(&home, &project, &id, !parts.is_empty(), way);
                    Wrote::Done(id, failed)
                }
                Err(refusal) => Wrote::Refused(say::refusal(&refusal)),
            }
        });
        cx.spawn(async move |create, cx| {
            let done = done.await;
            let _ = create.update(cx, |create, cx| {
                let written = matches!(done, Wrote::Done(..));
                let field = create.draft.title.read(cx).text().to_owned();
                let clear = create.draft.writing.answered(&sent, written, &field);
                let here = create.project.as_ref() == Some(&asked);
                if written {
                    create.shared.state.read(cx).reread();
                }
                if clear {
                    create.clear(cx);
                }
                match done {
                    Wrote::Done(id, Some(why)) if here => create.draft.trouble = Some(words::half(&id, &why)),
                    Wrote::Done(..) if here && clear => create.leave(cx),
                    Wrote::Alike(check) if here => (create.draft.check, create.draft.checked) = (check, title),
                    Wrote::Refused(why) if here => create.draft.trouble = Some(why),
                    _ => {}
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Записанное уходит из формы.
    fn clear(&mut self, cx: &mut Context<Self>) {
        for field in [self.draft.title.clone(), self.draft.details.clone(), self.draft.own.clone()] {
            field.update(cx, |field, cx| field.set_text("", cx));
        }
        self.draft.criteria.clear();
        (self.draft.way, self.draft.with_log) = (Way::Rule, true);
        self.kind(Kind::Task, cx);
        (self.draft.complexity, self.draft.risky, self.draft.shot) = (None, false, None);
        self.forget(cx);
    }

    /// Всё, что было о прежнем проекте или прежней задаче.
    pub(super) fn forget(&mut self, cx: &mut Context<Self>) {
        let draft = &mut self.draft;
        (draft.epic, draft.dropped, draft.proposal, draft.asking) = (None, None, None, None);
        (draft.agreed, draft.trouble, draft.checking) = (None, None, None);
        draft.check = Check { alike: None, soon: None };
        draft.form = Form { log: None, epics: Vec::new() };
        draft.files.clear();
        draft.parts.clear();
        cx.notify();
    }
}

/// «По правилу», «По шагам» и «Делаю сам» ставятся записанной задаче: черновик знает лишь остановку.
fn moded(home: &Path, project: &Path, id: &str, parts: bool, way: Way) -> Option<String> {
    if matches!(way, Way::Auto | Way::Stop) {
        return None;
    }
    let issues = match parts {
        false => vec![id.to_owned()],
        true => match Door::of(home, project).and_then(|door| door.list()) {
            Ok(all) => all.into_iter().filter(|i| i.parent == id).map(|i| i.id).collect(),
            Err(e) => return Some(format!("{e:#}")),
        },
    };
    act::perform(home, project, Act::Mode { issues, mode: way }).err().map(|refusal| say::refusal(&refusal))
}
