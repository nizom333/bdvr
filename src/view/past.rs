//! То, на чём стоит главный экран окна: шаги задач, прошлое мест очереди и что пойдёт после неё.
//! Всё — моменты и накопленные секунды: «сейчас» двигает страница, и снимок от одного времени не меняется.

use std::collections::HashMap;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use crate::engine::{Pause, Queue};
use crate::flow::Land;
use crate::forecast::{self, Forecast, Given, Moment, Spent, What};
use crate::forest::{Forest, Target};
use crate::how::How;
use crate::kinds::Before;
use crate::model::Issue;
use crate::rules;
use crate::screen::{self, Shot};
use crate::spans::{self, Phase, Sleep, Stage};

/// Сколько прошло: `secs` секунд и, если время ещё идёт, всё после `since`. Сна в них нет.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clock {
    pub secs: i64,
    pub since: Option<Timestamp>,
}

impl Clock {
    /// Добавляет отрезок; без `to` он ещё идёт.
    fn add(&mut self, sleeps: &[Sleep], from: Timestamp, to: Option<Timestamp>) {
        // Уже проспанное в идущем отрезке страница не вычтет: счёт ей — с последнего пробуждения.
        let woke = || sleeps.iter().map(|s| s.1).filter(|&end| end > from).max().unwrap_or(from);
        let until = to.unwrap_or_else(woke);
        let passed = until.duration_since(from) - spans::asleep(sleeps, from, until);
        self.secs += passed.as_secs().max(0);
        if to.is_none() {
            self.since = Some(until);
        }
    }

