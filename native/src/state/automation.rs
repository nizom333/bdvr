//! Откуда комната «Автоматика» берёт выбранное и кто его записывает: ядро, а на снимках макета — готовое.
use std::sync::Arc;

use bdvr::how::Uncalled;
use bdvr::kinds::Rules;
use bdvr::settings::{self, Origin, Value};
use bdvr::whatif::{self, WhatIf};
use bdvr_desk::auto::{self, Seen};
use bdvr_desk::settings::{self as files, No};

use super::{Place, State};

/// Чтение и запись идут на диск: звать не на кадре.
pub trait Automation: Send + Sync {
    fn seen(&self) -> Result<Seen, String>;
    fn choose(&self, chosen: Option<Rules>, sure: bool) -> Result<Vec<String>, No>;
    fn call(&self, accept: bool, always: bool) -> Result<Option<Uncalled>, String>;
    /// Ждать ли перед основной веткой. Отдаёт, что человек писал раньше, и что действует теперь.
    fn hold(&self, on: bool) -> Result<(Option<Value>, bool), String>;
    /// Что было бы прошлыми ночами; без обращения к диску.
    fn forecast(&self, seen: &Seen, rules: &Rules, always: bool) -> Option<WhatIf> {
        seen.history.as_ref().map(|history| whatif::what_if(history, rules, always, &jiff::ZonedDateTime::now()))
    }
}

impl Automation for Place {
    fn seen(&self) -> Result<Seen, String> {
        auto::seen(&self.home, &self.project)
    }

    fn choose(&self, chosen: Option<Rules>, sure: bool) -> Result<Vec<String>, No> {
        auto::choose(&self.home, &self.project, chosen, sure)
    }

    fn call(&self, accept: bool, always: bool) -> Result<Option<Uncalled>, String> {
        auto::call(&self.home, &self.project, accept, always)
    }

    fn hold(&self, on: bool) -> Result<(Option<Value>, bool), String> {
        let entry = settings::find("git.land")?;
        let was = files::read(&self.home, &self.project).layers;
        let was = settings::written(&was, Origin::Person, entry);
        let value = Value::Text(if on { "ask" } else { "auto" }.into());
        // Остановка перед веткой — не проверка: согласия, как и окно настроек, не спрашивает.
        let now =
            files::set(&self.home, &self.project, "git.land", Some(value), false, false).map_err(|no| match no {
                No::Refused(why) => why,
                No::Weakens => crate::commands::words::WEAKENS.into(),
            })?;
        Ok((was, bdvr::flow::Flow::of(&now.layers).land != bdvr::flow::Land::Auto))
    }
}

impl State {
    /// Готовое вместо диска — для снимков макета и тестов.
    pub fn automate_by(&mut self, source: Arc<dyn Automation>) {
        self.automation = Some(source);
    }

    pub fn automation(&self) -> Option<Arc<dyn Automation>> {
        let own = || self.place.clone().map(|p| Arc::new(p) as Arc<dyn Automation>);
        self.automation.clone().or_else(own)
    }

    /// Окно переписало настройки само, мимо комнаты: ей пора прочитать заново.
    pub(crate) fn wrote(&mut self) {
        self.writes += 1;
    }

    pub(crate) fn writes(&self) -> u64 {
        self.writes
    }
}
