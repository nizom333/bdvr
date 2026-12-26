//! Куда отправлено название новой задачи, ждём ли ответа и убирать ли название из поля.
use std::collections::HashSet;
use std::path::PathBuf;

/// Одно отправленное название.
pub(crate) struct Sent {
    project: PathBuf,
    title: String,
    number: u64,
}

/// Учёт отправок одного поля; поле одно на все проекты.
#[derive(Default)]
pub(crate) struct Writing {
    waiting: HashSet<PathBuf>,
    sends: u64,
}

impl Writing {
    pub(crate) fn waits(&self, project: Option<&PathBuf>) -> bool {
        project.is_some_and(|p| self.waiting.contains(p))
    }

    /// Не отправляли ли поле снова после этого.
    pub(crate) fn latest(&self, sent: &Sent) -> bool {
        sent.number == self.sends
    }

    /// Что уйдёт следующим. Учёт не меняется, пока `went` не скажет, что ушло.
    pub(crate) fn next(&self, project: PathBuf, title: String) -> Sent {
        Sent { project, title, number: self.sends + 1 }
    }

    /// Поручение ушло, ждём ответа. Не ушедшее сюда не попадает: ответа на него не будет.
    pub(crate) fn went(&mut self, project: PathBuf) {
        self.waiting.insert(project);
        self.sends += 1;
    }

    /// Пришёл ответ; `true` — отправленное название пора убрать из поля, где сейчас `field`.
    /// Набранное после отправки остаётся, и название, отправленное позже, ждёт своего ответа.
    pub(crate) fn answered(&mut self, sent: &Sent, written: bool, field: &str) -> bool {
        self.waiting.remove(&sent.project);
        written && self.latest(sent) && field.trim() == sent.title
    }
}
