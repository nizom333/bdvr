//! Что очередь решила без человека: что сделала, почему и чем это вернуть. Сама запись ничего не решает, а возврат
//! считается заново при каждом показе: сделанный или уже невозможный не предлагают.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use anyhow::Result;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::board::{Board, Demand, Flaky};
use crate::engine::{Engine, Queue, Why, Words};
use crate::flaky;
use crate::rate::Level;
use crate::revert::{self, Span};
use crate::work::Work;
use crate::{digest, words};

/// Запись доски: решения от старого к новому.
const KEY: &str = "decided";

/// Сколько решений помнить: их читают и за неделю, а запись переписывается целиком.
const KEPT: usize = 500;

/// Одно решение очереди.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decided {
    pub at: Timestamp,
    /// Задача, эпик или группа; `None` — вся очередь.
    pub issue: Option<String>,
    #[serde(flatten)]
    pub case: Case,
}

/// Что случилось и всё, из чего складываются причина и возврат.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "case", rename_all = "snake_case")]
pub enum Case {
    /// Проверка упала и прошла на том же коде. `fell` — время этого падения в `bdvr flaky`.
    Repeated {
        fell: Timestamp,
        line: String,
    },
    /// Лимит подписки сбросился.
    AfterLimit {
        until: Timestamp,
    },
    /// Задача влита в общую ветку; `to` — её конец.
    Merged {
        into: String,
        to: String,
    },
    /// Эпик или группа влиты в основную ветку.
    Landed {
        into: String,
        base: String,
        to: String,
        tasks: Vec<String>,
    },
    /// `from` — сессия прежней модели.
    Stronger {
        level: Level,
        from: String,
        why: String,
    },
    /// Вопрос отдан агенту; `asked` — когда он спросил, `waited` — сколько секунд ждали человека.
    Answered {
        question: String,
        advised: Option<String>,
        asked: Timestamp,
        waited: i64,
    },
    /// Убранные тесты и изменённые скиллы задачи.
    Accepted {
        into: String,
        lines: Vec<String>,
    },
    /// Места готовой работы, о которых человека обычно спрашивают; `to` — её конец.
    Risky {
        into: String,
        to: String,
        places: Vec<String>,
        tasks: Vec<String>,
    },
    ByClock {
        begin: Timestamp,
    },
}

impl Case {
    /// Об одном ли событии речь: очередь, которую прервали между решением и делом, решает то же ещё раз.
    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Stronger { level, from, .. }, Self::Stronger { level: l, from: f, .. }) => (level, from) == (l, f),
            (Self::Answered { question, asked, .. }, Self::Answered { question: q, asked: a, .. }) => {
                (question, asked) == (q, a)
            }
            (Self::Merged { to, .. }, Self::Merged { to: t, .. })
            | (Self::Landed { to, .. }, Self::Landed { to: t, .. })
            | (Self::Risky { to, .. }, Self::Risky { to: t, .. }) => to == t,
            _ => self == other,
        }
    }
}

/// Что решил сам движок за один шаг. Слово человека сюда не попадает: его выполняют до шага.
pub fn between(before: &Queue, after: &Queue, now: Timestamp) -> Vec<Decided> {
    let one = |issue: Option<&String>, case| Decided { at: now, issue: issue.cloned(), case };
    let mut all = Vec::new();
    if let Some(begin) = before.begin.filter(|at| *at <= now && after.begin.is_none()) {
        all.push(one(None, Case::ByClock { begin }));
    }
    // Один сброс возвращает сразу все задачи аккаунта: это одно решение, а не по одному на задачу.
    let back: BTreeSet<_> = before
        .parked
        .iter()
        .filter_map(|p| match p.why {
            Why::Limit { until } if until <= now && after.job(&p.issue).is_some() => Some(until),
            _ => None,
        })
        .collect();
    all.extend(back.into_iter().map(|until| one(None, Case::AfterLimit { until })));
    for (issue, raise) in &after.raised {
        if before.raised.get(issue).is_some_and(|old| old.level == raise.level) {
            continue;
        }
        let why = match after.job(issue).map(|j| &j.words) {
            Some(Words::Fix(flaw)) => words::line(&words::flaw(flaw)),
            _ => String::new(),
        };
        all.push(one(Some(issue), Case::Stronger { level: raise.level, from: raise.from.clone(), why }));
    }
    all
}

