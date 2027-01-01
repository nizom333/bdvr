//! «Если бы так было последние 7 ночей»: сколько раз очередь позвала бы человека при других правилах
//! «когда звать». Считается по доске и журналу, без модели; чего в них нет, не выдумывается.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::Result;
use jiff::civil::Date;
use jiff::{SignedDuration, Timestamp, ZonedDateTime};

use crate::board::{Board, Event};
use crate::kinds::{self, Before, Rules, Touched};
use crate::lesson::{self, Lesson};
use crate::model::Issue;
use crate::rate::{self, Level};
use crate::revert::{self, Span};
use crate::spans::{self, Mark, Phase};
use crate::{digest, words};

/// Сколько последних ночей смотрят.
pub const NIGHTS: usize = 7;

/// Отметка ожидания сразу за действием самого человека — не зов: очередь пишет их в одном обходе.
const OWN: SignedDuration = SignedDuration::from_mins(1);

/// Что известно о задаче из прошлого.
#[derive(Debug, Clone, Default)]
pub struct Past {
    pub id: String,
    /// `None` — задачи в трекере уже нет: что было бы с ней при других правилах, неизвестно.
    pub is: Option<Issue>,
    /// С какой сложностью запускали.
    pub begun: Option<Level>,
    /// Что изменила влитая.
    pub paths: Vec<String>,
    /// Первый запуск.
    pub started: Option<Timestamp>,
    pub marks: Vec<Mark>,
    /// Её потом откатили.
    pub reverted: bool,
    /// Её строки потом исправлял баг.
    pub blamed: bool,
}

#[derive(Debug, Clone, Default)]
pub struct History {
    /// От старых к новым.
    pub events: Vec<Event>,
    pub tasks: Vec<Past>,
}

/// Ночь — сутки от вечера до вечера, чтобы дневные зовы не пропали; названа днём, когда кончилась.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Night {
    pub day: Date,
    pub would: usize,
    pub actual: usize,
}

