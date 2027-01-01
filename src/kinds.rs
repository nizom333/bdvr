//! Правила «когда звать» по видам задач: какого вида задача и на чём её остановить. Без модели: вид
//! виден по меткам, типу и путям файлов.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::model::Issue;
use crate::rate::{self, Level};
use crate::{forest, work};

/// Остановки одного вида. Запись читают и прежние, и следующие версии: незнакомое поле пропускается,
/// недостающее — «не останавливать».
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rule {
    /// Перед кодом: показать план.
    pub code: bool,
    /// Перед слиянием.
    pub merge: bool,
}

/// Слово настройки «остановок нет».
pub const NONE: &str = "none";
const CODE: &str = "code";
const MERGE: &str = "merge";
/// Слова остановок в настройках, по ходу задачи.
pub const STOPS: [&str; 2] = [CODE, MERGE];

impl Rule {
    /// Из слов через запятую; `None` — слово незнакомо или их нет.
    pub fn parse(text: &str) -> Option<Self> {
        let mut rule = Self::default();
        if text.trim() == NONE {
            return Some(rule);
        }
        for word in text.split(',') {
            match word.trim() {
                CODE => rule.code = true,
                MERGE => rule.merge = true,
                _ => return None,
            }
        }
        Some(rule)
    }

    fn has(self) -> [(&'static str, bool); 2] {
        [(CODE, self.code), (MERGE, self.merge)]
    }

    pub fn words(self) -> Vec<&'static str> {
        self.has().into_iter().filter(|(_, on)| *on).map(|(word, _)| word).collect()
    }

    /// Как записано в настройках.
    pub fn text(self) -> String {
        if self == Self::default() { NONE.into() } else { self.words().join(",") }
    }

    /// Остановки обоих.
    #[must_use]
    pub fn join(self, other: Self) -> Self {
        Self { code: self.code || other.code, merge: self.merge || other.merge }
    }

    /// Остановки, которых нет у `other`.
    #[must_use]
    pub fn beyond(self, other: Self) -> Self {
        Self { code: self.code && !other.code, merge: self.merge && !other.merge }
    }
}

/// Виды, которые очередь узнаёт сама.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Simple,
    Medium,
    Hard,
    Bug,
    /// Деньги и вход.
    Money,
    Database,
    /// Тронуты проверки.
    Checks,
}

impl Kind {
    pub const ALL: [Self; 7] =
        [Self::Simple, Self::Medium, Self::Hard, Self::Bug, Self::Money, Self::Database, Self::Checks];

    /// Ключ настройки.
    pub fn key(self) -> &'static str {
        match self {
            Self::Simple => "stops.simple",
            Self::Medium => "stops.medium",
            Self::Hard => "stops.hard",
            Self::Bug => "stops.bug",
            Self::Money => "stops.money",
            Self::Database => "stops.database",
            Self::Checks => "stops.checks",
        }
    }
}

/// Признак своего вида.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sign {
    Label(String),
    /// Файл или папка от корня проекта.
    Path(String),
}

/// Вид, который назвал человек.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Own {
    pub name: String,
    pub sign: Sign,
    #[serde(default)]
    pub rule: Rule,
}

/// Правила по видам. По умолчанию их нет.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    /// По ключу настройки, а не по [`Kind`]: вид следующей версии не должен ломать чтение доски.
    known: BTreeMap<String, Rule>,
    pub own: Vec<Own>,
}

/// Что задача изменила на самом деле: до кода об этом говорит только её описание.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Touched {
    pub paths: Vec<String>,
    /// Убран тест или изменены настройки проверок.
    pub checks: bool,
}

impl Rules {
    /// Правило вида; `None` — о нём ничего не сказано.
    pub fn get(&self, kind: Kind) -> Option<Rule> {
        self.known.get(kind.key()).copied()
    }

    pub fn set(&mut self, kind: Kind, rule: Rule) {
        self.known.insert(kind.key().into(), rule);
    }

    /// Правила человека и поверх них проекта: проект только добавляет остановки.
    #[must_use]
    pub fn with(&self, project: &Self) -> Self {
        let mut all = self.clone();
        for (key, rule) in &project.known {
            let was = all.known.entry(key.clone()).or_default();
            *was = was.join(*rule);
        }
        for new in &project.own {
            match all.own.iter_mut().find(|o| o.name == new.name && o.sign == new.sign) {
                Some(same) => same.rule = same.rule.join(new.rule),
                None => all.own.push(new.clone()),
            }
        }
        all
    }

