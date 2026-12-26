//! Шкала времени: дорожки мест и человека, приближение к указателю и сдвиг.
use std::collections::HashMap;
use std::rc::Rc;

use bdvr::forecast::What;
use bdvr::view::{View, Who};
use gpui::{App, ContentMask, Hsla, Window};

use crate::draw::{line, plate, put, text, tip};
use crate::scheme::Point;
use crate::theme::Theme;
use crate::words;

const NAMES: f32 = 84.;
const ROW: f32 = 29.;
const TOP: f32 = 20.;
const EASE: f32 = 0.06;

pub struct Bar {
    kind: Option<Who>,
    pub task: Option<String>,
    name: String,
    from: f64,
    to: f64,
    ahead: bool,
}

#[derive(Clone, Default)]
pub struct Timeline {
    lanes: Rc<Vec<Vec<Bar>>>,
    whole: (f64, f64),
    /// Показанный отрезок и тот, к которому едем; `None` — всё время очереди.
    seen: Option<(f64, f64)>,
    goal: Option<(f64, f64)>,
    pub pointer: Option<Point>,
}

/// Что показать на шкале, кроме самих отрезков.
pub struct Shown<'a> {
    pub picked: Option<&'a str>,
    pub titles: &'a HashMap<String, Vec<String>>,
    pub now: f64,
}

impl Timeline {
    pub fn show(&mut self, view: &View, now: jiff::Timestamp) {
        let numbers: HashMap<&str, &str> = view.queue.iter().map(|r| (r.id.as_str(), r.number.as_str())).collect();
        let name = |id: &Option<String>| {
            id.as_deref().map(|id| numbers.get(id).copied().unwrap_or(id).to_owned()).unwrap_or_default()
        };
        let secs = |t: jiff::Timestamp| t.as_second() as f64;
        let of = |what: &What| match what {
            What::Task(id) => Some(id.clone()),
            What::Stage(_) => None,
        };
        let ahead = view.forecast.as_ref();
        let count = view.places.len().max(ahead.map_or(0, |f| f.places.len()));
        let mut lanes: Vec<Vec<Bar>> = (0..count)
            .map(|i| {
                let past = view.places.get(i).into_iter().flatten();
                let mut bars: Vec<Bar> = past
                    .map(|s| Bar {
                        kind: Some(s.kind),
                        task: s.task.clone(),
                        name: name(&s.task),
                        from: secs(s.from),
                        to: secs(s.to.unwrap_or(now)),
                        ahead: false,
                    })
                    .collect();
                bars.extend(ahead.and_then(|f| f.places.get(i)).into_iter().flatten().map(|a| {
                    let task = of(&a.what);
                    Bar {
                        kind: Some(a.kind),
                        name: name(&task),
                        task,
                        from: secs(a.from.on(now)),
                        to: secs(a.to.on(now)),
                        ahead: true,
                    }
                }));
                bars
            })
            .collect();
        let mut you: Vec<Bar> = view
            .asked
            .iter()
            .map(|a| Bar {
                kind: None,
                task: a.task.clone(),
                name: name(&a.task),
                from: secs(a.from),
                to: secs(a.to.unwrap_or(now)),
                ahead: false,
            })
            .collect();
        you.extend(ahead.into_iter().flat_map(|f| &f.person).map(|n| {
            let task = of(&n.what);
            Bar { kind: None, name: name(&task), task, from: secs(n.from.on(now)), to: secs(n.to.on(now)), ahead: true }
        }));
        lanes.push(you);
        let all = || lanes.iter().flatten();
        let start = all().map(|b| b.from).fold(secs(now) - 1800., f64::min);
        let end = all().map(|b| b.to).fold(secs(now) + 900., f64::max);
        self.whole = (start - (end - start) * 0.01, end + (end - start) * 0.03);
        self.lanes = Rc::new(lanes);
    }

    pub fn frame(&self) -> Self {
        self.clone()
    }

