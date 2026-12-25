//! Порядок веток: кто вливает готовое, что уходит на сервер и откуда выпускают версии. Готовые наборы —
//! `TEMPLATES`: `bdvr flow` только записывает их ключи, а решают дальше сами ключи.

use serde::{Deserialize, Serialize};

use crate::settings::{self, Layer, Value};
use crate::setup;

/// Значения `git.land`, от свободного к строгому: проект может только добавить остановку.
pub const LANDS: &[&str] = &["auto", "ask", "pr"];

/// Значения `git.push`.
pub const PUSHES: &[&str] = &["none", "base", "all"];

/// Кто вливает готовое в основную ветку.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Land {
    /// Очередь, сразу после проверок.
    #[default]
    Auto,
    /// Очередь, но сначала код смотрит человек.
    Ask,
    /// Сервер: очередь открывает pull request, а примет его человек.
    Pr,
}

impl Land {
    pub fn word(self) -> &'static str {
        LANDS[self as usize]
    }
}

/// Что очередь отправляет на сервер.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Push {
    #[default]
    None,
    /// Основную ветку, когда в неё влито готовое.
    Base,
    /// Ещё и общую ветку, после каждой влитой задачи.
    All,
}

impl Push {
    pub fn word(self) -> &'static str {
        PUSHES[self as usize]
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Flow {
    pub land: Land,
    pub push: Push,
    /// Ветка выпусков: её двигают только `bdvr release` и срочное исправление.
    pub release: Option<String>,
    /// `queue.base` из файлов: флаг `--base` запуска основную ветку проекта не меняет.
    pub base: Option<String>,
    /// `git.secrets` выключен: ключей и паролей перед отправкой не искать.
    pub trusting: bool,
}

impl Flow {
    pub fn of(files: &[Layer]) -> Self {
        let text = |key| settings::find(key).ok().and_then(|e| settings::resolve(e, files).0.text().map(str::to_owned));
        let land =
            [Land::Auto, Land::Ask, Land::Pr].into_iter().find(|l| text("git.land").as_deref() == Some(l.word()));
        let push = [Push::None, Push::Base, Push::All].into_iter();
        let push = push.into_iter().find(|p| text("git.push").as_deref() == Some(p.word()));
        Self {
            land: land.unwrap_or_default(),
            push: push.unwrap_or_default(),
            release: text("git.release"),
            base: text("queue.base"),
            trusting: settings::find(settings::SECRETS).is_ok_and(|e| !settings::resolve(e, files).0.on()),
        }
    }

    /// Основная ветка: сюда вливается готовая работа.
    pub fn main(&self) -> &str {
        self.base.as_deref().unwrap_or(setup::BASE)
    }

    /// Говорит ли очередь с сервером.
    pub fn online(&self) -> bool {
        self.push != Push::None || self.land == Land::Pr
    }
}

/// Готовый порядок веток.
#[derive(Debug, PartialEq, Eq)]
pub struct Template {
    pub name: &'static str,
    pub land: Land,
    /// Работа идёт в `develop`, а в главную ветку — только выпуски. Нет — главная и есть основная.
    pub releases: bool,
    /// Без сервера этот порядок не работает.
    pub needs_server: bool,
}

pub const TEMPLATES: [Template; 4] = [
    Template { name: "git-flow", land: Land::Auto, releases: true, needs_server: false },
    Template { name: "review", land: Land::Ask, releases: true, needs_server: false },
    Template { name: "pr", land: Land::Pr, releases: true, needs_server: true },
    Template { name: "trunk", land: Land::Auto, releases: false, needs_server: false },
];

impl Template {
    pub fn find(name: &str) -> Option<&'static Self> {
        TEMPLATES.iter().find(|t| t.name == name)
    }

    /// Ключи этого порядка; `None` — ключ убирается. `main` — главная ветка проекта: `master` или `main`.
    /// Прежнюю отправку без `push` порядок выключает: оставшись молча, она удивила бы.
    pub fn keys(&self, main: &str, push: bool) -> [(&'static str, Option<Value>); 4] {
        let word = |text: &str| Some(Value::Text(text.to_owned().into()));
        [
            ("queue.base", word(self.base(main))),
            ("git.land", word(self.land.word())),
            ("git.push", word(if push || self.needs_server { Push::All } else { Push::None }.word())),
            ("git.release", if self.releases { word(main) } else { None }),
        ]
    }

    pub fn base<'a>(&self, main: &'a str) -> &'a str {
        if self.releases { setup::BASE } else { main }
    }

    /// Который из них сейчас действует; отправку на сервер выбирают отдельно, и порядка она не меняет. `None` — ни
    /// один: например, работа идёт в `develop`, а откуда выпускать, не выбрано.
    pub fn now(flow: &Flow) -> Option<&'static Self> {
        let develop = flow.main() == setup::BASE;
        TEMPLATES
            .iter()
            .find(|t| t.land == flow.land && t.releases == flow.release.is_some() && (t.releases || !develop))
    }
}