    /// Остановки человека, которые файл проекта хотел бы снять: вид и что осталось.
    pub fn kept(&self, project: &Self) -> Vec<(String, Rule)> {
        let known = project.known.iter().filter_map(|(key, rule)| Some((key, self.known.get(key)?.beyond(*rule))));
        let own = project.own.iter().flat_map(|new| {
            let same = self.own.iter().filter(move |o| o.name == new.name);
            same.map(move |o| (&o.name, o.rule.beyond(new.rule)))
        });
        known.chain(own).filter(|(_, left)| *left != Rule::default()).map(|(name, left)| (name.clone(), left)).collect()
    }

    /// Ни одно правило ничего не останавливает.
    pub fn idle(&self) -> bool {
        self.known.values().chain(self.own.iter().map(|o| &o.rule)).all(|rule| *rule == Rule::default())
    }

    /// Нужна ли оценка сложности и риска раньше кода: без неё неизвестно, показывать ли план.
    pub fn rates_first(&self) -> bool {
        let rated =
            |sign: &Sign| matches!(sign, Sign::Label(l) if l.starts_with("complexity:") || l.starts_with("risk:"));
        [Kind::Simple, Kind::Medium, Kind::Hard, Kind::Money].iter().any(|k| self.get(*k).is_some_and(|r| r.code))
            || self.own.iter().any(|o| o.rule.code && rated(&o.sign))
    }

    /// Остановки задачи по всем её видам. Свой режим сильнее: у задачи с ним их нет.
    fn of(&self, is: &Issue, begun: Option<Level>, touched: &Touched) -> Rule {
        if self.idle() || rate::moded(is) {
            return Rule::default();
        }
        let mut paths = forest::changing(&is.description);
        paths.extend(touched.paths.iter().cloned());
        let known = kinds(is, begun, &paths, touched.checks).into_iter().filter_map(|kind| self.get(kind));
        let own = self.own.iter().filter(|o| o.sign.fits(is, &paths)).map(|o| o.rule);
        known.chain(own).fold(Rule::default(), Rule::join)
    }
}

impl Sign {
    fn fits(&self, is: &Issue, paths: &BTreeSet<String>) -> bool {
        match self {
            Self::Label(label) => is.labels.contains(label),
            Self::Path(wanted) => {
                // git называет пути от корня репозитория, а проект бывает в его подпапке; регистр macOS не различает.
                let wanted = format!("/{}/", wanted.trim_matches('/').to_lowercase());
                paths.iter().any(|path| format!("/{}/", path.to_lowercase()).contains(&wanted))
            }
        }
    }
}

fn kinds(is: &Issue, begun: Option<Level>, paths: &BTreeSet<String>, checks: bool) -> Vec<Kind> {
    // Метку могли сменить посреди работы: тогда задача обоих видов.
    let now = Level::of(is).or(begun).unwrap_or(Level::Medium);
    let levels = [
        (Kind::Simple, Level::Simple),
        // Неоценённую и запускают как обычную.
        (Kind::Medium, Level::Medium),
        (Kind::Hard, Level::Hard),
    ]
    .map(|(kind, level)| (kind, now == level || begun == Some(level)));
    let signs = [
        (Kind::Bug, is.issue_type == "bug"),
        (Kind::Money, rate::risky(is) || paths.iter().any(|p| work::is_access(p))),
        (Kind::Database, paths.iter().any(|p| work::is_migration(p))),
        (Kind::Checks, checks || paths.iter().any(|p| work::is_check(p))),
    ];
    levels.into_iter().chain(signs).filter(|(_, on)| *on).map(|(kind, _)| kind).collect()
}

/// Показать ли план до кода. `always` — «Звать меня: всегда»; `coded` — код уже есть: задним числом плана
/// просит только свой режим задачи.
pub fn before_code(is: &Issue, always: bool, rules: &Rules, coded: bool) -> bool {
    rate::steps(is, always && !coded) || !coded && rules.of(is, None, &Touched::default()).code
}

/// Вливать ли только по слову человека. `begun` — с какой сложностью задачу запускали.
pub fn before_merge(is: &Issue, always: bool, rules: &Rules, begun: Option<Level>, touched: &Touched) -> bool {
    rate::stops(is, always) || rules.of(is, begun, touched).merge
}