    pub fn height(&self) -> f32 {
        TOP + self.lanes.len().max(2) as f32 * ROW + 24.
    }

    fn span(&self) -> (f64, f64) {
        self.seen.unwrap_or(self.whole)
    }

    pub fn step(&mut self, seconds: f32, still: bool) -> bool {
        let goal = self.goal.unwrap_or(self.whole);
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
        let (from, to) = self.goal.unwrap_or(self.whole);
        let full = self.whole.1 - self.whole.0;
        let long = ((to - from) / f64::from(by)).clamp(600_f64.min(full), full);
        let share = f64::from(((x - NAMES) / (width - NAMES)).clamp(0., 1.));
        self.aim(from + (to - from) * share - long * share, long);
    }

    pub fn slide(&mut self, by: f32, width: f32) {
        let (from, to) = self.goal.unwrap_or(self.whole);
        self.aim(from - f64::from(by / (width - NAMES)) * (to - from), to - from);
    }

    fn aim(&mut self, from: f64, long: f64) {
        let from = from.clamp(self.whole.0, (self.whole.1 - long).max(self.whole.0));
        self.goal = if long >= (self.whole.1 - self.whole.0) * 0.999 { None } else { Some((from, from + long)) };
    }

    pub fn reset(&mut self) {
        self.goal = None;
    }

    fn x(&self, at: f64, width: f32) -> f32 {
        let (from, to) = self.span();
        NAMES + ((at - from) / (to - from)) as f32 * (width - NAMES)
    }

    pub fn find(&self, width: f32, p: Point) -> Option<&Bar> {
        let lane = ((p.1 - TOP) / ROW).floor();
        if lane < 0. || p.0 < NAMES {
            return None;
        }
        self.lanes
            .get(lane as usize)?
            .iter()
            .rev()
            .find(|b| p.0 >= self.x(b.from, width) && p.0 <= self.x(b.to, width).max(self.x(b.from, width) + 3.))
    }

    pub fn paint(
        &self,
        (origin, size): (Point, Point),
        c: &Theme,
        Shown { picked, titles, now }: Shown,
        window: &mut Window,
        cx: &mut App,
    ) {
        let width = size.0;
        let mask = gpui::Bounds {
            origin: crate::draw::at((origin.0 + NAMES, origin.1)),
            size: gpui::size(gpui::px(width - NAMES), gpui::px(size.1)),
        };
        for (i, lane) in self.lanes.iter().enumerate() {
            let y = origin.1 + TOP + i as f32 * ROW;
            let you = i + 1 == self.lanes.len();
            let name = if you { "Вы".to_owned() } else { format!("Место {}", i + 1) };
            let name = text(window, name, 12., you, if you { c.text } else { c.dim });
            put(&name, (origin.0 + 4., y + 5.), 16., window, cx);
            plate(window, (origin.0 + NAMES, y), (width - NAMES, ROW - 3.), 4., c.wash);
            window.with_content_mask(Some(ContentMask { bounds: mask }), |window| {
                for bar in lane {
                    let (l, r) = (self.x(bar.from, width), self.x(bar.to, width));
                    if r < NAMES || l > width {
                        continue;
                    }
                    let (back, ink) = colors(bar, c);
                    let w = (r - l - 1.).max(2.);
                    let chosen = picked.is_some() && bar.task.as_deref() == picked;
                    if chosen {
                        plate(window, (origin.0 + l - 2., y - 2.), (w + 4., ROW + 1.), 5., c.text.opacity(0.35));
                    }
                    plate(window, (origin.0 + l, y), (w, ROW - 3.), 3., back);
                    let word = text(window, bar.name.clone(), 11.5, true, ink);
                    if w > f32::from(word.width()) + 8. {
                        put(&word, (origin.0 + l.max(NAMES) + 5., y + 5.), 16., window, cx);
                    }
                }
            });
        }
        let low = origin.1 + TOP + self.lanes.len() as f32 * ROW;
        self.axis(origin, width, low, c, window, cx);
        let x = self.x(now, width);
        if (NAMES..width).contains(&x) {
            line(window, &[(origin.0 + x, origin.1 + 16.), (origin.0 + x, low + 4.)], 2., c.text, None);
            let word = text(window, "сейчас", 11.5, true, c.program_on);
            let w = f32::from(word.width()) + 12.;
            let left = (origin.0 + x - w / 2.).min(origin.0 + width - w);
            plate(window, (left, origin.1 - 2.), (w, 18.), 5., c.program);
            put(&word, (left + 6., origin.1 - 1.), 16., window, cx);
        }
        self.hover((origin, size), low, c, titles, window, cx);
    }

