//! Что уже в основной ветке и ждёт выпуска: эпики по одному и баги вне эпиков одной строкой.

use std::path::Path;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::{View, line};
use crate::places;
use crate::screen::Shot;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unreleased {
    /// Название эпика; `None` — строка про баги.
    pub epic: Option<String>,
    /// Сколько багов в строке.
    pub bugs: usize,
    /// С какого времени ждёт.
    pub since: Timestamp,
}

/// Номер, что сейчас у покупателей, и номер следующего выпуска.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version {
    pub current: String,
    /// Следующий по счёту второго числа; `None` — из тега его не вывести.
    pub next: Option<String>,
}

fn following(number: &str) -> Option<String> {
    let mut parts = number.split(['-', '+']).next()?.split('.');
    let (major, minor) = (parts.next()?, parts.next()?.parse::<u64>().ok()?);
    Some(format!("{major}.{}.0", minor + 1))
}

impl View {
    /// `tag` — тег последнего выпуска; читает его тот, у кого есть git.
    pub fn version(mut self, tag: Option<String>) -> Self {
        let number = tag.filter(|_| self.road.live.is_some()).map(|tag| line(tag.trim_start_matches('v')));
        self.version = number.map(|current| Version { next: following(&current), current });
        self
    }

    /// `since` — когда двигали ветку выпусков; `None` — её ещё нет. Время читает тот, у кого есть git.
    pub fn unreleased(mut self, shot: &Shot, since: Option<Timestamp>) -> Self {
        let (Some(forest), Some(since), Some(_)) = (&shot.forest, since, &self.road.live) else { return self };
        let mut closed: Vec<_> = forest
            .roots_and_epics()
            .into_iter()
            .filter(|id| !forest.in_epic(id))
            .filter_map(|id| forest.get(id))
            .filter_map(|is| Some((is.closed_at.filter(|&at| is.closed() && at > since)?, is)))
            .collect();
        closed.sort_by_key(|&(at, _)| at);
        let epics = closed.iter().filter(|(_, is)| is.issue_type == "epic");
        self.unreleased =
            epics.map(|&(since, is)| Unreleased { epic: Some(line(&is.title)), bugs: 0, since }).collect();
        let mut bugs = closed.iter().filter(|(_, is)| is.issue_type == "bug");
        if let Some(&(since, _)) = bugs.next() {
            self.unreleased.push(Unreleased { epic: None, bugs: 1 + bugs.count(), since });
        }
        self
    }
}

/// Когда последний раз двигали ветку выпусков: что закрыто позже, в неё ещё не попало.
pub fn released_at(project: &Path, live: &str) -> Option<Timestamp> {
    let branch = format!("refs/heads/{live}");
    let at = places::git(project, &["log", "-1", "--format=%ct", &branch, "--"]);
    Timestamp::from_second(at.first()?.parse().ok()?).ok()
}

/// Тег последнего выпуска в ветке выпусков, как у `release::last`.
pub fn released_version(project: &Path, live: &str) -> Option<String> {
    let branch = format!("refs/heads/{live}");
    places::git(project, &["describe", "--tags", "--abbrev=0", "--match", "v[0-9]*", &branch]).into_iter().next()
}