/// Что человек потом правил.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fix {
    /// Вернул план с замечанием.
    Plan,
    /// Сданную и остановленную перед этим шагом вернул с замечанием.
    Held(Before),
    Reverted,
    /// Внесённое ею чинил баг.
    Bug,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Missed {
    pub issue: String,
    pub title: String,
    pub fix: Fix,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WhatIf {
    /// Только ночи, о которых есть данные, от старой к новой.
    pub nights: Vec<Night>,
    /// Прошли бы без остановки, а человек их потом правил.
    pub missed: Vec<Missed>,
}

impl WhatIf {
    pub fn would(&self) -> usize {
        self.nights.iter().map(|n| n.would).sum()
    }

    pub fn actual(&self) -> usize {
        self.nights.iter().map(|n| n.actual).sum()
    }
}

/// Собирает прошлое с доски; `issues` — все задачи трекера, с закрытыми.
pub fn history(board: &Board, issues: &[Issue]) -> Result<History> {
    let events = board.events(None, u32::MAX)?;
    let runs = board.runs(Timestamp::UNIX_EPOCH)?;
    let ids: BTreeSet<&str> = runs
        .iter()
        .map(|r| r.issue.as_str())
        .chain(events.iter().filter_map(|e| e.issue.as_deref()))
        .filter(|id| !id.is_empty())
        .collect();
    let mut blamed = BTreeSet::new();
    for bug in issues.iter().filter(|is| is.issue_type == "bug") {
        let lesson: Option<Lesson> = board.note(&lesson::note(&bug.id))?;
        blamed.extend(lesson.into_iter().flat_map(|l| l.tasks));
    }
    let mut tasks = Vec::new();
    for id in ids {
        let mut is = issues.iter().find(|is| is.id == id).cloned();
        let begun = board.note::<Option<Level>>(&rate::level_note(id))?.flatten();
        // Как очередь перед слиянием: метку риска агент мог снять.
        if let Some(is) = &mut is
            && board.note::<String>(&rate::risk_note(id))?.is_some_and(|risk| risk != "low")
        {
            is.labels.push(rate::RISK.into());
        }
        let spans: Vec<Span> = board.note(&revert::note(id))?.unwrap_or_default();
        tasks.push(Past {
            id: id.to_owned(),
            is,
            begun,
            paths: board.touched(id),
            started: runs.iter().filter(|r| r.issue == id && !r.side()).map(|r| r.started).min(),
            marks: board.note(&spans::note(id))?.unwrap_or_default(),
            reverted: !spans.is_empty() && spans.iter().all(|s| s.undone.is_some()),
            blamed: blamed.contains(id),
        });
    }
    Ok(History { events, tasks })
}

/// Ночь, на которую приходится `at`.
fn night(at: Timestamp, now: &ZonedDateTime) -> Option<Date> {
    let local = at.to_zoned_datetime(now.time_zone().clone());
    if local.time() < digest::EVENING { Some(local.date()) } else { local.date().tomorrow().ok() }
}

/// Считает по правилам `rules` и «звать всегда» — `always`.
pub fn what_if(history: &History, rules: &Rules, always: bool, now: &ZonedDateTime) -> WhatIf {
    // Без отметок не видно, когда ждали человека: такую ночь не считают.
    let Some(first) = history.tasks.iter().filter_map(|t| t.marks.first()).map(|m| m.at).min() else {
        return WhatIf::default();
    };
    let (Some(today), Some(first)) = (night(now.timestamp(), now), night(first, now)) else {
        return WhatIf::default();
    };
    let mut nights: BTreeMap<Date, Night> = std::iter::successors(Some(today), |day| day.yesterday().ok())
        .take(NIGHTS)
        .take_while(|day| *day >= first)
        .map(|day| (day, Night { day, would: 0, actual: 0 }))
        .collect();
    let seen = |at: Timestamp, nights: &BTreeMap<Date, Night>| {
        night(at, now).filter(|day| at <= now.timestamp() && nights.contains_key(day))
    };

    let (mut removed, mut added) = (Vec::new(), Vec::new());
    let mut actual: Vec<Timestamp> =
        history.events.iter().filter(|e| words::queue_called(&e.text)).map(|e| e.at).collect();
    let mut missed = Vec::new();
    for task in &history.tasks {
        let own = || history.events.iter().filter(|e| e.issue.as_deref() == Some(task.id.as_str()));
        let acted: Vec<Timestamp> = own()
            .filter(|e| e.text == words::TAKEN)
            .chain(history.events.iter().filter(|e| words::agent_stopped(&e.text)))
            .map(|e| e.at)
            .collect();
        let after_own = |at: Timestamp| acted.iter().any(|own| *own <= at && at.duration_since(*own) < OWN);
        actual.extend(task.marks.iter().filter(|m| m.phase == Phase::Human && !after_own(m.at)).map(|m| m.at));

        let Some(is) = &task.is else { continue };
        let at = |wanted: fn(&str) -> bool| own().filter(|e| wanted(&e.text)).map(|e| e.at).collect::<Vec<_>>();
        let (plans, merged) = (at(words::plan_shown), at(|text| text.starts_with(words::DONE)));

        let mut rated = is.clone();
        if Level::of(is).is_none() {
            rated.labels.extend(task.begun.map(Level::label));
        }
        let plan = kinds::before_code(&rated, always, rules, false);
        let touched = Touched { paths: task.paths.clone(), checks: false };
        match (plan, plans.is_empty()) {
            (false, _) => removed.extend(&plans),
            (true, true) => added.extend(task.started),
            (true, false) => {}
        }
        let mut ran = plans.iter().chain(&merged).any(|at| seen(*at, &nights).is_some());
        let mut stops = plan;
        for step in Before::ALL {
            let held: Vec<Timestamp> =
                own().filter(|e| words::held_shown(&e.text) == Some(step)).map(|e| e.at).collect();
            ran |= held.iter().any(|at| seen(*at, &nights).is_some());
            let wanted = kinds::before(step, is, always, rules, task.begun, &touched);
            stops |= wanted;
            match (wanted, held.is_empty()) {
                (false, _) => removed.extend(held),
                (true, true) => added.extend(&merged),
                (true, false) => {}
            }
        }
        if !ran || stops {
            continue;
        }
        if let Some(fix) = fixed(task, own()) {
            missed.push(Missed { issue: task.id.clone(), title: words::line(&is.title), fix });
        }
    }

    for (all, count) in [(&actual, 0), (&removed, 1), (&added, 2)] {
        for day in all.iter().filter_map(|at| seen(*at, &nights)).collect::<Vec<_>>() {
            let Some(night) = nights.get_mut(&day) else { continue };
            match count {
                0 => (night.actual, night.would) = (night.actual + 1, night.would + 1),
                1 => night.would = night.would.saturating_sub(1),
                _ => night.would += 1,
            }
        }
    }
    WhatIf { nights: nights.into_values().collect(), missed }
}

/// Правил ли человек эту задачу; `events` — её записи.
pub(crate) fn fixed<'a>(task: &Past, events: impl Iterator<Item = &'a Event>) -> Option<Fix> {
    // Ответ правит остановленное, только пока после остановки не было ничего другого, о чём спрашивали.
    let (mut held, mut remarked) = (None, None);
    for e in events {
        if e.text == words::REPLAN {
            return Some(Fix::Plan);
        }
        if e.text == words::ANSWERED {
            remarked = remarked.or(held);
        }
        if let Some(step) = words::held_shown(&e.text) {
            held = Some(step);
        } else if words::asked(&e.text) || e.text.starts_with(words::DONE) {
            held = None;
        }
    }
    if let Some(step) = remarked {
        Some(Fix::Held(step))
    } else if task.reverted {
        Some(Fix::Reverted)
    } else {
        task.blamed.then_some(Fix::Bug)
    }
}
