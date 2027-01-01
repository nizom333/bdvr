//! Сводка по сложности: сколько обычно стоит влитая задача. Всё берётся с доски — журналы сессий
//! Claude Code удаляет, а сводка от этого меняться не должна.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::Result;
use jiff::{SignedDuration, Timestamp};
use serde::Serialize;

use crate::board::{Board, Event, Run};
use crate::engine::Queue;
use crate::flaky;
use crate::forecast::{Took, Usual};
use crate::journal::Spend;
use crate::rate::{self, Level};
use crate::spans;
use crate::study::{Cause, Purpose};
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Group {
    All,
    Simple,
    Medium,
    Hard,
    Unrated,
}

/// На что уходили токены влитых задач одной группы.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Shares {
    pub group: Group,
    /// Задачи, у которых разобраны все сессии.
    pub tasks: usize,
    /// Медиана доли назначения по задачам, в тысячных; без задач пусто.
    pub permille: BTreeMap<Purpose, u64>,
    /// Медиана доли запросов с одним вызовом по задачам, в тысячных; `None` — таких задач нет.
    pub alone: Option<u64>,
}

/// Почему очередь вернула работу; порядок — порядок строк сводки.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    Check,
    Accept,
    Conflict,
    Uncommitted,
    NoReady,
    Review,
    NewCode,
    Moved,
    Other,
    /// Упало то, что уже мигало на одном и том же коде.
    Flaky,
    /// Проверка не уложилась в срок или её убили.
    Busy,
}

impl Reason {
    /// Считается ли это против задачи и модели.
    pub fn fault(self) -> bool {
        !matches!(self, Self::Flaky | Self::Busy)
    }
}

/// Влитые задачи, возвращённые по одной причине.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Returned {
    pub reason: Reason,
    pub fault: bool,
    pub tasks: Vec<String>,
}

/// Влитые задачи одной модели; пустое имя — журнала не было.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ByModel {
    pub model: String,
    pub tasks: usize,
    pub first_try: usize,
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

/// Очередь, что никто не вёл, берут снова или забывают: простой с последнего раза в отметках задач —
/// не их время.
pub fn left(board: &Board, queue: &Queue) -> Result<()> {
    let Some(seen) = board.seen()? else { return Ok(()) };
    let jobs = queue.jobs.iter().map(|j| &j.issue);
    for issue in jobs.chain(queue.parked.iter().map(|p| &p.issue)) {
        let key = spans::note(issue);
        let mut marks: Vec<spans::Mark> = board.note(&key)?.unwrap_or_default();
        if spans::left(&mut marks, seen) {
            board.put(&key, &marks)?;
        }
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
    issue: String,
    /// Модель первой сессии: по ней судят, хватило ли её на задачу.
    model: String,
    level: Option<Level>,
    reasons: BTreeSet<Reason>,
    head: (u64, u64),
    time: u64,
    requests: u64,
    tokens: u64,
    /// Доли назначений в тысячных; `None` — не все сессии разобраны.
    purposes: Option<BTreeMap<Purpose, u64>>,
    /// Доля запросов с одним вызовом среди запросов с вызовами, в тысячных; `None` — не все сессии разобраны.
    alone: Option<u64>,
    /// Первый запуск задачи (без сессий-помощников).
    started: Timestamp,
    /// Последнее слияние.
    merged: Timestamp,
    /// Токены на возвраты и все токены разобранных сессий; `None` — не все сессии разобраны.
    back: Option<(u64, u64)>,
}

/// Влитые задачи, начатые до даты или с неё: `bdvr spend --since`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Period {
    pub tasks: usize,
    pub first_try: usize,
    /// Медиана токенов по задачам, у которых журнал есть.
    pub tokens: Option<u64>,
    /// Медиана секунд без ожидания человека.
    pub secs: Option<u64>,
    /// Токены на возвраты и все токены задач, у которых сессии разобраны: доля — их отношение.
    pub returned: u64,
    pub studied: u64,
}

impl Period {
    fn of(all: &[&Task]) -> Self {
        let tokens: Vec<u64> = all.iter().map(|t| t.tokens).filter(|n| *n > 0).collect();
        let (returned, studied) = all.iter().filter_map(|t| t.back).fold((0, 0), |(r, s), (b, a)| (r + b, s + a));
        Self {
            tasks: all.len(),
            first_try: all.iter().filter(|t| t.first_try()).count(),
            tokens: Spread::of(tokens).map(|s| s.median),
            secs: Spread::of(all.iter().map(|t| t.time).collect()).map(|s| s.median),
            returned,
            studied,
        }
    }
}

