//! Что черновик спрашивает у программы и берёт извне: форма проекта, похожая, модель, вложения.
use std::path::PathBuf;
use std::time::Duration;

use bdvr::compose;
use bdvr_desk::create;
use gpui::Context;
use gpui::prelude::*;

use super::draft::{Kind, Part, field};
use super::{Create, words};
use crate::state::Place;
use crate::words as say;

/// Пауза в наборе, после которой ищут похожую и спрашивают прогноз.
const SETTLE: Duration = Duration::from_millis(300);
const PICTURES: [&str; 7] = ["png", "jpg", "jpeg", "gif", "webp", "heic", "tiff"];

impl Create {
    pub(super) fn place(&self, cx: &gpui::App) -> Option<Place> {
        self.shared.state.read(cx).place().cloned()
    }

    /// Что проект говорит форме.
    pub(super) fn load(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.shared.state.read(cx).source() else { return };
        let project = self.project.clone();
        let done = cx.background_spawn(async move { source.form() });
        cx.spawn(async move |create, cx| {
            let form = done.await;
            // Окно уже закрыто — показывать некому.
            let _ = create.update(cx, |create, cx| {
                if create.project == project {
                    create.draft.form = form;
                    cx.notify();
                }
            });
        })
        .detach();
        self.recheck(cx);
    }

    /// Ищет похожую и спрашивает прогноз, когда набор затих.
    pub(super) fn recheck(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.shared.state.read(cx).source() else { return };
        self.draft.checking = Some(cx.spawn(async move |create, cx| {
            cx.background_executor().timer(SETTLE).await;
            let Ok(draft) = create.update(cx, |create, cx| create.draft.composed(cx)) else { return };
            let title = draft.title.clone();
            let check = cx.background_executor().spawn(async move { source.check(&draft) }).await;
            let _ = create.update(cx, |create, cx| {
                (create.draft.check, create.draft.checked) = (check, title);
                cx.notify();
            });
        }));
    }

    pub(super) fn agree(&mut self, cx: &mut Context<Self>) {
        let title = self.draft.named(cx);
        self.draft.agreed = self.draft.check.alike.as_ref().map(|a| (title, a.id.clone()));
        cx.notify();
    }

    pub(super) fn add_own(&mut self, cx: &mut Context<Self>) {
        let text = self.draft.own.read(cx).text().trim().to_owned();
        if !text.is_empty() {
            self.criterion(text, cx);
            self.draft.own.update(cx, |own, cx| own.set_text("", cx));
        }
    }

    fn criterion(&mut self, text: String, cx: &mut Context<Self>) {
        if self.draft.criteria.iter().any(|c| c.read(cx).text().trim() == text) {
            return;
        }
        let field = field(&self.shared, words::CRITERION, cx, |i| i.bare());
        field.update(cx, |field, cx| field.set_text(text, cx));
        self.draft.criteria.push(field);
        cx.notify();
    }

