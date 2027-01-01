//! Готовая «Автоматика» вместо диска: настоящие типы ядра из JSON макета.
use std::sync::Mutex;

use bdvr::how::Uncalled;
use bdvr::kinds::Rules;
use bdvr::settings::Value;
use bdvr::whatif::{Fix, Missed, Night, WhatIf};
use bdvr_desk::auto::Seen;
use bdvr_desk::settings::No;
use bdvr_native::state::Automation;

#[derive(serde::Deserialize, Default)]
pub struct Shot {
    rules: Rules,
    nights: Vec<(String, usize)>,
    actual: usize,
    /// Название задачи, которую пропустила бы.
    missed: Vec<String>,
}

pub struct Ready {
    seen: Mutex<Seen>,
    forecast: WhatIf,
}

impl Ready {
    pub fn new(shot: Shot) -> Self {
        let seen = Seen {
            chosen: shot.rules.clone(),
            rules: shot.rules,
            base: "develop".into(),
            release: Some("main".into()),
            hold: true,
            ..Seen::default()
        };
        let nights = shot.nights.into_iter().enumerate().map(|(i, (day, would))| Night {
            day: day.parse().expect("ночь макета"),
            would,
            actual: if i == 0 { shot.actual } else { 0 },
        });
        let missed = shot.missed.into_iter().map(|title| Missed { issue: title.clone(), title, fix: Fix::Plan });
        let forecast = WhatIf { nights: nights.collect(), missed: missed.collect() };
        Self { seen: Mutex::new(seen), forecast }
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

    fn hold(&self, on: bool) -> Result<(Option<Value>, bool), String> {
        self.seen.lock().expect("снимок").hold = on;
        Ok((None, on))
    }

    fn forecast(&self, _: &Seen, _: &Rules, _: bool) -> Option<WhatIf> {
        Some(self.forecast.clone())
    }
}