/// Записывает решение. Об уже записанном событии второй записи нет.
pub fn add(board: &Board, one: Decided) -> Result<()> {
    let mut all: Vec<Decided> = board.note(KEY)?.unwrap_or_default();
    if all.iter().any(|old| old.issue == one.issue && old.case.same(&one.case)) {
        return Ok(());
    }
    all.push(one);
    let old = all.len().saturating_sub(KEPT);
    board.put(KEY, &all.split_off(old))
}

/// Запись доски: когда общая ветка последний раз дошла до основной и до какой. Своей ветки у влитого уже нет, и
/// откатывать задачу надо в основной.
fn landing(into: &str) -> String {
    format!("landed {into}")
}

/// Общая ветка `into` дошла до `base`, кто бы её ни влил.
pub fn landed(board: &Board, into: &str, base: &str, at: Timestamp) -> Result<()> {
    board.put(&landing(into), &(at, base))
}

/// Что сейчас известно о последствиях решений.
#[derive(Debug, Clone, Default)]
pub struct Now {
    /// Слияния задач.
    pub spans: BTreeMap<String, Vec<Span>>,
    /// Общие ветки, дошедшие до основной: когда и до какой.
    pub landed: BTreeMap<String, (Timestamp, String)>,
    pub flaky: Vec<Flaky>,
    /// Строки падения, о которых задача уже есть.
    pub filed: BTreeSet<String>,
    /// Задачи, которым сейчас можно ответить.
    pub answers: BTreeSet<String>,
}

/// Возврат тем, что bdvr уже умеет.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Back {
    pub what: What,
    pub issue: String,
    /// Из какой ветки убрать; только у отката.
    pub base: Option<String>,
    pub command: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    /// Убрать работу задачи из ветки.
    Revert,
    /// Ответить агенту иначе.
    Answer,
    /// Завести задачу о нестабильной проверке.
    Flaky,
}

/// Чем вернуть решение сейчас; пусто — нечем или уже вернули. У эпика — по откату на задачу, с последней.
pub fn back(one: &Decided, now: &Now) -> Vec<Back> {
    let revert = |issue: &str, into: &str| -> Option<Back> {
        now.spans.get(issue)?.iter().find(|s| s.undone.is_none())?;
        let base = now.landed.get(into).filter(|(at, _)| *at >= one.at).map_or(into, |(_, base)| base);
        let command = format!("bdvr revert {} --base {}", digest::quote(issue), digest::quote(base));
        Some(Back { what: What::Revert, issue: issue.to_owned(), base: Some(base.to_owned()), command })
    };
    let each = |tasks: &[String], into: &str| tasks.iter().rev().filter_map(|t| revert(t, into)).collect();
    let issue = one.issue.as_deref().unwrap_or_default();
    match &one.case {
        Case::Merged { into, to } => {
            // Задачу могли откатить и влить заново: это уже другое решение.
            let whole = now.spans.get(issue).is_some_and(|all| all.iter().any(|s| s.to == *to && s.undone.is_none()));
            revert(issue, into).filter(|_| whole).into_iter().collect()
        }
        Case::Accepted { into, .. } => revert(issue, into).into_iter().collect(),
        Case::Landed { base, tasks, .. } => each(tasks, base),
        Case::Risky { into, tasks, .. } => each(tasks, into),
        Case::Answered { .. } if now.answers.contains(issue) => vec![Back {
            what: What::Answer,
            issue: issue.to_owned(),
            base: None,
            command: format!("bdvr answer {} \"…\"", digest::quote(issue)),
        }],
        Case::Repeated { fell, .. } => {
            let kept = now.flaky.iter().find(|f| f.at == *fell && f.issue == issue);
            let new = kept.is_some_and(|f| !flaky::keys(&f.tail).iter().any(|key| now.filed.contains(key)));
            let command = format!("bdvr flaky --task {}", digest::quote(issue));
            new.then(|| Back { what: What::Flaky, issue: issue.to_owned(), base: None, command }).into_iter().collect()
        }
        Case::Answered { .. } | Case::AfterLimit { .. } | Case::Stronger { .. } | Case::ByClock { .. } => vec![],
    }
}

