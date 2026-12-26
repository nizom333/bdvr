//! Что находится: задачи, эпики, команды и настройки — собранные один раз, при открытии.
use std::collections::HashSet;

use bdvr::view::{Row, View};

use super::rank::{Haystack, Query};
use super::words;
use crate::commands::{self, Item as Entry, MENUS, Now};
use crate::parts::Icon;
use crate::settings::Section;

/// Сколько строк у группы и в недавнем.
const MOST: usize = 6;
const RECENT: usize = 8;

/// Что сделать с выбранной строкой.
#[derive(Clone)]
pub(crate) enum Target {
    Task(String),
    Epic(String),
    Command(&'static commands::Command),
    Setting(&'static str),
    Write(String),
}

impl Target {
    /// Под этим именем помнится выбранное.
    pub fn key(&self) -> String {
        match self {
            Self::Task(id) => format!("task:{id}"),
            Self::Epic(id) => format!("epic:{id}"),
            Self::Command(command) => format!("command:{}", command.id),
            Self::Setting(key) => format!("setting:{key}"),
            Self::Write(_) => String::new(),
        }
    }
}

#[derive(Clone)]
pub(crate) struct Item {
    pub target: Target,
    pub title: String,
    pub hint: String,
    pub glyph: Icon,
}

#[derive(Default)]
struct Kind {
    items: Vec<Item>,
    hays: Vec<Haystack>,
}

impl Kind {
    fn add(&mut self, item: Item, extra: &str) {
        self.hays.push(Haystack::new(&item.title, extra));
        self.items.push(item);
    }
}

/// Порядок групп, когда они подходят одинаково.
const NAMES: [&str; 4] = [words::TASKS, words::EPICS, words::COMMANDS, words::SETTINGS];

#[derive(Default)]
pub(crate) struct Index {
    kinds: [Kind; 4],
}

/// Группа на экране.
pub(crate) struct Found {
    pub name: &'static str,
    pub items: Vec<Item>,
}

impl Index {
    pub fn new(view: Option<&View>, now: &Now, sections: &'static [Section]) -> Self {
        let mut index = Self::default();
        let [tasks, epics, orders, settings] = &mut index.kinds;
        if let Some(view) = view {
            index_tasks(view, tasks, epics);
        }
        index_commands(now, orders);
        for section in sections {
            for row in section.groups.iter().flat_map(|g| g.rows) {
                let target = Target::Setting(row.key);
                let item = Item { target, title: row.title.into(), hint: row.key.into(), glyph: Icon::Settings };
                settings.add(item, &[row.key, row.hint, row.why, section.name].join(" "));
            }
        }
        index
    }

    /// Группы с подходящим: та, где совпадение ближе, выше. Пусто набрано — недавнее из `recent`.
    pub fn found(&self, typed: &str, recent: &[String]) -> Vec<Found> {
        let query = Query::new(typed);
        if query.is_empty() {
            let mut seen = HashSet::new();
            let all = || self.kinds.iter().flat_map(|k| &k.items);
            let items = recent.iter().filter(|key| seen.insert(key.as_str()));
            let items = items.filter_map(|key| all().find(|i| i.target.key() == *key).cloned());
            let items: Vec<Item> = items.take(RECENT).collect();
            return (!items.is_empty()).then_some(Found { name: words::RECENT, items }).into_iter().collect();
        }
        let mut groups: Vec<(u32, Found)> = self
            .kinds
            .iter()
            .zip(NAMES)
            .filter_map(|(kind, name)| {
                let best = query.best(kind.hays.iter());
                let closest = best.first()?.0;
                let items = best.iter().take(MOST).map(|&(_, at)| kind.items[at].clone()).collect();
                Some((closest, Found { name, items }))
            })
            .collect();
        groups.sort_by_key(|(score, _)| *score);
        if groups.is_empty() {
            let title = typed.trim().to_owned();
            let item = Item {
                title: words::write(&title),
                target: Target::Write(title),
                hint: String::new(),
                glyph: Icon::Plus,
            };
            return vec![Found { name: "", items: vec![item] }];
        }
        groups.into_iter().map(|(_, found)| found).collect()
    }
}

fn index_tasks(view: &View, tasks: &mut Kind, epics: &mut Kind) {
    let rows = view.queue.iter().chain(view.sections.iter().flat_map(|s| &s.rows)).chain(&view.done);
    let mut seen = HashSet::new();
    let rows: Vec<&Row> = rows.filter(|r| seen.insert(r.id.as_str())).collect();
    for row in &rows {
        let title = format!("{} {}", row.number, row.title);
        let target = Target::Task(row.id.clone());
        tasks.add(Item { target, title, hint: row.words.clone(), glyph: Icon::Tasks }, &row.id);
    }
    let inside = rows.iter().filter_map(|r| r.epic.as_ref()).map(|e| (e.id.as_str(), e.title.as_str()));
    let next = view.next.iter().filter(|n| n.epic).map(|n| (n.id.as_str(), n.title.as_str()));
    let mut seen = HashSet::new();
    for (id, title) in inside.chain(next).filter(|(id, _)| seen.insert(*id)) {
        let count = rows.iter().filter(|r| r.epic.as_ref().is_some_and(|e| e.id == id)).count();
        let hint = if count > 0 { crate::words::tasks(count) } else { String::new() };
        let target = Target::Epic(id.to_owned());
        epics.add(Item { target, title: title.into(), hint, glyph: Icon::Spec }, id);
    }
}

/// Только то, что сейчас можно сделать. Правка текста — дело самого поля, искать её незачем.
fn index_commands(now: &Now, orders: &mut Kind) {
    for menu in MENUS {
        for item in menu.items {
            let (sub, commands) = match item {
                Entry::Do(command) => (None, std::slice::from_ref(command)),
                Entry::Sub(name, commands) => (Some(*name), *commands),
                Entry::Projects | Entry::Line => continue,
            };
            for command in commands {
                if command.id == super::COMMAND || command.typed() || !command.ready(now) {
                    continue;
                }
                let name = command.title(now);
                // «Сама» без названия своего меню ничего не говорит.
                let title = sub.map_or_else(|| name.clone(), |sub| format!("{sub}: {name}"));
                let hint = command.shortcut(now);
                let item = Item { target: Target::Command(command), title, hint, glyph: Icon::Quick };
                orders.add(item, menu.name);
            }
        }
    }
}
