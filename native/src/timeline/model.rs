//! Отрезки шкалы из снимка: прошлое мест и человека, сшитое с прогнозом, края и заголовок.
//! Расчёт повторяет `window/ui/timeline.ts`, уже сверенный с макетом.
use std::collections::HashMap;

use bdvr::forecast::{Stop, What};
use bdvr::spans::Stage;
use bdvr::view::{View, Who};
use jiff::Timestamp;
use jiff::tz::TimeZone;

/// Как в макете: не уже трёх с половиной часов и не шире семи.
const LEAST: i64 = 210 * 60;
const MOST: i64 = 420 * 60;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Agent,
    Program,
    /// Ждали лимита.
    Limit,
    Sleep,
    /// Нужен человек.
    You,
    /// Задачу делает он сам.
    Mine,
}

impl Kind {
    pub fn yours(self) -> bool {
        matches!(self, Self::You | Self::Mine)
    }
}

impl From<Who> for Kind {
    fn from(who: Who) -> Self {
        match who {
            Who::Agent => Self::Agent,
            Who::Program => Self::Program,
            Who::Limit => Self::Limit,
            Who::Sleep => Self::Sleep,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Bar {
    pub kind: Kind,
    /// `None` — ждали без задачи или это этап эпика целиком.
    pub task: Option<String>,
    pub stage: Option<Stage>,
    /// Зачем человек: у прошлого не сказано.
    pub stop: Option<Stop>,
    pub from: i64,
    pub to: i64,
    pub rough: bool,
}

#[derive(Default)]
pub struct Model {
    /// Места по порядку, последняя дорожка — человека.
    pub lanes: Vec<Vec<Bar>>,
    /// Что видно без приближения.
    pub home: (i64, i64),
    /// Вся очередь: шире не отдалить.
    pub whole: (i64, i64),
}

fn whose(what: &What) -> (Option<String>, Option<Stage>) {
    match what {
        What::Task(id) => (Some(id.clone()), None),
        What::Stage(stage) => (None, Some(*stage)),
    }
}

fn past(kind: Kind, task: Option<String>, from: i64, to: i64) -> Bar {
    Bar { kind, task, stage: None, stop: None, from, to, rough: false }
}

fn place(view: &View, i: usize, paused: &HashMap<&str, i64>, now: Timestamp) -> Vec<Bar> {
    let at = now.as_second();
    let was = view.places.get(i).map(Vec::as_slice).unwrap_or_default();
    let mut bars: Vec<Bar> = was
        .iter()
        .map(|s| past(s.kind.into(), s.task.clone(), s.from.as_second(), s.to.map_or(at, |t| t.as_second())))
        .collect();
    let open: Vec<usize> = was.iter().enumerate().filter(|(_, s)| s.to.is_none()).map(|(i, _)| i).collect();
    let next: Vec<Bar> = view
        .forecast
        .as_ref()
        .and_then(|f| f.places.get(i))
        .into_iter()
        .flatten()
        .map(|a| {
            let (task, stage) = whose(&a.what);
            let (from, to) = (a.from.on(now).as_second(), a.to.on(now).as_second());
            Bar { kind: a.kind.into(), task, stage, stop: None, from, to, rough: a.rough }
        })
        .collect();
    // Ждущая лимита — та, что последней стояла на этом месте: штрих тянется до конца её паузы.
    let last = bars.iter().rev().find_map(|b| b.task.clone());
    let until = last.as_deref().and_then(|id| paused.get(id)).copied();
    if let (Some(&limit), Some(until)) = (open.iter().find(|&&i| bars[i].kind == Kind::Limit), until) {
        let free = next.iter().map(|b| b.from).fold(until, i64::min);
        (bars[limit].task, bars[limit].to) = (last, free.max(at));
    }
    for bar in next {
        // Идущее сейчас и его прогноз — одна полоса.
        let same = open.iter().find(|&&i| bars[i].kind == bar.kind && bars[i].task == bar.task && bar.from <= at + 1);
        match same {
            Some(&i) => (bars[i].to, bars[i].rough) = (bar.to, bar.rough),
            None => bars.push(bar),
        }
    }
    bars.retain(|b| b.to > b.from);
    bars
}

fn person(view: &View, now: Timestamp) -> Vec<Bar> {
    let at = now.as_second();
    let mut bars: Vec<Bar> = view
        .asked
        .iter()
        .map(|a| past(Kind::You, a.task.clone(), a.from.as_second(), a.to.map_or(at, |t| t.as_second())))
        .collect();
    let open: Vec<usize> = view.asked.iter().enumerate().filter(|(_, a)| a.to.is_none()).map(|(i, _)| i).collect();
    for need in view.forecast.iter().flat_map(|f| &f.person) {
        let (task, stage) = whose(&need.what);
        let kind = if need.stop == Stop::Own { Kind::Mine } else { Kind::You };
        let (from, to) = (need.from.on(now).as_second(), need.to.on(now).as_second());
        match open.iter().find(|&&i| bars[i].task == task && from <= at) {
            Some(&i) => {
                let bar = &mut bars[i];
                (bar.to, bar.stop, bar.stage) = (to.max(at), Some(need.stop), stage);
            }
            None => bars.push(Bar { kind, task, stage, stop: Some(need.stop), from, to, rough: false }),
        }
    }
    bars.sort_by_key(|b| b.from);
    bars
}

/// Начало получаса по местным часам.
fn half_hour(at: i64) -> i64 {
    let offset = Timestamp::from_second(at).map_or(0, |t| i64::from(TimeZone::system().to_offset(t).seconds()));
    at - (at + offset).rem_euclid(1800)
}

impl Model {
    pub fn of(view: &View, now: Timestamp) -> Self {
        let at = now.as_second();
        let paused: HashMap<&str, i64> = view
            .queue
            .iter()
            .filter_map(|r| r.paused.filter(|p| *p > now).map(|p| (r.id.as_str(), p.as_second())))
            .collect();
        let count = view.places.len().max(view.forecast.as_ref().map_or(0, |f| f.places.len()));
        let mut lanes: Vec<Vec<Bar>> = (0..count).map(|i| place(view, i, &paused, now)).collect();
        lanes.push(person(view, now));
        let end = view.forecast.as_ref().and_then(|f| f.end).map(|e| e.on(now).as_second());
        let all = || lanes.iter().flatten();
        let first = all().map(|b| b.from).fold(at, i64::min);
        let far = all().map(|b| b.to).fold(end.unwrap_or(at), i64::max);
        let mut start = half_hour(first);
        let mut finish = half_hour((far + 720).max(start + LEAST).max(at + 360) + 1799);
        let whole = (start, finish);
        if finish - start > MOST {
            start = start.max(half_hour(at - 90 * 60));
            finish = finish.min(start + MOST);
        }
        Self { lanes, home: (start, finish), whole }
    }

    /// Дорожка человека.
    pub fn you(&self) -> &[Bar] {
        self.lanes.last().map(Vec::as_slice).unwrap_or_default()
    }

    /// Нужен ли человек в `at` и когда он понадобится потом; своё дело не в счёт.
    pub fn calls(&self, at: i64) -> (bool, Vec<i64>) {
        let calls = || self.you().iter().filter(|b| b.kind == Kind::You);
        (calls().any(|b| b.from <= at && b.to >= at), calls().map(|b| b.from).filter(|from| *from > at).collect())
    }

    /// Где кончается всё нарисованное.
    pub fn far(&self) -> Option<i64> {
        self.lanes.iter().flatten().map(|b| b.to).max()
    }

    /// Где начинается.
    pub fn first(&self) -> Option<i64> {
        self.lanes.iter().flatten().map(|b| b.from).min()
    }
}
