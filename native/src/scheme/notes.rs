//! Слова «Схемы»: что написано у этажей и что сказать о месте под указателем.
use std::collections::HashMap;

use bdvr::view::View;
use jiff::Timestamp;

use super::place::{Camera, Key, Point};
use super::stage::Stage;
use super::words;
use crate::words as say;

/// Слова для схемы: названия этажей и что сказать о задаче под указателем.
pub struct Notes {
    pub floors: Vec<(Key, String, String)>,
    pub tasks: HashMap<String, Vec<String>>,
}

impl Notes {
    pub(super) fn of(&self, key: Key) -> (String, String) {
        self.floors.iter().find(|f| f.0 == key).map(|f| (f.1.clone(), f.2.clone())).unwrap_or_default()
    }
}

pub fn notes(view: &View, now: Timestamp) -> Notes {
    let on = |key: Key, name: String, note: &str| (key, name, note.to_owned());
    let release = view.unreleased.len();
    let mut floors = vec![
        on(Key::Task, words::TASK.0.into(), words::TASK.1),
        on(Key::Base, view.road.base.clone(), &if release > 0 { words::waiting(release) } else { words::MAIN.into() }),
        on(Key::Release, words::RELEASE.0.into(), words::RELEASE.1),
        on(Key::Live, words::LIVE.into(), view.version.as_ref().map_or(words::NEVER, |v| v.current.as_str())),
    ];
    if let Some(branch) = &view.road.branch {
        floors.push(on(Key::Epic, branch.clone(), words::TOGETHER));
    }
    let tasks = view.queue.iter().map(|row| {
        let mut said = vec![format!("{}  {}", row.number, row.title), row.words.clone()];
        let taken: i64 =
            row.steps.iter().map(|s| s.time.secs + s.time.since.map_or(0, |t| now.duration_since(t).as_secs())).sum();
        if taken > 0 {
            said.push(words::total(&say::lasted(taken)));
        }
        (row.id.clone(), said)
    });
    Notes { floors, tasks: tasks.collect() }
}

impl Stage {
    /// Что под указателем и что о нём сказать: ключ, точка внутри схемы и строки подсказки.
    pub fn said(&self, size: Point, notes: &Notes) -> Option<(String, Point, Vec<String>)> {
        if let Some(cube) = self.scene.cubes.iter().find(|x| Some(&x.id) == self.hover.as_ref()) {
            let camera = Camera::new(&self.scene.floors, size, self.look);
            let [top, ..] = self.faces(&camera, cube);
            let lines = notes.tasks.get(&cube.id).cloned().unwrap_or_default();
            return Some((cube.id.clone(), ((top[0].0 + top[2].0) / 2., top[1].1), lines));
        }
        let (key, p) = (self.floor?, self.pointer?);
        let on = self.scene.cubes.iter().filter(|x| x.floor == key).count();
        (on > 0).then(|| (format!("{key:?}"), p, vec![notes.of(key).0, say::tasks(on)]))
    }
}