/// Решение, как его показывают человеку и отдают программе.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Shown {
    pub at: Timestamp,
    pub issue: Option<String>,
    pub title: String,
    /// Имя случая: `repeated`, `after_limit`, `merged`, `landed`, `stronger`, `answered`, `accepted`, `risky`, `by_clock`.
    pub case: &'static str,
    pub what: String,
    pub why: String,
    pub back: Vec<Back>,
}

/// Решения за срок, от старых к новым. Читает только доску; вышел ли ещё откат, скажет `possible`.
pub fn list(board: &Board, since: Timestamp, until: Timestamp) -> Result<Vec<Shown>> {
    let mut all: Vec<Decided> = board.note(KEY)?.unwrap_or_default();
    all.retain(|one| since <= one.at && one.at <= until);
    let now = now(board, &all)?;
    let show = |one: &Decided| {
        let title = one.issue.as_deref().map(|id| digest::title(board, id)).transpose()?.unwrap_or_default();
        let (what, why) = words::decision(&one.case);
        let (what, why) = (digest::clean(&what), digest::clean(&why));
        Ok(Shown {
            at: one.at,
            issue: one.issue.clone(),
            title,
            case: name(&one.case),
            what,
            why,
            back: back(one, &now),
        })
    };
    all.iter().map(show).collect()
}

const fn name(case: &Case) -> &'static str {
    match case {
        Case::Repeated { .. } => "repeated",
        Case::AfterLimit { .. } => "after_limit",
        Case::Merged { .. } => "merged",
        Case::Landed { .. } => "landed",
        Case::Stronger { .. } => "stronger",
        Case::Answered { .. } => "answered",
        Case::Accepted { .. } => "accepted",
        Case::Risky { .. } => "risky",
        Case::ByClock { .. } => "by_clock",
    }
}

/// Собирает с доски то, от чего зависит возврат этих решений.
fn now(board: &Board, all: &[Decided]) -> Result<Now> {
    let mut now = Now { flaky: board.flaky()?, ..Now::default() };
    for key in now.flaky.iter().flat_map(|f| flaky::keys(&f.tail)) {
        if board.note::<String>(&flaky::note(&key))?.is_some() {
            now.filed.insert(key);
        }
    }
    let engine = board.queue()?.map(Engine::new);
    // Ответ, что очередь ещё не прочла, по самой очереди не виден: второй раз его не предлагают.
    let told: BTreeSet<String> = board
        .demands()?
        .into_iter()
        .filter_map(|(_, demand)| match demand {
            Demand::Answer { issue, .. } => Some(issue),
            _ => None,
        })
        .collect();
    for one in all {
        let tasks = match &one.case {
            Case::Landed { tasks, .. } | Case::Risky { tasks, .. } => tasks.as_slice(),
            _ => one.issue.as_slice(),
        };
        for id in tasks {
            if !now.spans.contains_key(id) {
                now.spans.insert(id.clone(), board.note(&revert::note(id))?.unwrap_or_default());
            }
            if !told.contains(id) && engine.as_ref().is_some_and(|e| e.takes_answer(id)) {
                now.answers.insert(id.clone());
            }
        }
        if let Case::Merged { into, .. } | Case::Accepted { into, .. } | Case::Risky { into, .. } = &one.case
            && let Some(at) = board.note(&landing(into))?
        {
            now.landed.insert(into.clone(), at);
        }
    }
    Ok(now)
}

/// Убирает откаты, в которых git откажет: ветки нет, работы в ней нет, или те же строки меняли позже. Ветки не
/// двигает, но зовёт git по разу на задачу: экрану хватит одного раза за открытие.
pub fn possible(board: &Board, work: &Work, all: &mut [Shown]) -> Result<()> {
    let mut known: BTreeMap<(String, String), bool> = BTreeMap::new();
    for back in all.iter().flat_map(|one| &one.back) {
        let Some(base) = &back.base else { continue };
        if let Entry::Vacant(new) = known.entry((back.issue.clone(), base.clone())) {
            let spans: Vec<Span> = board.note(&revert::note(&back.issue))?.unwrap_or_default();
            new.insert(revert::possible(work, base, &spans));
        }
    }
    for one in all {
        one.back.retain(|b| {
            b.base.as_ref().is_none_or(|base| known.get(&(b.issue.clone(), base.clone())).copied().unwrap_or(false))
        });
    }
    Ok(())
}
