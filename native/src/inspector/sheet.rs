//! Что инспектор знает для листа чтения изменений и что по его слову делает.
use bdvr_desk::act::Act;
use bdvr_desk::diff::{self, Review};
use gpui::prelude::*;
use gpui::{Context, Pixels, Point, Window};
use std::rc::Rc;

use bdvr::kinds::Before;
use bdvr::view::AskKind;
use jiff::Timestamp;

use super::{Inspector, key_of, land::land_key, words};
use crate::parts::Place;
use crate::read::Sheet;

/// О ком читают изменения.
pub(crate) struct Subject {
    pub(crate) issue: String,
    pub(crate) title: String,
    /// Остановка: у новой коммит уже другой.
    pub(crate) since: Option<Timestamp>,
    /// Ждёт ли слияния и можно ли влить прямо сейчас.
    pub(crate) merge: Option<bool>,
    /// К какому шагу пустит согласие.
    pub(crate) pass: Before,
}

impl Inspector {
    /// Выбранное в окне: влитие эпика или группы, задача на остановке или просто задача.
    pub(crate) fn subject(&self, cx: &gpui::App) -> Option<Subject> {
        let state = self.shared.state.read(cx);
        if let Some(land) = state.land() {
            let epic = state.view().is_some_and(|v| v.road.epic);
            let sent = land.sent || self.told.contains(&land_key(land));
            let title = words::whole(epic, &land.title);
            return Some(Subject {
                issue: land.id.clone(),
                title,
                since: land.since,
                merge: (!sent).then_some(true),
                pass: Before::Merge,
            });
        }
        let row = state.row()?;
        let held = state.card().filter(|k| k.id == row.id && !k.sent).and_then(|k| k.ask.as_ref());
        let held = held.filter(|a| a.kind == AskKind::Held && !self.told.contains(&key_of(&row.id, a)));
        Some(Subject {
            issue: row.id.clone(),
            title: words::read_of(&row.number, &row.title),
            since: held.and_then(|a| a.since),
            merge: held.map(|a| a.retry),
            pass: held.and_then(|a| a.before).unwrap_or_default(),
        })
    }

    /// Прочитанные изменения остановки `since`; чего нет — читается в фоне.
    pub(crate) fn found(
        &mut self,
        issue: &str,
        since: Option<Timestamp>,
        cx: &mut Context<Self>,
    ) -> Option<Result<Rc<Review>, String>> {
        self.read_changes(issue, since, cx);
        self.review.as_ref().filter(|r| r.stamp.0 == issue && r.stamp.1 == since).map(|r| r.found.clone())
    }

    /// То, что прочитано на сейчас, без нового чтения.
    pub(crate) fn current(&self, issue: &str, since: Option<Timestamp>) -> Option<&Review> {
        let read = self.review.as_ref().filter(|r| r.stamp.0 == issue && r.stamp.1 == since)?;
        read.found.as_deref().ok()
    }

    /// Кнопка с идущим поручением.
    pub(crate) fn busy(&self, issue: &str) -> Option<String> {
        self.asked.as_ref().filter(|a| a.issue == issue).map(|a| a.tag.clone())
    }

    pub(crate) fn trouble(&self, issue: &str) -> Option<String> {
        self.trouble.as_ref().filter(|t| t.0 == issue).map(|t| t.1.clone())
    }

    /// Ветка ушла из-под прочитанного: читать заново.
    pub(crate) fn stale(&mut self, cx: &mut Context<Self>) {
        self.forget_review();
        cx.notify();
    }

    /// «Прочитал» место.
    pub(crate) fn mark(&mut self, key: String, cx: &mut Context<Self>) {
        self.tell(format!("read:{key}"), false, |_| Act::Read { key }, cx);
    }

    /// «Влить» прочитанный коммит `tip`.
    pub(crate) fn approve(&mut self, tip: String, since: Option<Timestamp>, cx: &mut Context<Self>) {
        self.tell("land", true, |issue| Act::Land { issue, tip, since }, cx);
    }

    pub(crate) fn open_at(&mut self, issue: String, path: String, line: u32, cx: &mut Context<Self>) {
        self.elsewhere(
            issue.clone(),
            move |home, project| {
                diff::open_file(home, project, &issue, &path, line).map_err(|e| crate::words::refusal(&e))
            },
            cx,
        );
    }

    /// Открывает лист на файле `path`, без него — на первом непрочитанном; `from` — откуда он растёт.
    pub fn open_read(
        &mut self,
        path: Option<String>,
        from: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(subject) = self.subject(cx) else { return };
        let (shared, inspector, popups) = (self.shared.clone(), cx.entity(), self.shared.popups.clone());
        window.defer(cx, move |window, cx| {
            let sheet = cx.new(|cx| Sheet::new(shared, inspector, subject.issue, path, window, cx));
            let focus = sheet.read(cx).focus();
            popups.update(cx, |popups, cx| popups.open(Place::Sheet(from), sheet, Some(focus), window, cx));
        });
    }
}
