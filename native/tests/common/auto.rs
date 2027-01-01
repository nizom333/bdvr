//! Готовая «Автоматика» вместо диска: настоящие типы ядра из JSON макета.
use std::sync::{Arc, Mutex};

use bdvr::advice::{Advice, Kept};
use bdvr::decided::{Back, Shown, What};
use bdvr::how::Uncalled;
use bdvr::kinds::Rules;
use bdvr::settings::{self, Origin, Value};
use bdvr::whatif::{Fix, Missed, Night, WhatIf};
use bdvr_desk::act;
use bdvr_desk::auto::Seen;
use bdvr_desk::decided::Log;
use bdvr_desk::settings::{No, Schedule};
use bdvr_native::state::{Automation, Held};
use jiff::civil::{Time, date};
use jiff::tz::TimeZone;

#[derive(serde::Deserialize, Default)]
pub struct Shot {
    rules: Rules,
    nights: Vec<(String, usize)>,
    actual: usize,
    /// Название задачи, которую пропустила бы.
    missed: Vec<String>,
    /// Открытая вкладка.
    #[serde(default)]
    pub tab: usize,
    #[serde(default)]
    decided: Vec<Row>,
    #[serde(default)]
    advice: Vec<Advice>,
    /// Файл настроек человека, как он лежит на диске.
    #[serde(default)]
    settings: serde_json::Value,
    /// Расписания доски: уборка и архитектура.
    #[serde(default)]
    every: [u32; 2],
}

/// Строка «Решила сама»: время местное, чтобы на экране было как в макете.
#[derive(serde::Deserialize)]
struct Row {
    time: Time,
    /// Пусто — решение обо всей очереди.
    #[serde(default)]
    title: String,
    case: String,
    what: String,
    why: String,
    /// `revert`, `answer` или `flaky`.
    back: Option<String>,
}

impl Row {
    fn shown(self, i: usize) -> Shown {
        let at = TimeZone::system().to_timestamp(date(2026, 12, 25).to_datetime(self.time)).expect("время макета");
        let issue = (!self.title.is_empty()).then(|| format!("shop-{i}"));
        let what = match self.back.as_deref() {
            Some("revert") => Some(What::Revert),
            Some("answer") => Some(What::Answer),
            Some("flaky") => Some(What::Flaky),
            _ => None,
        };
        let base = (what == Some(What::Revert)).then(|| "develop".into());
        let issue_of = issue.clone().unwrap_or_default();
        let back = what.map(|what| Back { what, issue: issue_of.clone(), base, command: String::new() });
        let case = CASES.into_iter().find(|c| *c == self.case).expect("случай макета");
        Shown { at, issue, title: self.title, case, what: self.what, why: self.why, back: back.into_iter().collect() }
    }
}

const CASES: [&str; 9] =
    ["repeated", "after_limit", "by_clock", "merged", "landed", "stronger", "answered", "accepted", "risky"];

pub struct Ready {
    seen: Mutex<Seen>,
    forecast: WhatIf,
    log: Mutex<Log>,
    advice: Mutex<Vec<Advice>>,
    /// Что попросили вернуть, с ответом агенту.
    pub returned: Arc<Mutex<Vec<(String, What, String)>>>,
}

impl Ready {
    pub fn new(shot: Shot) -> Self {
        let seen = Seen {
            chosen: shot.rules.clone(),
            rules: shot.rules,
            base: "develop".into(),
            release: Some("main".into()),
            hold: true,
            every: shot.every,
            layers: vec![settings::layer(Origin::Person, &shot.settings.to_string()).0],
            ..Seen::default()
        };
        let nights = shot.nights.into_iter().enumerate().map(|(i, (day, would))| Night {
            day: day.parse().expect("ночь макета"),
            would,
            actual: if i == 0 { shot.actual } else { 0 },
        });
        let missed = shot.missed.into_iter().map(|title| Missed { issue: title.clone(), title, fix: Fix::Plan });
        let forecast = WhatIf { nights: nights.collect(), missed: missed.collect() };
        let decided = shot.decided.into_iter().enumerate().map(|(i, row)| row.shown(i));
        let log = Log { decided: decided.collect(), kept: Vec::new() };
        Self {
            seen: Mutex::new(seen),
            forecast,
            log: Mutex::new(log),
            advice: Mutex::new(shot.advice),
            returned: Arc::default(),
        }
    }
}

impl Automation for Ready {
    fn seen(&self) -> Result<Seen, String> {
        Ok(self.seen.lock().expect("снимок").clone())
    }

    fn choose(&self, chosen: Option<Rules>, _: bool) -> Result<Vec<String>, No> {
        let mut seen = self.seen.lock().expect("снимок");
        seen.chosen = chosen.clone().unwrap_or_default();
        (seen.rules, seen.picked) = (seen.chosen.clone(), chosen);
        Ok(Vec::new())
    }

    fn call(&self, accept: bool, always: bool) -> Result<Option<Uncalled>, String> {
        let mut seen = self.seen.lock().expect("снимок");
        (seen.accept, seen.always) = (accept, always);
        Ok(None)
    }

    fn hold(&self, on: bool) -> Result<Held, String> {
        self.seen.lock().expect("снимок").hold = on;
        Ok(Held { was: None, holds: on, running: false })
    }

    fn set(&self, key: &'static str, value: Option<Value>, _: bool) -> Result<bool, No> {
        let mut seen = self.seen.lock().expect("снимок");
        let entry = settings::find(key).map_err(No::Refused)?;
        seen.layers = settings::rewritten(&seen.layers, Origin::Person, entry, value);
        Ok(false)
    }

    fn schedule(&self, what: Schedule, every: u32) -> Result<(), String> {
        self.seen.lock().expect("снимок").every[usize::from(what == Schedule::Arch)] = every;
        Ok(())
    }

    fn log(&self) -> Result<Log, String> {
        Ok(self.log.lock().expect("записи").clone())
    }

    fn back(&self, backs: &[Back], answer: &str) -> act::Result<()> {
        let mut log = self.log.lock().expect("записи");
        for back in backs {
            self.returned.lock().expect("возвраты").push((back.issue.clone(), back.what, answer.to_owned()));
            log.decided.iter_mut().for_each(|one| one.back.retain(|b| b.issue != back.issue));
        }
        Ok(())
    }

    fn keep(&self, advice: &Advice) -> Result<Vec<Kept>, String> {
        self.advice.lock().expect("предложения").retain(|a| a.subject != advice.subject);
        Ok(Vec::new())
    }

    fn advice(&self, seen: &Seen, _: &[Kept]) -> Vec<Advice> {
        let all = self.advice.lock().expect("предложения");
        all.iter().filter(|a| a.apply(&seen.chosen) != seen.chosen).cloned().collect()
    }

    fn forecast(&self, _: &Seen, _: &Rules, _: bool) -> Option<WhatIf> {
        Some(self.forecast.clone())
    }
}
