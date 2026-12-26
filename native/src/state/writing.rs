//! Куда отправлено название новой задачи и ответа ещё нет.
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::{Rc, Weak};

/// Метка жива, пока ждут ответа: `perform` держит `then` до него и роняет, даже когда не зовёт, — после смены
/// проекта. Снимать её в самом `then` нельзя: она останется навсегда.
#[derive(Default)]
pub(crate) struct Writing(HashMap<PathBuf, Weak<()>>);

impl Writing {
    pub(crate) fn waits(&self, project: Option<&PathBuf>) -> bool {
        project.and_then(|p| self.0.get(p)).is_some_and(|mark| mark.strong_count() > 0)
    }

    /// `mark` отдают в `then`.
    pub(crate) fn sent(&mut self, project: Option<PathBuf>, mark: &Rc<()>) {
        if let Some(project) = project {
            self.0.insert(project, Rc::downgrade(mark));
        }
    }
}