    fn axis(&self, origin: Point, width: f32, y: f32, c: &Theme, window: &mut Window, cx: &mut App) {
        let (from, to) = self.span();
        let room = f64::from(((width - NAMES) / 70.).max(1.));
        let every = [60., 120., 300., 600., 900., 1800., 3600., 7200., 14400., 43200., 86400.]
            .into_iter()
            .find(|s| (to - from) / s <= room)
            .unwrap_or(172_800.);
        let mut at = (from / every).ceil() * every;
        while at < to {
            let x = self.x(at, width);
            if x < width - 34. {
                line(window, &[(origin.0 + x, y + 2.), (origin.0 + x, y + 16.)], 1., c.line, None);
                let word = text(window, words::clock(at as i64), 11., false, c.dim);
                put(&word, (origin.0 + x + 4., y + 2.), 15., window, cx);
            }
            at += every;
        }
    }

    fn hover(
        &self,
        area: (Point, Point),
        low: f32,
        c: &Theme,
        titles: &HashMap<String, Vec<String>>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let ((ox, oy), (width, _)) = area;
        let Some(p) = self.pointer.filter(|p| p.0 > NAMES) else { return };
        line(window, &[(ox + p.0, oy + TOP - 2.), (ox + p.0, low)], 1., c.dim, Some([2., 3.]));
        let (from, to) = self.span();
        let at = from + f64::from((p.0 - NAMES) / (width - NAMES)) * (to - from);
        let Some(bar) = self.find(width, p) else {
            return tip(
                window,
                cx,
                ((ox, oy - 200.), area.1),
                (ox + p.0, oy + TOP),
                &[words::clock(at as i64)],
                c.program,
                c.program_on,
            );
        };
        let who = match bar.kind {
            Some(Who::Agent) => "Работает агент",
            Some(Who::Program) => "Работает программа",
            Some(Who::Limit) => "Ждали лимита",
            Some(Who::Sleep) => "Компьютер спал",
            None => "Нужны вы",
        };
        let title = bar
            .task
            .as_ref()
            .and_then(|id| titles.get(id))
            .and_then(|t| t.first())
            .cloned()
            .unwrap_or_else(|| who.to_owned());
        let sort = if bar.ahead { " · прогноз" } else { "" };
        let time = format!(
            "{}–{} · {}{sort}",
            words::clock(bar.from as i64),
            words::clock(bar.to as i64),
            words::lasted((bar.to - bar.from) as i64)
        );
        tip(
            window,
            cx,
            ((ox, oy - 200.), area.1),
            (ox + p.0, oy + TOP),
            &[title, who.to_owned(), time],
            c.program,
            c.program_on,
        );
    }
}

fn colors(bar: &Bar, c: &Theme) -> (Hsla, Hsla) {
    match (bar.kind, bar.ahead) {
        (Some(Who::Agent), false) => (c.agent, gpui::white()),
        (Some(Who::Agent), true) => (c.agent_soft, c.agent),
        (Some(Who::Program), false) => (c.program, c.program_on),
        (Some(Who::Program), true) => (c.program_soft, c.text),
        (Some(_), _) => (c.track, c.dim),
        (None, false) => (c.you, c.you_on),
        (None, true) => (c.you_soft, c.text),
    }
}
