//! Дерево задач для просмотра: эпик → задачи. Чистая функция от леса и вида: экран только
//! рисует её строки, поэтому порядок, раскрытие и фильтры проверяются без терминала.

use std::collections::HashSet;

use crate::forest::Forest;

/// Как смотреть на дерево.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct View {
    /// Раскрытые задачи.
    pub open: HashSet<String>,
    /// Показывать закрытые.
    pub closed: bool,
    /// Только те, что очередь возьмёт сейчас.
    pub ready: bool,
    /// Часть ID или заголовка, без учёта регистра.
    pub find: String,
}

impl View {
    /// С фильтром видно всё найденное: раскрывать руками было бы нечего.
    fn filtering(&self) -> bool {
        self.ready || !self.find.is_empty()
    }
}

/// Строка дерева.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub id: String,
    pub depth: usize,
    /// Внутри есть что показать.
    pub kids: bool,
    /// Раскрыта: её задачи идут следом.
    pub open: bool,
}

pub fn rows(forest: &Forest, view: &View) -> Vec<Node> {
    let find = view.find.to_lowercase();
    let mut out = Vec::new();
    for id in forest.roots() {
        walk(forest, view, &find, id, 0, &mut out);
    }
    out
}

/// Добавляет задачу и то, что в ней видно. Задача остаётся, если подходит сама или что-то внутри.
fn walk(forest: &Forest, view: &View, find: &str, id: &str, depth: usize, out: &mut Vec<Node>) -> bool {
    let mut inside = Vec::new();
    let mut kids = false;
    for c in forest.children(id) {
        kids |= walk(forest, view, find, c, depth + 1, &mut inside);
    }
    if !kids && !fits(forest, view, find, id) {
        return false;
    }
    let open = kids && (view.filtering() || view.open.contains(id));
    out.push(Node { id: id.to_owned(), depth, kids, open });
    if open {
        out.extend(inside);
    }
    true
}

fn fits(forest: &Forest, view: &View, find: &str, id: &str) -> bool {
    let Some(is) = forest.get(id) else { return false };
    let found = find.is_empty() || id.to_lowercase().contains(find) || is.title.to_lowercase().contains(find);
    found && (view.closed || !is.closed()) && (!view.ready || forest.hold(id).is_none())
}
