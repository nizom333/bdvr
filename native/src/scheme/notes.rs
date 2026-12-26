//! Слова «Схемы», посчитанные из снимка: названия этажей и что сказать о месте под указателем.
use std::collections::{HashMap, HashSet};

use bdvr::forecast::What;
use bdvr::view::{Row, View, Who};
use jiff::Timestamp;

use super::place::{Key, Point, Scene};
use super::stage::Stage;
use super::words;
use crate::parts::Icon;
use crate::words as say;

pub struct FloorWords {
    pub key: Key,
    pub title: String,
    pub note: String,
    /// Имя ветки git, а не название словами.
    pub code: bool,
    pub icon: Icon,
}

#[derive(Default)]
pub struct Notes {
    pub floors: Vec<FloorWords>,
    /// Строки подсказки о задаче.
    pub tasks: HashMap<String, Vec<String>>,
    /// Что лежит на этаже, по строке на вещь, и сколько там задач.
    pub holds: Vec<(Key, Vec<String>, usize)>,
    pub waits: usize,
    /// Влито из всех.
    pub merged: (usize, usize),
    /// Название всей очереди — подпись её коробки.
    pub whole: String,
    /// Кто из ждущих спрашивает, а не просто остановлен.
    pub asks: HashSet<String>,
}

fn floor_words(view: &View, has_live: bool) -> Vec<FloorWords> {
    let road = &view.road;
    let next = view.version.as_ref().and_then(|v| v.next.as_deref()).map(|n| n.trim_end_matches(".0"));
    let waiting = {
        let epics = view.unreleased.iter().filter(|w| w.epic.is_some()).count();
        let bugs: usize = view.unreleased.iter().map(|w| w.bugs).sum();
        let said: Vec<String> = [(epics > 0).then(|| words::epics(epics)), (bugs > 0).then(|| words::bugs(bugs))]
            .into_iter()
            .flatten()
            .collect();
        said.join(", ")
    };
    let base = match () {
        () if !has_live => words::GATHERS.to_owned(),
        () if waiting.is_empty() => words::READY.to_owned(),
        () => words::waiting(&waiting),
    };
    let live = view.version.as_ref().map_or_else(|| words::USERS.to_owned(), |v| words::shipped(&v.current));
    let floor = |key, title: String, note: String, code, icon| FloorWords { key, title, note, code, icon };
    vec![
        floor(Key::Task, words::TASK.into(), words::OWN.into(), false, Icon::Branch),
        floor(
            Key::Epic,
            if road.epic { words::EPIC } else { words::SHARED }.into(),
            words::TOGETHER.into(),
            false,
            Icon::Epic,
        ),
        floor(Key::Base, road.base.clone(), base, true, Icon::Branch),
        floor(
            Key::Release,
            next.map_or_else(|| words::RELEASE.into(), |n| format!("release/{n}")),
            words::YOURS.into(),
            next.is_some(),
            Icon::Release,
        ),
        floor(Key::Live, road.live.clone().unwrap_or_default(), live, true, Icon::Main),
    ]
}

/// Что делает задача: кто занят, сколько прошло и сколько осталось.
fn task(view: &View, row: &Row, now: Timestamp) -> Vec<String> {
    let step = row.steps.iter().find(|s| super::place::here(row) == Some(s.name));
    let mut said = vec![format!("{}  {}", row.number, row.title)];
    let name = match (row.step, step) {
        (_, Some(step)) => say::step(Some(step.name)),
        (None, None) => say::step(None),
        _ => words::DONE,
    };
    said.push(words::at_step(name));
    said.push(words::doing(row));
    let entry = view.now.iter().find(|n| n.id == row.id);
    let clock = entry.map(|n| n.time).or(step.map(|s| s.time));
    let spent = clock.map_or(0, |t| t.secs + t.since.map_or(0, |s| now.duration_since(s).as_secs()));
    let kind = if row.program { Who::Program } else { Who::Agent };
    let ahead = view
        .forecast
        .iter()
        .flat_map(|f| f.places.iter().flatten())
        .find(|a| a.kind == kind && a.what == What::Task(row.id.clone()));
    let left = ahead.map(|a| a.to.on(now).duration_since(now).as_secs()).filter(|s| *s > 0);
    let mut time = Vec::new();
    if spent > 0 {
        time.push(words::spent(&say::lasted(spent)));
    }
    if let Some(left) = left.filter(|_| row.mark == bdvr::list::Mark::Works) {
        // Остаток округляется вверх, как в старом окне: «ещё 0 мин» не бывает.
        time.push(words::left(&say::lasted((left + 59) / 60 * 60)));
    }
    if !time.is_empty() {
        said.push(time.join(", "));
    }
    said
}