/// Влитые задачи до даты `from` и с неё (`from` включается во вторую).
pub fn around(board: &Board, from: Timestamp) -> Result<(Period, Period)> {
    let tasks = merged(board)?;
    let (before, after): (Vec<&Task>, Vec<&Task>) = tasks.iter().partition(|t| t.started < from);
    Ok((Period::of(&before), Period::of(&after)))
}

/// Все влитые задачи доски.
fn merged(board: &Board) -> Result<Vec<Task>> {
    let runs = board.runs(Timestamp::UNIX_EPOCH)?;
    let events = board.events(None, u32::MAX)?;
    let flaky: BTreeSet<String> = board.flaky()?.iter().flat_map(|f| flaky::named(&f.tail)).collect();
    let mut tasks = Vec::new();
    let mut issues: Vec<&str> = Vec::new();
    for r in &runs {
        if !r.issue.is_empty() && !issues.contains(&r.issue.as_str()) {
            issues.push(&r.issue);
            tasks.extend(task(board, &r.issue, &runs, &events, &flaky)?);
        }
    }
    Ok(tasks)
}

/// Сколько из этих задач влиты без единого возврата от очереди.
pub fn first_try(board: &Board, issues: &[String]) -> Result<usize> {
    Ok(tries(board, issues)?.0)
}

/// То же и рядом — о скольких из них это известно: без записей о сессиях судить не по чему.
pub fn tries(board: &Board, issues: &[String]) -> Result<(usize, usize)> {
    let all = merged(board)?;
    let known = || all.iter().filter(|t| issues.contains(&t.issue));
    Ok((known().filter(|t| t.first_try()).count(), known().count()))
}

/// Сколько обычно стоят задачи одной сложности: от четверти до трёх четвертей по времени и медиана токенов.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Typical {
    pub level: Level,
    pub secs: (u64, u64),
    /// `None` — ни у одной нет журнала.
    pub tokens: Option<u64>,
}

/// Меньше стольких влитых задач одной сложности — разброс ничего не говорит.
const ENOUGH: usize = 5;

/// Сколько обычно стоят задачи и на что уходило их время: для подсказки в карточке и для прогноза.
/// Вместе — потому что обход всей истории доски дорогой.
pub fn typical(board: &Board) -> Result<(Vec<Typical>, Usual)> {
    let tasks = merged(board)?;
    let typical = |level| {
        let own: Vec<&Task> = tasks.iter().filter(|t| t.level == Some(level) && t.time > 0).collect();
        if own.len() < ENOUGH {
            return None;
        }
        let mut times: Vec<u64> = own.iter().map(|t| t.time).collect();
        times.sort_unstable();
        // Между соседними значениями — по доле расстояния.
        let quarter = |n: usize| {
            let at = (times.len() - 1) * n;
            let (low, high) = (times[at / 4], times[at.div_ceil(4)]);
            low + (high - low) * (at % 4) as u64 / 4
        };
        let tokens = Spread::of(own.iter().map(|t| t.tokens).filter(|n| *n > 0).collect()).map(|s| s.median);
        Some(Typical { level, secs: (quarter(1), quarter(3)), tokens })
    };
    let like = [Level::Simple, Level::Medium, Level::Hard].into_iter().filter_map(typical).collect();
    Ok((like, usual(board, &tasks)?))
}

/// Медианы прошлого для прогноза. Хватает и одной задачи: свой срок ближе, чем срок по умолчанию.
fn usual(board: &Board, tasks: &[Task]) -> Result<Usual> {
    let median = |all: Vec<SignedDuration>| {
        let secs = all.iter().map(|d| d.as_secs()).filter(|s| *s > 0).map(|s| s as u64).collect();
        Spread::of(secs).map(|s| s.median as i64)
    };
    let sleeps: Vec<spans::Sleep> = board.note(spans::SLEEPS)?.unwrap_or_default();
    let mut times: BTreeMap<Option<Level>, (Vec<SignedDuration>, Vec<SignedDuration>)> = BTreeMap::new();
    for task in tasks {
        let marks: Vec<spans::Mark> = board.note(&spans::note(&task.issue))?.unwrap_or_default();
        let Some(first) = marks.first() else { continue };
        let split = spans::split(&marks, &sleeps, first.at, task.merged);
        let (code, program) = times.entry(task.level).or_default();
        code.push(split.works + split.silent);
        program.push(split.checks + split.merge);
    }
    let took = |(level, (code, program))| Some((level, Took { code: median(code)?, program: median(program)? }));
    let stages = board.stages()?;
    let stage = |stage| {
        let past = stages.iter().flat_map(|marks| marks.iter().zip(marks.iter().skip(1)));
        let past = past.filter(|(mark, _)| mark.1 == Some(stage));
        median(
            past.map(|(mark, next)| next.0.duration_since(mark.0) - spans::asleep(&sleeps, mark.0, next.0)).collect(),
        )
    };
    let tasks = times.into_iter().filter_map(took).collect();
    Ok(Usual { tasks, review: stage(spans::Stage::Review), run: stage(spans::Stage::Run) })
}

