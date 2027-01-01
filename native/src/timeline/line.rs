//! Камера и геометрия шкалы: какой отрезок времени виден, что где стоит и что под указателем.
//! Точки — от левого верхнего угла дорожек.
use std::collections::HashMap;
use std::rc::Rc;

use bdvr::view::View;
use jiff::Timestamp;

use super::model::{Bar, Model};
use super::words;
use crate::scheme::Point;
use crate::words as say;

/// Ширина подписей дорожек.
pub const NAMES: f32 = 78.;
pub const ROW: f32 = 29.;
pub const BAR: f32 = 26.;
pub const AXIS: f32 = 24.;
/// Ближе этого черту «сейчас» считают вернувшейся на место.
pub const SNAP: f32 = 5.;
const CLOSEST: f64 = 600.;
const EASE: f32 = 0.06;

#[derive(Clone, Default)]
pub struct Line {
    pub model: Rc<Model>,
    /// Номера задач — ими подписаны отрезки.
    numbers: Rc<HashMap<String, String>>,
    titles: Rc<HashMap<String, String>>,
    /// Только дорожка человека: окно низкое.
    pub compact: bool,
    /// Показанный отрезок и тот, к которому едем; `None` — вид без приближения.
    seen: Option<(f64, f64)>,
    goal: Option<(f64, f64)>,
    pub pointer: Option<Point>,
}

impl Line {
    pub fn show(&mut self, view: &View, now: Timestamp) {
        self.model = Rc::new(Model::of(view, now));
        self.numbers = Rc::new(view.queue.iter().map(|r| (r.id.clone(), r.number.clone())).collect());
        self.titles = Rc::new(view.queue.iter().map(|r| (r.id.clone(), r.title.clone())).collect());
    }

    /// Левый край — ровно `from`, без получаса прошлого перед ним; правый — конец всего: ночь длиннее обычного окна.
    pub fn starting(&mut self, from: i64) {
        self.goal = Some((from as f64, self.model.whole.1 as f64));
        self.seen = self.goal;
    }

    pub fn number<'a>(&'a self, id: &'a str) -> &'a str {
        self.numbers.get(id).map_or(id, String::as_str)
    }

    /// Дорожки, что нарисованы: в низком окне — только человека.
    pub fn lanes(&self) -> &[Vec<Bar>] {
        let lanes = &self.model.lanes;
        if self.compact { &lanes[lanes.len().saturating_sub(1)..] } else { lanes }
    }

    pub fn is_you(&self, lane: usize) -> bool {
        lane + 1 == self.lanes().len()
    }

    /// Дела человека, что идут разом, встают друг под другом: под каким по счёту каждое.
    pub fn stacked(&self) -> (Vec<usize>, usize) {
        let mut ends: Vec<i64> = Vec::new();
        let rows = self
            .model
            .you()
            .iter()
            .map(|bar| {
                let row = ends.iter().position(|end| *end <= bar.from).unwrap_or(ends.len());
                if row == ends.len() {
                    ends.push(bar.to);
                } else {
                    ends[row] = bar.to;
                }
                row
            })
            .collect();
        (rows, ends.len().max(1))
    }

    /// Высота дорожки человека, одного дела в ней и шаг между ними.
    pub fn you_rows(&self) -> (f32, f32, f32) {
        let rows = self.stacked().1 as f32;
        if rows <= 1. {
            return (BAR, BAR, BAR);
        }
        if self.compact {
            let one = (BAR - 2. * (rows - 1.)) / rows;
            return (BAR, one, one + 2.);
        }
        let one = if rows <= 2. { 17. } else { 14. };
        (rows * (one + 2.) - 2., one, one + 2.)
    }

    /// Верх дорожки.
    pub fn top(lane: usize) -> f32 {
        lane as f32 * ROW
    }

    /// Низ последней дорожки с полем под ней.
    pub fn low(&self) -> f32 {
        Self::top(self.lanes().len().saturating_sub(1)) + self.you_rows().0 + 3.
    }

    pub fn span(&self) -> (f64, f64) {
        self.seen.unwrap_or_else(|| self.home())
    }

    fn home(&self) -> (f64, f64) {
        (self.model.home.0 as f64, self.model.home.1 as f64)
    }

    /// Куда едем или где стоим.
    pub fn goal(&self) -> (f64, f64) {
        self.goal.unwrap_or_else(|| self.home())
    }

    pub fn step(&mut self, seconds: f32, still: bool) -> bool {
        let goal = self.goal();
        let now = self.span();
        let t = if still { 1. } else { 1. - f64::from(-seconds / EASE).exp() };
        let near = (goal.1 - goal.0) / 5000.;
        if (goal.0 - now.0).abs() < near && (goal.1 - now.1).abs() < near {
            self.seen = self.goal;
            return false;
        }
        self.seen = Some((now.0 + (goal.0 - now.0) * t, now.1 + (goal.1 - now.1) * t));
        true
    }

