//! Откуда окно берёт изменения перед слиянием: из git и доски проекта, а на снимках макета — готовые.
use std::sync::Arc;

use bdvr_desk::diff::{self, Lines, Review};

use super::{Place, State};
use crate::words;

/// Читает git: звать не на кадре. Ошибка — уже словами для человека.
pub trait Diffs: Send + Sync {
    fn review(&self, issue: &str) -> Result<Review, String>;
    fn lines(&self, issue: &str, path: &str) -> Result<Lines, String>;
}

impl Diffs for Place {
    fn review(&self, issue: &str) -> Result<Review, String> {
        diff::review(&self.home, &self.project, issue).map_err(|e| words::refusal(&e))
    }

    fn lines(&self, issue: &str, path: &str) -> Result<Lines, String> {
        diff::lines(&self.home, &self.project, issue, path).map_err(|e| words::refusal(&e))
    }
}

impl State {
    /// Готовые изменения вместо git — для снимков макета.
    pub fn read_by(&mut self, source: Arc<dyn Diffs>) {
        self.diffs = Some(source);
    }

    pub fn diffs(&self) -> Option<Arc<dyn Diffs>> {
        let own = || self.place.clone().map(|p| Arc::new(p) as Arc<dyn Diffs>);
        self.diffs.clone().or_else(own)
    }
}
