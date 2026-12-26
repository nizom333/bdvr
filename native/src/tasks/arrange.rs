//! Задачи по разделам: по состоянию, эпику или группе, и что из этого видно.
use std::collections::HashSet;

use bdvr::list::Mark;
use bdvr::view::{Row, View};

use super::words;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum By {
    #[default]
    State,
    Epic,
    Group,
}

pub const BY: [By; 3] = [By::State, By::Epic, By::Group];

/// Раздел: заголовок и его задачи.
pub struct Part<'a> {
    pub key: String,
    pub name: String,
    /// Значок заголовка — по состоянию; у эпика и группы его нет.
    pub mark: Option<Mark>,
    pub rows: Vec<&'a Row>,
}

/// Строка таблицы: заголовок раздела или задача.
pub enum Line<'a> {
    Head { key: String, name: String, mark: Option<Mark>, count: usize, open: bool },
    Row(&'a Row),
}

/// Эти разделы смотрят редко: с открытия они свёрнуты.
pub fn folded() -> HashSet<String> {
    ["later", "done"].map(String::from).into()
}

pub(super) fn key_of(mark: Mark) -> String {
    format!("{mark:?}").to_lowercase()
}

pub fn parts(view: &View, by: By) -> Vec<Part<'_>> {
    let open = view.sections.iter().flat_map(|s| &s.rows);
    let mut parts: Vec<Part> = match by {
        By::State => view
            .sections
            .iter()
            .map(|s| Part {
                key: key_of(s.mark),
                name: s.name.clone(),
                mark: Some(s.mark),
                rows: s.rows.iter().collect(),
            })
            .collect(),
        By::Epic => {
            gathered(open, |r| r.epic.iter().map(|e| (e.id.clone(), e.title.clone())).collect(), words::NO_EPIC)
        }
        By::Group => gathered(open, |r| r.groups.iter().map(|g| (g.clone(), g.clone())).collect(), words::NO_GROUP),
    };
    if !view.done.is_empty() {
        let rows = view.done.iter().collect();
        parts.push(Part { key: "done".into(), name: words::DONE.into(), mark: Some(Mark::Done), rows });
    }
    parts.retain(|p| !p.rows.is_empty());
    parts
}

/// Разделы по имени, задачи без раздела — последними.
fn gathered<'a>(
    rows: impl Iterator<Item = &'a Row>,
    of: impl Fn(&Row) -> Vec<(String, String)>,
    rest: &str,
) -> Vec<Part<'a>> {
    let mut named: Vec<Part> = Vec::new();
    let mut alone = Part { key: "rest".into(), name: rest.into(), mark: None, rows: Vec::new() };
    for row in rows {
        let into = of(row);
        if into.is_empty() {
            alone.rows.push(row);
        }
        for (id, name) in into {
            let key = format!("of:{id}");
            match named.iter_mut().find(|p| p.key == key) {
                Some(part) => part.rows.push(row),
                None => named.push(Part { key, name, mark: None, rows: vec![row] }),
            }
        }
    }
    named.sort_by_cached_key(|p| p.name.to_lowercase());
    named.push(alone);
    named
}

/// Поиск — по номеру и названию; пока ищут, раскрыто всё, а разделы без найденного не видны.
pub fn lines<'a>(parts: Vec<Part<'a>>, folded: &HashSet<String>, query: &str) -> Vec<Line<'a>> {
    let query = query.trim().to_lowercase();
    let found = |r: &Row| r.number.to_lowercase().contains(&query) || r.title.to_lowercase().contains(&query);
    let mut lines = Vec::new();
    for part in parts {
        let count = part.rows.len();
        let rows: Vec<&Row> = part.rows.into_iter().filter(|r| query.is_empty() || found(r)).collect();
        if rows.is_empty() {
            continue;
        }
        let open = !query.is_empty() || !folded.contains(&part.key);
        lines.push(Line::Head { key: part.key, name: part.name, mark: part.mark, count, open });
        if open {
            lines.extend(rows.into_iter().map(Line::Row));
        }
    }
    lines
}