    /// «Дописать» и «Разделить на задачи».
    pub fn ask(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.shared.state.read(cx).source() else { return };
        let draft = self.draft.composed(cx);
        if draft.title.is_empty() || self.draft.asking() {
            return;
        }
        self.asks += 1;
        let (number, big, title) = (self.asks, self.draft.kind == Kind::Big, draft.title.clone());
        (self.draft.asking, self.draft.trouble) = (Some(number), None);
        let done = cx.background_spawn(async move {
            match big {
                true => source.slice(&draft).map(Ok),
                false => source.draft(&draft).map(Err),
            }
        });
        cx.spawn(async move |create, cx| {
            let done = done.await;
            let _ = create.update(cx, |create, cx| {
                if create.draft.asking != Some(number) {
                    return;
                }
                create.draft.asking = None;
                match done {
                    Err(refusal) => create.draft.trouble = Some(say::refusal(&refusal)),
                    // Пока спрашивали, задачу назвали иначе: ответ не о ней.
                    Ok(_) if create.draft.named(cx) != title => create.draft.trouble = Some(words::STALE.into()),
                    Ok(Ok(parts)) => create.cut(parts, cx),
                    Ok(Err(proposal)) => create.draft.proposal = Some(proposal),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn cut(&mut self, parts: Vec<compose::Part>, cx: &mut Context<Self>) {
        self.draft.parts = parts
            .into_iter()
            .map(|p| {
                let made = |name, text: String, lines: usize, cx: &mut Context<Self>| {
                    let field = field(&self.shared, name, cx, |i| if lines > 1 { i.lines(lines, 8) } else { i.bare() });
                    field.update(cx, |field, cx| field.set_text(text, cx));
                    field
                };
                Part {
                    title: made(words::NAME, p.title, 1, cx),
                    what: made(words::DETAILS, p.what, 2, cx),
                    criteria: p.criteria.into_iter().map(|c| made(words::CRITERION, c, 1, cx)).collect(),
                    complexity: p.complexity,
                    risky: p.risky,
                    after: p.after,
                }
            })
            .collect();
    }

    /// Убирает часть: связи остальных считаются по номерам.
    pub(super) fn drop_part(&mut self, at: usize, cx: &mut Context<Self>) {
        self.draft.parts.remove(at);
        for part in &mut self.draft.parts {
            part.after.retain(|&a| a != at);
            part.after.iter_mut().filter(|a| **a > at).for_each(|a| *a -= 1);
        }
        cx.notify();
    }

    /// Берёт предложенное: `None` — всё, иначе критерий или файл с этим номером.
    pub(super) fn take(&mut self, one: Option<(bool, usize)>, cx: &mut Context<Self>) {
        let Some(mut proposal) = self.draft.proposal.take() else { return };
        self.draft.complexity.get_or_insert(proposal.complexity);
        self.draft.risky |= proposal.risky;
        let (criteria, files) = match one {
            None => (std::mem::take(&mut proposal.criteria), std::mem::take(&mut proposal.files)),
            Some((false, i)) if i < proposal.criteria.len() => (vec![proposal.criteria.remove(i)], Vec::new()),
            Some((true, i)) if i < proposal.files.len() => (Vec::new(), vec![proposal.files.remove(i)]),
            Some(_) => Default::default(),
        };
        criteria.into_iter().for_each(|c| self.criterion(c, cx));
        for file in files {
            if !self.draft.files.contains(&file) {
                self.draft.files.push(file);
            }
        }
        self.draft.proposal = Some(proposal).filter(|p| !p.criteria.is_empty() || !p.files.is_empty());
        self.recheck(cx);
        cx.notify();
    }

    /// Перетащенный файл: картинка — снимок, остальное — журнал.
    pub(super) fn attach(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        if self.sent().is_some() || self.draft.kind == Kind::Big {
            return;
        }
        for path in paths {
            let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            match PICTURES.contains(&ext.as_str()) {
                true => self.draft.shot = Some(path.clone()),
                false => self.draft.dropped = Some(path.clone()),
            }
        }
        cx.notify();
    }

    /// Выключатель снимка: берёт картинку из буфера.
    pub(super) fn shot(&mut self, on: bool, cx: &mut Context<Self>) {
        if !on {
            self.draft.shot = None;
            cx.notify();
            return;
        }
        let Some(Place { home, project }) = self.place(cx) else { return };
        let asked = project.clone();
        let done = cx.background_spawn(async move { create::picture(&home, &project, "osascript") });
        cx.spawn(async move |create, cx| {
            let done = done.await;
            let _ = create.update(cx, |create, cx| {
                if create.project.as_ref() != Some(&asked) || create.sent().is_some() {
                    return;
                }
                match done {
                    Ok(path) => create.draft.shot = Some(path),
                    Err(refusal) => create.draft.trouble = Some(say::refusal(&refusal)),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