/// Задача вдвое дороже обычной своей сложности.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dear {
    pub issue: String,
    pub level: Level,
    pub merged: Timestamp,
    pub tokens: u64,
    /// Медиана токенов задач этой сложности.
    pub median: u64,
}

/// Влитые задачи дороже похожих. Сравнивать есть с чем, только когда задач одной сложности с журналом
/// не меньше `ENOUGH`.
pub fn dear(board: &Board) -> Result<Vec<Dear>> {
    let tasks = merged(board)?;
    let mut all = Vec::new();
    for level in [Level::Simple, Level::Medium, Level::Hard] {
        let own: Vec<&Task> = tasks.iter().filter(|t| t.level == Some(level) && t.tokens > 0).collect();
        let Some(median) = Spread::of(own.iter().map(|t| t.tokens).collect()).map(|s| s.median) else { continue };
        if own.len() < ENOUGH {
            continue;
        }
        all.extend(own.iter().filter(|t| t.tokens > 2 * median).map(|t| Dear {
            issue: t.issue.clone(),
            level,
            merged: t.merged,
            tokens: t.tokens,
            median,
        }));
    }
    Ok(all)
}

/// Строки сводки: простые, средние и сложные есть всегда, задачи без оценки — только если нашлись.
pub fn by_level(board: &Board) -> Result<Vec<Row>> {
    let tasks = merged(board)?;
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
            first_try: own.iter().filter(|t| t.first_try()).count(),
            head: (all > 0).then_some((part, all)),
            time: Spread::of(own.iter().map(|t| t.time).collect()),
            requests: known(|t| t.requests),
            tokens: known(|t| t.tokens),
        });
    }
    Ok(rows)
}

/// Доли назначений: по всем влитым задачам и по сложности.
pub fn by_purpose(board: &Board) -> Result<Vec<Shares>> {
    let tasks = merged(board)?;
    let groups = [
        (Group::All, None),
        (Group::Simple, Some(Some(Level::Simple))),
        (Group::Medium, Some(Some(Level::Medium))),
        (Group::Hard, Some(Some(Level::Hard))),
        (Group::Unrated, Some(None)),
    ];
    let mut all = Vec::new();
    for (group, level) in groups {
        let own: Vec<_> =
            tasks.iter().filter(|t| level.is_none_or(|l| t.level == l)).filter_map(|t| t.purposes.as_ref()).collect();
        if group == Group::Unrated && own.is_empty() {
            continue;
        }
        let mut permille = BTreeMap::new();
        for purpose in own.iter().flat_map(|t| t.keys()) {
            let of = own.iter().map(|t| t.get(purpose).copied().unwrap_or_default()).collect();
            permille.insert(*purpose, Spread::of(of).map_or(0, |s| s.median));
        }
        let alone: Vec<u64> = tasks
            .iter()
            .filter(|t| level.is_none_or(|l| t.level == l))
            .filter(|t| t.purposes.is_some())
            .filter_map(|t| t.alone)
            .collect();
        let alone = Spread::of(alone).map(|s| s.median);
        all.push(Shares { group, tasks: own.len(), permille, alone });
    }
    Ok(all)
}

/// Причины возвратов влитых задач, только встретившиеся.
pub fn returns(board: &Board) -> Result<Vec<Returned>> {
    let mut all: BTreeMap<Reason, Vec<String>> = BTreeMap::new();
    for t in merged(board)? {
        for reason in t.reasons {
            all.entry(reason).or_default().push(t.issue.clone());
        }
    }
    Ok(all
        .into_iter()
        .map(|(reason, mut tasks)| {
            tasks.sort();
            Returned { reason, fault: reason.fault(), tasks }
        })
        .collect())
}

/// Доля с первого раза по моделям; сначала та, у которой задач больше.
pub fn by_model(board: &Board) -> Result<Vec<ByModel>> {
    let mut all: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for t in merged(board)? {
        let (tasks, first) = all.entry(t.model.clone()).or_default();
        *tasks += 1;
        *first += usize::from(t.first_try());
    }
    let mut all: Vec<_> =
        all.into_iter().map(|(model, (tasks, first_try))| ByModel { model, tasks, first_try }).collect();
    all.sort_by_key(|m| std::cmp::Reverse(m.tasks));
    Ok(all)
}

impl Task {
    fn first_try(&self) -> bool {
        !self.reasons.iter().any(|r| r.fault())
    }
}

