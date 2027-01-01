//! Откуда комната «Автоматика» берёт выбранное и кто его записывает: ядро, а на снимках макета — готовое.
use std::sync::Arc;

use bdvr::advice::{self, Advice, Kept};
use bdvr::decided::Back;
use bdvr::flow::{Flow, Land};
use bdvr::how::Uncalled;
use bdvr::kinds::Rules;
use bdvr::settings::{self, Origin, Value};
use bdvr::whatif::{self, WhatIf};
use bdvr_desk::act;
use bdvr_desk::auto::{self, Seen};
use bdvr_desk::decided::{self, Log};
use bdvr_desk::settings::{self as files, No, Schedule};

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
    /// Записывает настройку в файл человека; `true` — идущая очередь возьмёт её после `resume`.
    fn set(&self, key: &'static str, value: Option<Value>, sure: bool) -> Result<bool, No>;
    /// То же, что `bdvr tidy --every` и `bdvr arch --every`.
    fn schedule(&self, what: Schedule, every: u32) -> Result<(), String>;
    /// Решения с прошлого вечера и отклонённые предложения.
    fn log(&self) -> Result<Log, String>;
    /// Делает возврат решения; `answer` — новый ответ агенту.
    fn back(&self, backs: &[Back], answer: &str) -> act::Result<()>;
    /// «Оставить как есть»: отдаёт все отклонённые.
    fn keep(&self, advice: &Advice) -> Result<Vec<Kept>, String>;
    /// Что предложить по прошлому; без обращения к диску.
    fn advice(&self, seen: &Seen, kept: &[Kept]) -> Vec<Advice> {
        let history = seen.history.as_ref();
        history.map_or_else(Vec::new, |h| advice::advise(h, &seen.chosen, &seen.project, seen.always, kept))
    }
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

    fn set(&self, key: &'static str, value: Option<Value>, sure: bool) -> Result<bool, No> {
        files::set(&self.home, &self.project, key, value, false, sure)?;
        Ok(auto::running(&self.home, &self.project))
    }

    fn schedule(&self, what: Schedule, every: u32) -> Result<(), String> {
        files::schedule(&self.home, &self.project, what, every)
    }

    fn log(&self) -> Result<Log, String> {
        decided::log(&self.home, &self.project)
    }

    fn back(&self, backs: &[Back], answer: &str) -> act::Result<()> {
        decided::back(&self.home, &self.project, backs, answer)
    }

    fn keep(&self, advice: &Advice) -> Result<Vec<Kept>, String> {
        decided::keep(&self.home, &self.project, advice)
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

    /// Какая вкладка «Автоматики» открыта.
    pub fn auto_tab(&self) -> usize {
        self.auto_tab
    }

    pub fn show_auto_tab(&mut self, tab: usize) {
        self.auto_tab = tab;
    }

    /// Окно переписало настройки само, мимо комнаты: ей пора прочитать заново.
    pub(crate) fn wrote(&mut self) {
        self.writes += 1;
    }

    pub(crate) fn writes(&self) -> u64 {
        self.writes
    }
}
