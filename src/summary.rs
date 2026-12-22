//! Сводка по сложности: сколько обычно стоит влитая задача. Всё берётся с доски — журналы сессий
//! Claude Code удаляет, а сводка от этого меняться не должна.

use anyhow::Result;
use jiff::{SignedDuration, Timestamp};

use crate::board::{Board, Event, Run};
use crate::engine::Queue;
use crate::journal::Spend;
use crate::rate::{self, Level};
use crate::study::Cause;
use crate::words;

/// Когда задача ждала человека; без конца — ждёт до сих пор.
type Waits = Vec<(Timestamp, Option<Timestamp>)>;

/// Медиана и наибольшее. Дальние процентили на десятке задач ничего не значат.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spread {
    pub median: u64,
    pub max: u64,
}

impl Spread {
    fn of(mut all: Vec<u64>) -> Option<Self> {
        all.sort_unstable();
        let (low, high) = (*all.get(all.len().checked_sub(1)? / 2)?, all[all.len() / 2]);
        Some(Self { median: low + (high - low) / 2, max: *all.last()? })
    }
}

/// Влитые задачи одной сложности.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// `None` — сложность при запуске не записана.
    pub level: Option<Level>,
    pub tasks: usize,
    /// Влиты без единого возврата от очереди.
    pub first_try: usize,
    /// Токены начала контекста (первый запрос × число запросов) и все токены тех же сессий.
    pub head: Option<(u64, u64)>,
    /// Секунды от запуска до слияния без ожидания человека.
    pub time: Option<Spread>,
    pub requests: Option<Spread>,
    pub tokens: Option<Spread>,
}

/// Замечает по очереди, кто из задач начал и перестал ждать человека.
pub fn track(board: &Board, queue: &Queue, now: Timestamp) -> Result<()> {
    for p in &queue.parked {
        let mut waits = waits(board, &p.issue)?;
        // Влитую задачу очередь может ещё раз записать в ждущих: то же ожидание дважды не вычитаем.
        if waits.last().is_none_or(|(since, to)| to.is_some() && *since != p.since) {
            waits.push((p.since, None));
            board.put(&wait_note(&p.issue), &waits)?;
        }
    }
    for j in &queue.jobs {
        resumed(board, &j.issue, now)?;
    }
    Ok(())
}

/// Задача больше не ждёт человека: её продолжили или влили.
pub fn resumed(board: &Board, issue: &str, now: Timestamp) -> Result<()> {
    let mut waits = waits(board, issue)?;
    if let Some((_, to @ None)) = waits.last_mut() {
        *to = Some(now);
        board.put(&wait_note(issue), &waits)?;
    }
    Ok(())
}

fn wait_note(issue: &str) -> String {
    format!("wait {issue}")
}

fn waits(board: &Board, issue: &str) -> Result<Waits> {
    Ok(board.note(&wait_note(issue))?.unwrap_or_default())
}

/// Одна влитая задача.
struct Task {
    level: Option<Level>,
    first_try: bool,
    head: (u64, u64),
    time: u64,
    requests: u64,
    tokens: u64,
}

/// Строки сводки: простые, средние и сложные есть всегда, задачи без оценки — только если нашлись.
pub fn by_level(board: &Board) -> Result<Vec<Row>> {
    let runs = board.runs(Timestamp::UNIX_EPOCH)?;
    let events = board.events(None, u32::MAX)?;
    let mut tasks = Vec::new();
    let mut issues: Vec<&str> = Vec::new();
    for r in &runs {
        if !r.issue.is_empty() && !issues.contains(&r.issue.as_str()) {
            issues.push(&r.issue);
            tasks.extend(task(board, &r.issue, &runs, &events)?);
        }
    }
    let mut rows = Vec::new();
    for level in [Some(Level::Simple), Some(Level::Medium), Some(Level::Hard), None] {
        let own: Vec<&Task> = tasks.iter().filter(|t| t.level == level).collect();
        if level.is_none() && own.is_empty() {
            continue;
        }
        // Нуль — журнала не было: такая задача не тянет медиану вниз.
        let known = |of: fn(&Task) -> u64| Spread::of(own.iter().map(|t| of(t)).filter(|n| *n > 0).collect());
        let (part, all) = own.iter().fold((0, 0), |(p, a), t| (p + t.head.0, a + t.head.1));
        rows.push(Row {
            level,
            tasks: own.len(),
            first_try: own.iter().filter(|t| t.first_try).count(),
            head: (all > 0).then_some((part, all)),
            time: Spread::of(own.iter().map(|t| t.time).collect()),
            requests: known(|t| t.requests),
            tokens: known(|t| t.tokens),
        });
    }
    Ok(rows)
}

/// Сколько секунд заняла задача от запуска до слияния, без ожидания человека.
pub fn time(board: &Board, issue: &str, runs: &[Run], events: &[Event]) -> Result<u64> {
    Ok(worked(board, issue, runs, events)?.map_or(0, |(time, _)| seconds(time)))
}

fn seconds(time: SignedDuration) -> u64 {
    u64::try_from(time.as_secs()).unwrap_or_default()
}

/// Время работы и последнее слияние; `None` — задачу ещё не влили.
fn worked(board: &Board, issue: &str, runs: &[Run], events: &[Event]) -> Result<Option<(SignedDuration, Timestamp)>> {
    let own = events.iter().filter(|e| e.issue.as_deref() == Some(issue));
    let waits = waits(board, issue)?;
    // Открытая заново задача влита не раз: дни между слиянием и новым запуском — не её время.
    let (mut time, mut merged) = (SignedDuration::ZERO, None);
    for done in own.filter(|e| e.text.starts_with(words::DONE)).map(|e| e.at) {
        let cycle = |r: &&Run| r.issue == issue && !r.side() && merged.is_none_or(|m| r.started > m);
        if let Some(from) = runs.iter().filter(cycle).map(|r| r.started).filter(|s| *s <= done).min() {
            time += done.duration_since(from);
            for (since, to) in &waits {
                let waited = to.unwrap_or(done).min(done).duration_since((*since).max(from));
                time -= waited.max(SignedDuration::ZERO);
            }
        }
        merged = Some(done);
    }
    Ok(merged.map(|at| (time, at)))
}

/// `None` — задачу ещё не влили.
fn task(board: &Board, issue: &str, runs: &[Run], events: &[Event]) -> Result<Option<Task>> {
    let own = || events.iter().filter(|e| e.issue.as_deref() == Some(issue));
    let Some((time, merged)) = worked(board, issue, runs, events)? else { return Ok(None) };

    let spent: Vec<&Run> = runs.iter().filter(|r| r.issue == issue && r.started <= merged).collect();
    if spent.iter().all(|r| r.side()) {
        return Ok(None);
    }
    let (mut all, mut requests, mut head) = (Spend::default(), 0, (0, 0));
    let mut silent = false;
    for r in &spent {
        let study = &r.total.study;
        all += r.total.spend;
        requests += u64::from(study.all.requests + study.helpers.requests);
        if !r.side() && study.first > 0 && r.total.spend.tokens() > 0 {
            head.0 += study.first * u64::from(study.all.requests);
            head.1 += r.total.spend.tokens();
        }
        // Напоминание про READY — тоже возврат, но лентой о нём не говорят.
        silent |= study.turns.iter().any(|t| t.cause == Cause::NoReady);
    }
    Ok(Some(Task {
        level: board.note::<Option<Level>>(&rate::level_note(issue))?.flatten(),
        first_try: !silent && !own().any(|e| e.text.starts_with(words::RETURNED)),
        head,
        time: seconds(time),
        requests,
        tokens: all.tokens(),
    }))
}