/// Причина из записи ленты; `None` — запись не о возврате.
fn reason(text: &str, flaky: &BTreeSet<String>) -> Option<Reason> {
    let reason = words::returned_for(text)?;
    if reason != Reason::Check {
        return Some(reason);
    }
    // Хоть одна незнакомая строка падения — уже вина задачи.
    let failed = flaky::named(text);
    let known = !failed.is_empty() && failed.iter().all(|line| flaky.contains(line));
    Some(if known { Reason::Flaky } else { reason })
}

/// Сколько секунд заняла задача от запуска до слияния, без ожидания человека и простоя без очереди.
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
    let marks: Vec<spans::Mark> = board.note(&spans::note(issue))?.unwrap_or_default();
    // Открытая заново задача влита не раз: дни между слиянием и новым запуском — не её время.
    let (mut time, mut merged) = (SignedDuration::ZERO, None);
    for done in own.filter(|e| e.text.starts_with(words::DONE)).map(|e| e.at) {
        let cycle = |r: &&Run| r.issue == issue && !r.side() && merged.is_none_or(|m| r.started > m);
        if let Some(from) = runs.iter().filter(cycle).map(|r| r.started).filter(|s| *s <= done).min() {
            // Ожидание и простой могут накрывать друг друга: вычитается их объединение.
            let waited = waits.iter().map(|(since, to)| (*since, to.unwrap_or(done)));
            let next = marks.iter().skip(1).map(|m| m.at).chain([done]);
            let idle = marks.iter().zip(next).filter(|(m, _)| m.phase == spans::Phase::Closed);
            let out: Vec<_> = waited.chain(idle.map(|(m, to)| (m.at, to))).collect();
            time += done.duration_since(from) - spans::asleep(&out, from, done);
        }
        merged = Some(done);
    }
    Ok(merged.map(|at| (time, at)))
}

/// `None` — задачу ещё не влили.
fn task(board: &Board, issue: &str, runs: &[Run], events: &[Event], flaky: &BTreeSet<String>) -> Result<Option<Task>> {
    let own = || events.iter().filter(|e| e.issue.as_deref() == Some(issue));
    let Some((time, merged)) = worked(board, issue, runs, events)? else { return Ok(None) };

    let spent: Vec<&Run> = runs.iter().filter(|r| r.issue == issue && r.started <= merged).collect();
    if spent.iter().all(|r| r.side()) {
        return Ok(None);
    }
    let (mut all, mut requests, mut head) = (Spend::default(), 0, (0, 0));
    let mut reasons: BTreeSet<Reason> = own().filter_map(|e| reason(&e.text, flaky)).collect();
    let mut purposes: BTreeMap<Purpose, u64> = BTreeMap::new();
    let mut studied = true;
    let (mut with_calls, mut alone) = (0u64, 0u64);
    for r in &spent {
        let study = &r.total.study;
        all += r.total.spend;
        requests += u64::from(study.all.requests + study.helpers.requests);
        if !r.side() && study.first > 0 && r.total.spend.tokens() > 0 {
            head.0 += study.first * u64::from(study.all.requests);
            head.1 += r.total.spend.tokens();
        }
        for (purpose, p) in &study.purposes {
            *purposes.entry(*purpose).or_default() += p.tokens;
        }
        studied &= r.side() || r.total.spend.tokens() == 0 || !study.purposes.is_empty();
        if !r.side() {
            (with_calls, alone) = (with_calls + u64::from(study.with_calls), alone + u64::from(study.alone));
        }
        // Напоминание про READY — тоже возврат, но лентой о нём не говорят.
        if study.turns.iter().any(|t| t.cause == Cause::NoReady) {
            reasons.insert(Reason::NoReady);
        }
    }
    let sum: u64 = purposes.values().sum();
    let back = (studied && sum > 0).then(|| (purposes.get(&Purpose::Returns).copied().unwrap_or_default(), sum));
    let purposes = (studied && sum > 0).then(|| {
        // Назначение, которого у задачи не было, — нуль, а не пропуск.
        Purpose::ALL
            .iter()
            .map(|p| (*p, (purposes.get(p).copied().unwrap_or_default() * 1000 + sum / 2) / sum))
            .collect()
    });
    let alone = (studied && with_calls > 0).then(|| (alone * 1000 + with_calls / 2) / with_calls);
    Ok(Some(Task {
        merged,
        purposes,
        alone,
        level: board.note::<Option<Level>>(&rate::level_note(issue))?.flatten(),
        issue: issue.to_owned(),
        model: spent
            .iter()
            .filter(|r| !r.side())
            .map(|r| &r.total.model)
            .find(|m| !m.is_empty())
            .cloned()
            .unwrap_or_default(),
        reasons,
        head,
        time: seconds(time),
        requests,
        tokens: all.tokens(),
        started: spent.iter().filter(|r| !r.side()).map(|r| r.started).min().unwrap_or(merged),
        back,
    }))
}