pub fn notes(view: &View, scene: &Scene, now: Timestamp) -> Notes {
    let queue = &view.queue;
    let whole = view.progress.as_ref().and_then(|p| p.title.clone()).unwrap_or_default();
    let holds = scene.floors.iter().map(|floor| {
        let mut lines: Vec<String> =
            scene.cubes.iter().filter(|c| c.floor == floor.key).map(|c| format!("{}  {}", c.number, c.title)).collect();
        let mut tasks = lines.len();
        for x in scene.crates.iter().filter(|x| x.floor == floor.key) {
            match x.id {
                "box" => {
                    tasks += queue.len();
                    lines.push(whole.clone());
                }
                "waits:epic" => lines.extend(view.unreleased.iter().filter_map(|w| w.epic.as_deref().map(words::epic))),
                "waits:more" => {
                    let bugs: usize = view.unreleased.iter().map(|w| w.bugs).sum();
                    lines.extend((bugs > 0).then(|| words::bugs(bugs)));
                }
                "waits:rest" => lines.extend(x.number.as_deref().map(words::more)),
                _ => lines.extend(x.number.as_deref().map(words::shipped)),
            }
        }
        (floor.key, lines, tasks)
    });
    Notes {
        floors: floor_words(view, scene.floors.iter().any(|f| f.key == Key::Live)),
        tasks: queue.iter().map(|r| (r.id.clone(), task(view, r, now))).collect(),
        holds: holds.collect(),
        waits: queue.iter().filter(|r| r.step.is_none() && r.mark != bdvr::list::Mark::Done).count(),
        // Вся очередь разом: считать влитых по одному уже нечего.
        merged: if scene.crates.iter().any(|x| x.id == "box") {
            (0, 0)
        } else {
            (queue.iter().filter(|r| r.step == Some(4)).count(), queue.len())
        },
        whole,
        asks: queue.iter().filter(|r| r.asks).map(|r| r.id.clone()).collect(),
    }
}

impl Stage {
    /// Что под указателем и что о нём сказать: ключ, точка внутри схемы и строки подсказки.
    /// `opened` — этаж, по которому щёлкнули: о нём сказано всё, что на нём лежит.
    pub fn said(&self, size: Point, notes: &Notes, opened: Option<Key>) -> Option<(String, Point, Vec<String>)> {
        if let Some(cube) = self.scene.cubes.iter().find(|x| Some(&x.id) == self.hover.as_ref()) {
            let [top, ..] = self.faces(&self.camera(size), cube);
            let lines = notes.tasks.get(&cube.id).cloned().unwrap_or_default();
            return Some((cube.id.clone(), ((top[0].0 + top[2].0) / 2., top[1].1), lines));
        }
        let (key, p) = (self.floor?, self.pointer?);
        let words = notes.floors.iter().find(|f| f.key == key)?;
        let (_, holds, tasks) = notes.holds.iter().find(|h| h.0 == key)?;
        let count = if *tasks == 0 { words::NONE.to_owned() } else { say::tasks(*tasks) };
        let mut lines = vec![words.title.clone()];
        if opened == Some(key) {
            lines.push(words.note.clone());
            lines.extend(holds.iter().cloned());
            if holds.is_empty() {
                lines.push(count);
            }
        } else {
            lines.push(count);
        }
        Some((format!("{key:?}"), p, lines))
    }
}
