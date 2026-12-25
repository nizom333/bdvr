//! То, на чём стоит главный экран окна: шаги задач, прошлое мест очереди и что пойдёт после неё.
//! Всё — моменты и накопленные секунды: «сейчас» двигает страница, и снимок от одного времени не меняется.

use std::collections::HashMap;

use jiff::Timestamp;
use serde::Serialize;

use crate::engine::{Pause, Queue};
use crate::flow::Land;
use crate::forecast::{self, Forecast, Given, Spent};
use crate::forest::{Forest, Target};
use crate::how::How;
use crate::rules;
use crate::screen::{self, Shot};
use crate::spans::{self, Phase, Sleep, Stage};

/// Сколько прошло: `secs` секунд и, если время ещё идёт, всё после `since`. Сна в них нет.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Done,
    Now,
    /// Ждёт человека.
    You,
    Ahead,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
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
    let ends = match q.target {
        Target::Epic(_) => true,
        Target::Group(_) => how.land_groups,
        Target::Project => false,
    };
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
    if ends {
        if how.review.enabled && !how.no_review {
            out.push(step(StepName::Review, Stage::Review));
        }
        out.push(step(StepName::Run, Stage::Run));
        if how.base.is_some() {
            out.push(step(StepName::Base, Stage::Merge));
        }
    }
    if how.flow.release.is_some() {
        out.extend([StepName::Release, StepName::Live].map(|name| Step::new(name, State::Ahead)));
    }
    out
}

/// Ветки проекта на пути и где очередь ждёт человека.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Road {
    /// Очередь идёт по эпику, а не по группе или проекту.
    pub epic: bool,
    /// Куда вливается готовое.
    pub base: String,
    /// Ветка выпусков; без неё выпусков в пути нет.
    pub live: Option<String>,
    /// Перед какими шагами остановка.
    pub stops: Vec<StepName>,
    /// Общая ветка очереди; `None` — задачи вливаются прямо в основную.
    pub branch: Option<String>,
}

pub(super) fn road(how: &How, queue: Option<&Queue>) -> Road {
    let waits = !how.accepts();
    let asks = how.flow.land != Land::Auto;
    let mut stops = Vec::new();
    // Без общей ветки слияние задачи и есть слияние в основную.
    if waits || (how.base.is_none() && asks) {
        stops.push(StepName::Merge);
    }
    if how.base.is_some() && (waits || asks) {
        stops.push(StepName::Base);
    }
    // Выпуск начинает только человек.
    if how.flow.release.is_some() {
        stops.push(StepName::Live);
    }
    let base = how.base.clone().unwrap_or_else(|| how.flow.main().to_owned());
    let epic = queue.is_some_and(|q| matches!(q.target, Target::Epic(_)));
    let branch = queue.and_then(|q| rules::into_branch(how, &q.target)).map(|b| super::line(&b));
    Road { epic, branch, base, live: how.flow.release.clone(), stops }
}

/// Чем было занято место.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Who {
    Agent,
    Program,
    /// Ждали без человека: лимит подписки или сбой сервера.
    Limit,
    /// Компьютер спал.
    Sleep,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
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
    let (queue, forest) = (shot.queue.as_ref().filter(|_| shot.running)?, shot.forest.as_ref()?);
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Asked {
    /// ID задачи, а об эпике целиком — эпика или имя группы.
    pub task: String,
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
        out.extend(human.map(|(_, from, to)| Asked { task: id.clone(), from: from.max(q.started), to }));
    }
    if let (Some(Pause::Whole { .. }), Some(from)) = (&q.pause, shot.stood) {
        out.push(Asked { task: q.target.name().to_owned(), from, to: None });
    }
    out.sort_by(|a, b| (a.from, &a.task).cmp(&(b.from, &b.task)));
    out
}

/// Эпик или группа, которые идущая очередь не берёт.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Next {
    /// Иначе — группа.
    pub epic: bool,
    /// ID эпика или имя группы.
    pub id: String,
    pub title: String,
    /// Сколько в нём незакрытых задач.
    pub left: usize,
}

/// Эпики по приоритету, за ними группы по именам. Очередь по всему проекту берёт всё сама.
pub(super) fn next(shot: &Shot, forest: &Forest) -> Vec<Next> {
    let taken = shot.queue.as_ref().map(|q| &q.target);
    if taken == Some(&Target::Project) {
        return Vec::new();
    }
    let left = |target: &Target| forest.set(target).map_or(0, |set| set.0.iter().filter(|r| !r.closed).count());
    let mut epics: Vec<_> = forest
        .roots_and_epics()
        .into_iter()
        .filter_map(|id| forest.get(id))
        .filter(|is| is.issue_type == "epic" && !is.closed() && !forest.in_epic(&is.id))
        .collect();
    epics.sort_by_key(|is| (is.priority, is.id.as_str()));
    let epics = epics.into_iter().map(|is| (Target::Epic(is.id.clone()), is.title.as_str()));
    let groups = forest.groups();
    let groups = groups.iter().filter(|g| !g.0.is_empty()).map(|g| (Target::Group(g.0.to_owned()), g.0));
    epics
        .chain(groups)
        .filter(|(target, _)| Some(target) != taken)
        .filter_map(|(target, title)| {
            let left = left(&target);
            let epic = matches!(target, Target::Epic(_));
            (left > 0).then(|| Next { epic, id: target.name().to_owned(), title: title.to_owned(), left })
        })
        .collect()
}