    /// От `from` до `to`, без сна.
    pub(super) fn of(sleeps: &[Sleep], from: Timestamp, to: Option<Timestamp>) -> Self {
        let mut clock = Self::default();
        clock.add(sleeps, from, to);
        clock
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepName {
    Code,
    Check,
    Accept,
    Merge,
    /// Дальше — о всём эпике или группе сразу.
    Review,
    Run,
    /// Слияние в основную ветку.
    Base,
    Release,
    /// Ветка выпусков: то, что видят пользователи.
    Live,
}

impl From<Before> for StepName {
    fn from(step: Before) -> Self {
        match step {
            Before::Check => Self::Check,
            Before::Accept => Self::Accept,
            Before::Merge => Self::Merge,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Done,
    Now,
    /// Ждёт человека.
    You,
    Ahead,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    pub name: StepName,
    pub state: State,
    /// Когда начат впервые.
    pub from: Option<Timestamp>,
    /// Когда оставлен в последний раз; `None` — не начат или ещё идёт.
    pub to: Option<Timestamp>,
    pub time: Clock,
}

impl Step {
    fn new(name: StepName, state: State) -> Self {
        Self { name, state, from: None, to: None, time: Clock::default() }
    }

    /// Собирает время шага из отрезков `(начало, конец)`.
    fn timed(mut self, sleeps: &[Sleep], spans: impl Iterator<Item = (Timestamp, Option<Timestamp>)>) -> Self {
        for (from, to) in spans {
            self.from.get_or_insert(from);
            self.to = to;
            self.time.add(sleeps, from, to);
        }
        self
    }
}

/// Отрезки между отметками: каждая длится до следующей.
fn between<T: Copy>(marks: &[(Timestamp, T)]) -> impl Iterator<Item = (T, Timestamp, Option<Timestamp>)> {
    marks.iter().enumerate().map(|(i, &(at, what))| (what, at, marks.get(i + 1).map(|next| next.0)))
}

/// Четыре шага самой задачи. `current` — как [`super::Row::step`], `yours` — она ждёт человека.
pub(super) fn own(shot: &Shot, id: &str, current: Option<u8>, yours: bool) -> Vec<Step> {
    let marks: Vec<_> = shot.marks(id).iter().map(|m| (m.at, m.phase)).collect();
    // Ожидание — часть шага, на котором оно случилось.
    let mut at = 0;
    let steps: Vec<_> = between(&marks)
        .filter_map(|(phase, from, to)| {
            at = match phase {
                Phase::Works => 0,
                Phase::Checks => 1,
                Phase::Accept => 2,
                Phase::Merge => 3,
                Phase::Limit | Phase::Human | Phase::Silent => at,
                Phase::Closed => return None,
            };
            Some((at, from, to))
        })
        .collect();
    let names = [StepName::Code, StepName::Check, StepName::Accept, StepName::Merge];
    let step = |(i, name): (u8, StepName)| {
        let state = match current {
            Some(now) if i < now => State::Done,
            Some(now) if i == now && yours => State::You,
            Some(now) if i == now => State::Now,
            _ => State::Ahead,
        };
        let mine = steps.iter().filter(|s| s.0 == i).map(|s| (s.1, s.2));
        Step::new(name, state).timed(&shot.sleeps, mine)
    };
    (0..).zip(names).map(step).collect()
}

/// Шаги после слияния задачи — одни на всю очередь: чего нет в настройках, того нет и в пути.
pub(super) fn whole(shot: &Shot, q: &Queue) -> Vec<Step> {
    let how = shot.how.as_ref().unwrap_or(&shot.settled);
    let mut marks: Vec<_> = shot.stages.iter().filter(|s| s.0 >= q.started).copied().collect();
    // Очередь, что никто не ведёт, ничего не смотрит и не гоняет.
    if let Some(seen) = shot.seen.filter(|_| !shot.running && marks.last().is_some_and(|m| m.1.is_some())) {
        marks.push((seen, None));
    }
    let open = marks.last().and_then(|m| m.1);
    let last = marks.iter().rev().find_map(|m| m.1);
    let stuck = matches!(q.pause, Some(Pause::Whole { .. }));
    let step = |name, stage: Stage| {
        let state = if open == Some(stage) {
            State::Now
        } else if stuck && last.unwrap_or(Stage::Review) == stage {
            State::You
        } else if last.is_some_and(|last| stage < last) {
            State::Done
        } else {
            State::Ahead
        };
        let mine = between(&marks).filter(|s| s.0 == Some(stage)).map(|s| (s.1, s.2));
        Step::new(name, state).timed(&shot.sleeps, mine)
    };
    let mut out = Vec::new();
    if rules::whole(how, &q.target) {
        if how.review.enabled && !how.no_review {
            out.push(step(StepName::Review, Stage::Review));
        }
        out.push(step(StepName::Run, Stage::Run));
        if lands(shot, how).is_some() {
            out.push(step(StepName::Base, Stage::Merge));
        }
    }
    if how.flow.release.is_some() {
        out.extend([StepName::Release, StepName::Live].map(|name| Step::new(name, State::Ahead)));
    }
    out
}

/// Ветки проекта на пути и где очередь ждёт человека.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Road {
    /// Очередь идёт по эпику, а не по группе или проекту.
    pub epic: bool,
    /// Куда в конце приходит готовое: основная ветка, а когда её нет — общая.
    pub base: String,
    /// Ветка выпусков; без неё выпусков в пути нет.
    pub live: Option<String>,
    /// Перед какими шагами остановка.
    pub stops: Vec<StepName>,
    /// Общая ветка очереди; `None` — задачи вливаются прямо в основную.
    pub branch: Option<String>,
}

/// Основная ветка, в которую вольётся очередь: как решила она сама, а пока не записала — по настройкам.
fn lands(shot: &Shot, how: &How) -> Option<String> {
    let queue = shot.queue.as_ref()?;
    shot.base.clone().unwrap_or_else(|| rules::base_branch(how, &queue.target))
}

pub(super) fn road(shot: &Shot, how: &How) -> Road {
    let queue = shot.queue.as_ref();
    let lands = lands(shot, how);
    let mut stops = Vec::new();
    // Остановка перед слиянием одной задачи — в её строке. Рискованное читают один раз, в конце: так же
    // решает `Ending::unread`.
    if lands.is_some() && (how.flow.land != Land::Auto || !how.passes_risky()) {
        stops.push(StepName::Base);
    }
    // Выпуск начинает только человек.
    if how.flow.release.is_some() {
        stops.push(StepName::Live);
    }
    let epic = queue.is_some_and(|q| matches!(q.target, Target::Epic(_)));
    let branch = queue.and_then(|q| rules::into_branch(how, &q.target)).map(|b| super::line(&b));
    let main = || how.base.clone().unwrap_or_else(|| how.flow.main().to_owned());
    let base = lands.or_else(|| branch.clone()).unwrap_or_else(main);
    Road { epic, branch, base, live: how.flow.release.clone(), stops }
}

/// Чем было занято место.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Who {
    Agent,
    Program,
    /// Ждали без человека: лимит подписки или сбой сервера.
    Limit,
    /// Компьютер спал.
    Sleep,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Segment {
    pub kind: Who,
    /// У лимита и сна задачи нет.
    pub task: Option<String>,
    pub from: Timestamp,
    /// `None` — идёт.
    pub to: Option<Timestamp>,
}

/// Пересекающиеся и смежные отрезки — одним.
fn joined(mut spans: Vec<Sleep>) -> Vec<Sleep> {
    spans.sort();
    let mut out: Vec<Sleep> = Vec::new();
    for (from, to) in spans {
        match out.last_mut() {
            Some(last) if from <= last.1 => last.1 = last.1.max(to),
            _ if from < to => out.push((from, to)),
            _ => {}
        }
    }
    out
}

/// Что от `spans` остаётся вне `busy`; оба списка по порядку и без пересечений.
fn outside(spans: &[Sleep], busy: &[Sleep]) -> Vec<Sleep> {
    let mut out = Vec::new();
    for &(mut from, to) in spans {
        let spans_from = from;
        for &(start, end) in busy.iter().filter(|b| b.1 > spans_from && b.0 < to) {
            if start > from {
                out.push((from, start));
            }
            from = from.max(end);
        }
        if from < to {
            out.push((from, to));
        }
    }
    out
}

/// Прошлое каждого места очереди; отрезки внутри места не пересекаются.
pub(super) fn places(shot: &Shot) -> Vec<Vec<Segment>> {
    let Some(q) = &shot.queue else { return Vec::new() };
    // Конца у идущего нет: вместо него время, которого не бывает.
    let open = Timestamp::MAX;
    let lanes = screen::lanes(shot, q, open);
    let slept = joined(shot.sleeps.iter().map(|&(from, to)| (from.max(q.started), to)).collect());
    let limits = outside(&joined(lanes.limits), &slept);
    let mut places = vec![Vec::new(); lanes.places];
    for stint in lanes.stints {
        places[stint.place].extend(stint.parts.iter().map(|part| Segment {
            kind: if part.kind == screen::Kind::Code { Who::Agent } else { Who::Program },
            task: Some(stint.id.clone()),
            from: part.from,
            to: Some(part.to).filter(|&to| to != open),
        }));
    }
    for place in &mut places {
        let busy: Vec<_> = place.iter().map(|s| (s.from, s.to.unwrap_or(open))).collect();
        let gap = |kind, (from, to): Sleep| Segment { kind, task: None, from, to: Some(to).filter(|&to| to != open) };
        let waited: Vec<_> = outside(&limits, &joined(busy)).into_iter().map(|s| gap(Who::Limit, s)).collect();
        place.extend(waited);
        place.extend(slept.iter().map(|&s| gap(Who::Sleep, s)));
        place.sort_by_key(|s| s.from);
    }
    places
}

/// Прогноз идущей очереди по её прошлому на доске.
pub(super) fn forecast(shot: &Shot, places: &[Vec<Segment>], now: Timestamp) -> Option<Forecast> {
    of(shot, shot.forest.as_ref()?, places, now)
}

/// Когда идущая очередь начнёт и кончит задачу, которой ещё нет: прогноз по тем же задачам вместе с
/// ней. `None` — прогноза нет или очередь такую не берёт.
pub fn soon(shot: &Shot, issue: Issue, now: Timestamp) -> Option<(Moment, Moment)> {
    let id = issue.id.clone();
    let all = shot.forest.as_ref()?.issues().cloned().chain([issue]).collect();
    let forecast = of(shot, &Forest::new(all), &places(shot), now)?;
    let task = What::Task(id);
    let own = forecast.places.iter().flatten().filter(|a| a.what == task);
    let from = own.clone().map(|a| a.from).min_by_key(|m| m.on(now))?;
    let to = own.map(|a| a.to).max_by_key(|m| m.on(now))?;
    Some((from, to))
}

fn of(shot: &Shot, forest: &Forest, places: &[Vec<Segment>], now: Timestamp) -> Option<Forecast> {
    let queue = shot.queue.as_ref().filter(|_| shot.running)?;
    let mut spent: HashMap<String, Spent> =
        queue.parked.iter().map(|p| (p.issue.clone(), begun(shot, &p.issue))).collect();
    for job in &queue.jobs {
        let mut own = begun(shot, &job.issue);
        own.place = places
            .iter()
            .position(|place| place.iter().any(|s| s.to.is_none() && s.task.as_deref() == Some(job.issue.as_str())));
        let marks = shot.marks(&job.issue);
        own.asks = marks.last().filter(|m| m.phase == Phase::Human).map(|m| m.at);
        if marks.is_empty() {
            own.code = Clock::of(&shot.sleeps, job.since, None);
        }
        spent.insert(job.issue.clone(), own);
    }
    let until = shot.delays.iter().filter_map(|d| Some((d.why.until()?, &d.tasks)));
    let until = until.flat_map(|(until, tasks)| tasks.iter().map(move |id| (id.clone(), until))).collect();
    forecast::of(&Given {
        queue,
        forest,
        how: shot.how.as_ref().unwrap_or(&shot.settled),
        usual: &shot.usual,
        spent,
        until,
        ending: whole(shot, queue),
        places: places.len(),
        stood: shot.stood,
        now,
        zone: TimeZone::system(),
    })
}

/// Сколько задача уже заняла агента и программу и сдан ли её код.
fn begun(shot: &Shot, id: &str) -> Spent {
    let marks: Vec<_> = shot.marks(id).iter().map(|m| (m.at, m.phase)).collect();
    let mut out = Spent::default();
    for (phase, from, to) in between(&marks) {
        match phase {
            Phase::Works | Phase::Silent => out.code.add(&shot.sleeps, from, to),
            Phase::Checks | Phase::Accept | Phase::Merge => out.program.add(&shot.sleeps, from, to),
            Phase::Limit | Phase::Human | Phase::Closed => continue,
        }
        // Молчит агент и до сдачи, и после возврата с проверки.
        out.handed = !matches!(phase, Phase::Works | Phase::Silent);
    }
    out
}

/// Когда был нужен человек.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asked {
    /// `None` — человека ждёт вся работа, а не одна задача: так же её называет прогноз.
    pub task: Option<String>,
    pub from: Timestamp,
    /// `None` — ждём до сих пор.
    pub to: Option<Timestamp>,
}

pub(super) fn asked(shot: &Shot) -> Vec<Asked> {
    let Some(q) = &shot.queue else { return Vec::new() };
    let ids = q.jobs.iter().map(|j| &j.issue).chain(q.parked.iter().map(|p| &p.issue)).chain(&q.done);
    let mut out = Vec::new();
    for id in ids {
        let marks: Vec<_> = shot.marks(id).iter().map(|m| (m.at, m.phase)).collect();
        let human = between(&marks).filter(|s| s.0 == Phase::Human && s.2.is_none_or(|to| to > q.started));
        out.extend(human.map(|(_, from, to)| Asked { task: Some(id.clone()), from: from.max(q.started), to }));
    }
    if let (Some(Pause::Whole { .. }), Some(from)) = (&q.pause, shot.stood) {
        out.push(Asked { task: None, from, to: None });
    }
    out.sort_by(|a, b| (a.from, &a.task).cmp(&(b.from, &b.task)));
    out
}

/// Эпик или группа, которые идущая очередь не берёт.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Next {
    /// Иначе — группа.
    pub epic: bool,
    /// ID эпика или имя группы.
    pub id: String,
    pub title: String,
    /// Сколько в нём задач, что ещё взять.
    pub left: usize,
    /// Когда до него дойдёт очередь, если брать их подряд; `None` — срока не назвать.
    pub start: Option<Moment>,
}

pub(super) fn next(shot: &Shot, forest: &Forest, ahead: Option<&Forecast>) -> Vec<Next> {
    let queue = shot.queue.as_ref();
    let how = shot.how.as_ref().unwrap_or(&shot.settled);
    let mut start = ahead.and_then(|f| f.end);
    forest
        .upcoming(queue.map(|q| &q.target), &shot.dropped)
        .into_iter()
        .map(|(target, title, left)| {
            let epic = matches!(target, Target::Epic(_));
            let at = start;
            start = start.map(|at| at.plus(forecast::lasts(&shot.usual, forest, &target, how, &shot.dropped)));
            Next { epic, id: target.name().to_owned(), title: title.to_owned(), left, start: at }
        })
        .collect()
}
