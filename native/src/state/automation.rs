//! Откуда комната «Автоматика» берёт выбранное и кто его записывает: ядро, а на снимках макета — готовое.
use std::sync::Arc;

use bdvr::flow::{Flow, Land};
use bdvr::how::Uncalled;
use bdvr::kinds::Rules;
use bdvr::settings::{self, Origin, Value};
use bdvr::whatif::{self, WhatIf};
use bdvr_desk::auto::{self, Seen};
use bdvr_desk::settings::{self as files, No};

use super::{Place, State};

/// Что вышло из переключателя перед основной веткой.
pub struct Held {
    /// Что человек писал раньше.
    pub was: Option<Value>,
    /// Ждёт ли теперь.
    pub holds: bool,
    /// Идущая очередь помнит прежнее до `resume`.
    pub running: bool,
}

/// Чтение и запись идут на диск: звать не на кадре.
pub trait Automation: Send + Sync {
    fn seen(&self) -> Result<Seen, String>;
    fn choose(&self, chosen: Option<Rules>, sure: bool) -> Result<Vec<String>, No>;
    fn call(&self, accept: bool, always: bool) -> Result<Option<Uncalled>, String>;
    /// Ждать ли перед основной веткой.
    fn hold(&self, on: bool) -> Result<Held, String>;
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

    fn hold(&self, on: bool) -> Result<Held, String> {
        let entry = settings::find("git.land")?;
        let was = files::read(&self.home, &self.project).layers;
        // Переключатель знает только «ждать» и «не ждать»: pull request он затёр бы.
        if Flow::of(&was).land == Land::Pr {
            return Err(crate::auto::words::LAND_PR.into());
        }
        let was = settings::written(&was, Origin::Person, entry);
        let value = Value::Text(if on { "ask" } else { "auto" }.into());
        // Остановка перед веткой — не проверка: согласия, как и окно настроек, не спрашивает.
        let now =
            files::set(&self.home, &self.project, "git.land", Some(value), false, false).map_err(|no| match no {
                No::Refused(why) => why,
                No::Weakens => crate::commands::words::WEAKENS.into(),
            })?;
        let holds = Flow::of(&now.layers).land != Land::Auto;
        Ok(Held { was, holds, running: auto::running(&self.home, &self.project) })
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
