//! Откуда экран «Итоги» берёт сводку и кто исполняет его кнопки: ядро, а на снимках макета — готовое.
use std::sync::Arc;

use bdvr::decided::Back;
use bdvr_desk::act::{self, Act};
use bdvr_desk::decided;
use bdvr_desk::digest::{self, Night};

use super::{Place, State};

/// Всё здесь читает доску и git, а возвраты ещё и проверяют проект: звать не на кадре.
pub trait Digester: Send + Sync {
    fn night(&self, week: bool) -> Result<Night, String>;
    fn act(&self, act: Act) -> act::Result<()>;
    fn back(&self, backs: &[Back]) -> act::Result<()>;
}

impl Digester for Place {
    fn night(&self, week: bool) -> Result<Night, String> {
        digest::night(&self.home, &self.project, week)
    }

    fn act(&self, act: Act) -> act::Result<()> {
        act::perform(&self.home, &self.project, act)
    }

    fn back(&self, backs: &[Back]) -> act::Result<()> {
        decided::back(&self.home, &self.project, backs, "")
    }
}

impl State {
    /// Готовое вместо доски — для снимков макета и тестов.
    pub fn digest_by(&mut self, source: Arc<dyn Digester>) {
        self.digester = Some(source);
    }

    pub fn digester(&self) -> Option<Arc<dyn Digester>> {
        let own = || self.place.clone().map(|p| Arc::new(p) as Arc<dyn Digester>);
        self.digester.clone().or_else(own)
    }

    pub fn digest_week(&self) -> bool {
        self.digest_week
    }

    pub fn show_week(&mut self, week: bool) {
        self.digest_week = week;
    }
}
