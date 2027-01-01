//! Откуда экран «Уборка» берёт найденное и кто исполняет его кнопки: ядро, а на снимках макета — готовое.
use std::path::PathBuf;
use std::sync::Arc;

use bdvr::clean::{Item, Kind, Removed};
use bdvr::tidy::Spot;
use bdvr_desk::clean::{self, Seen};

use super::{Place, State};

/// Всё здесь читает диск и git, а `search` ещё и платит модели: звать не на кадре.
pub trait Cleaner: Send + Sync {
    fn seen(&self) -> Result<Seen, String>;
    fn wipe(&self, items: &[Item]) -> Result<Removed, String>;
    fn auto(&self, kind: Kind, on: bool) -> Result<(), String>;
    fn record(&self, spots: &[Spot]) -> Result<Vec<String>, String>;
    fn hide(&self, spot: &Spot) -> Result<(), String>;
    fn search(&self) -> Result<Vec<String>, String>;
    fn commits(&self, branch: &str) -> Result<Vec<String>, String>;
    fn open(&self, path: &str, line: u32) -> Result<(), String>;
    /// Где это на диске: для «Показать».
    fn located(&self, path: &str) -> PathBuf;
}

impl Cleaner for Place {
    fn seen(&self) -> Result<Seen, String> {
        clean::seen(&self.home, &self.project)
    }

    fn wipe(&self, items: &[Item]) -> Result<Removed, String> {
        clean::wipe(&self.home, &self.project, items)
    }

    fn auto(&self, kind: Kind, on: bool) -> Result<(), String> {
        clean::auto(&self.home, &self.project, kind, on)
    }

    fn record(&self, spots: &[Spot]) -> Result<Vec<String>, String> {
        clean::record(&self.home, &self.project, spots)
    }

    fn hide(&self, spot: &Spot) -> Result<(), String> {
        clean::hide(&self.home, &self.project, spot)
    }

    fn search(&self) -> Result<Vec<String>, String> {
        clean::search(&self.home, &self.project)
    }

    fn commits(&self, branch: &str) -> Result<Vec<String>, String> {
        clean::commits(&self.project, branch)
    }

    fn open(&self, path: &str, line: u32) -> Result<(), String> {
        clean::open(&self.home, &self.project, path, line)
    }

    fn located(&self, path: &str) -> PathBuf {
        self.project.join(path)
    }
}

impl State {
    /// Готовое вместо диска и модели — для снимков макета и тестов.
    pub fn clean_by(&mut self, source: Arc<dyn Cleaner>) {
        self.cleaner = Some(source);
    }

    pub fn cleaner(&self) -> Option<Arc<dyn Cleaner>> {
        let own = || self.place.clone().map(|p| Arc::new(p) as Arc<dyn Cleaner>);
        self.cleaner.clone().or_else(own)
    }
}
