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

    pub(crate) fn sent(&mut self, project: PathBuf, title: String) -> Sent {
        self.waiting.insert(project.clone());
        self.sends += 1;
        Sent { project, title, number: self.sends }
    }

    /// Пришёл ответ; `true` — отправленное название пора убрать из поля, где сейчас `field`.
    /// Набранное после отправки остаётся, и название, отправленное позже, ждёт своего ответа.
    pub(crate) fn answered(&mut self, sent: &Sent, written: bool, field: &str) -> bool {
        self.waiting.remove(&sent.project);
        written && sent.number == self.sends && field.trim() == sent.title
    }
}