    /// Приближает ко времени под указателем: от всей очереди до десяти минут на ширину.
    pub fn zoom(&mut self, by: f32, x: f32, width: f32) {
        let (from, to) = self.goal();
        let full = (self.model.whole.1 - self.model.whole.0) as f64;
        let long = ((to - from) / f64::from(by)).clamp(CLOSEST.min(full), full);
        let share = f64::from(((x - NAMES) / (width - NAMES)).clamp(0., 1.));
        self.aim(from + (to - from) * share - long * share, long);
    }

    pub fn slide(&mut self, by: f32, width: f32) {
        let (from, to) = self.goal();
        self.aim(from - f64::from(by / (width - NAMES)) * (to - from), to - from);
    }

    /// Дальше половины видимого от краёв очереди не уехать.
    fn aim(&mut self, from: f64, long: f64) {
        let (first, last) = (self.model.whole.0 as f64, self.model.whole.1 as f64);
        let from = from.clamp(first - long / 2., (last - long / 2.).max(first - long / 2.));
        let home = self.home();
        let there = (from - home.0).abs() < 1. && (from + long - home.1).abs() < 1.;
        self.goal = (!there).then_some((from, from + long));
    }

    /// Показывает задачу целиком, с полями по бокам.
    pub fn frame_task(&mut self, id: &str) {
        let bars = || self.model.lanes.iter().flatten().filter(|b| b.task.as_deref() == Some(id));
        let (Some(from), Some(to)) = (bars().map(|b| b.from).min(), bars().map(|b| b.to).max()) else { return };
        let long = ((to - from) as f64 * 1.2).max(CLOSEST);
        self.aim((from + to) as f64 / 2. - long / 2., long);
    }

    pub fn reset(&mut self) {
        self.goal = None;
    }

    pub fn x(&self, at: f64, width: f32) -> f32 {
        let (from, to) = self.span();
        NAMES + ((at - from) / (to - from)) as f32 * (width - NAMES)
    }

    pub fn time(&self, x: f32, width: f32) -> f64 {
        let (from, to) = self.span();
        from + f64::from((x - NAMES) / (width - NAMES)) * (to - from)
    }

    fn lane(&self, y: f32) -> Option<usize> {
        if y < 0. || y >= self.low() {
            return None;
        }
        Some(((y / ROW).floor() as usize).min(self.lanes().len().saturating_sub(1)))
    }

    /// Отрезок под точкой и его дорожка.
    pub fn find(&self, width: f32, p: Point) -> Option<(usize, &Bar)> {
        let lane = self.lane(p.1).filter(|_| p.0 >= NAMES)?;
        let (rows, _) = self.stacked();
        let (_, one, pitch) = self.you_rows();
        let here = |i: usize| {
            let top = || Self::top(lane) + rows[i] as f32 * pitch;
            !self.is_you(lane) || (p.1 >= top() && p.1 < top() + one)
        };
        self.lanes()[lane]
            .iter()
            .enumerate()
            .rev()
            .find(|(i, b)| {
                let left = self.x(b.from as f64, width);
                here(*i) && p.0 >= left && p.0 <= self.x(b.to as f64, width).max(left + 3.)
            })
            .map(|(_, b)| (lane, b))
    }

    /// Что сказать о месте под указателем: ключ и строки подсказки. `seen` — показанный момент.
    pub fn said(&self, width: f32, p: Point, seen: i64) -> Option<(String, Vec<String>)> {
        if p.0 <= NAMES || p.1 < 0. {
            return None;
        }
        let Some((lane, bar)) = self.find(width, p) else {
            return Some(("time".into(), vec![say::clock(self.time(p.0, width) as i64)]));
        };
        let step = match (bar.stop, bar.stage) {
            (Some(stop), _) => words::stop(stop),
            (None, Some(stage)) => words::stage(stage),
            _ => words::what(bar.kind),
        };
        let title = match &bar.task {
            Some(id) => Some(format!("{}  {}", self.number(id), self.titles.get(id).map_or("", String::as_str))),
            None => (bar.stage.is_some() || bar.kind.yours()).then(|| words::WHOLE.to_owned()),
        };
        let mut time = format!("{}–{} · {}", say::clock(bar.from), say::clock(bar.to), say::lasted(bar.to - bar.from));
        for (on, word) in [(bar.from >= seen, words::FORESEEN), (bar.rough, words::ROUGH)] {
            if on {
                time = format!("{time} · {word}");
            }
        }
        let lines = title.into_iter().chain([step.to_owned(), time]).collect();
        Some((format!("bar:{}:{lane}", bar.from), lines))
    }
}
