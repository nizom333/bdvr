//! Доски: какие колонки, что в них стоит и как по ним ходят клавишами. Рисуют `columns.rs` и `card.rs`.
use bdvr::list::Mark;
use bdvr::view::{Row, View};
use gpui::{App, Context, Keystroke, Window};

use super::arrange::{self, key_of};
use super::{By, Picked, Tasks, menu, words};
use crate::kanban::order;
use crate::parts::scroll::reveal;

/// Колонки «Состояний» по порядку.
const BOARD: [Mark; 7] = [Mark::Yours, Mark::Works, Mark::Own, Mark::Ready, Mark::Waits, Mark::Later, Mark::Done];

pub(super) struct Column<'a> {
    pub key: String,
    pub name: String,
    pub mark: Option<Mark>,
    /// Что видно: при поиске — найденное.
    pub rows: Vec<&'a Row>,
    /// Её можно сложить в узкую полосу.
    pub folds: bool,
    pub narrow: bool,
}

impl Column<'_> {
    /// Внизу этой колонки записывают задачу.
    pub fn writes(&self) -> bool {
        self.key == "ready" || self.key == "rest"
    }

    /// Имя карточки среди нарисованных: в эпиках и группах задача бывает не в одной колонке.
    pub fn slot(&self, id: &str) -> String {
        if self.key.starts_with("of:") { format!("{}/{id}", self.key) } else { id.to_owned() }
    }
}

/// Ждущая очереди: только таких переставляют.
pub(super) fn queued<'a>(view: &'a View, id: &str) -> Option<&'a Row> {
    view.queue.iter().find(|r| r.id == id && order::movable(r))
}

impl Tasks {
    /// Колонки слева направо.
    pub(super) fn board_columns<'a>(&self, view: &'a View, cx: &App) -> Vec<Column<'a>> {
        let parts: Vec<(String, String, Option<Mark>, Vec<&Row>)> = match self.by {
            By::State => BOARD
                .iter()
                .enumerate()
                .map(|(n, &mark)| {
                    let rows = match mark {
                        Mark::Done => view.done.iter().collect(),
                        _ => view.sections.iter().filter(|s| s.mark == mark).flat_map(|s| &s.rows).collect(),
                    };
                    (key_of(mark), words::COLUMNS[n].to_owned(), Some(mark), rows)
                })
                .collect(),
            By::Epic | By::Group => {
                let mut parts: Vec<_> =
                    arrange::parts(view, self.by).into_iter().map(|p| (p.key, p.name, p.mark, p.rows)).collect();
                // «Без эпика» стоит и пустой: в ней записывают задачу.
                if !parts.iter().any(|p| p.0 == "rest") {
                    let name = if self.by == By::Epic { words::NO_EPIC } else { words::NO_GROUP };
                    let at = parts.iter().position(|p| p.0 == "done").unwrap_or(parts.len());
                    parts.insert(at, ("rest".into(), name.into(), None, Vec::new()));
                }
                parts
            }
        };
        let query = self.find.read(cx).text().trim().to_lowercase();
        let column = |(key, name, mark, mut rows): (String, String, Option<Mark>, Vec<&'a Row>)| {
            if key == "ready" {
                // Как поведёт очередь; кого она не ведёт, стоит после.
                let at = |r: &Row| view.queue.iter().position(|q| q.id == r.id).unwrap_or(usize::MAX);
                rows.sort_by_key(|r| at(r));
                order::reorder(&mut rows, self.shared.state.read(cx).order());
            }
            let empty = rows.is_empty();
            rows.retain(|r| {
                query.is_empty() || r.number.to_lowercase().contains(&query) || r.title.to_lowercase().contains(&query)
            });
            let writes = key == "ready" || key == "rest";
            let folds = key == "later" || key == "done" || (empty && !writes);
            let found = !query.is_empty() && !rows.is_empty();
            let narrow = folds && !found && !self.unfolded.contains(&key);
            Column { key, name, mark, rows, folds, narrow }
        };
        parts.into_iter().map(column).collect()
    }

    /// Задачи на виду: колонки слева направо, сверху вниз.
    pub(super) fn board_ids(&self, view: &View, cx: &App) -> Vec<String> {
        let mut ids: Vec<String> = Vec::new();
        for column in self.board_columns(view, cx).iter().filter(|c| !c.narrow) {
            for row in &column.rows {
                if !ids.contains(&row.id) {
                    ids.push(row.id.clone());
                }
            }
        }
        ids
    }

    /// Щелчок по карточке колонки `column`: ⇧ тянет выбор только внутри неё.
    pub(super) fn click_card(&mut self, column: &str, id: &str, mods: gpui::Modifiers, cx: &mut Context<Self>) {
        let Some(view) = self.shared.state.read(cx).view() else { return };
        let columns = self.board_columns(view, cx);
        let ids: Vec<String> =
            columns.iter().filter(|c| c.key == column).flat_map(|c| &c.rows).map(|r| r.id.clone()).collect();
        self.at = column.to_owned();
        if mods.secondary(cx) {
            self.picked.toggle(id);
        } else if mods.shift {
            self.picked.range(id, &ids);
        } else {
            self.picked = Picked::only(id);
        }
        self.picked_anew(cx);
    }

    /// Где стоят стрелки: колонка и строка.
    fn spot_of(&self, columns: &[Column]) -> Option<(usize, usize)> {
        let cursor = self.picked.cursor.as_deref()?;
        let row = |c: &Column| c.rows.iter().position(|r| r.id == cursor).filter(|_| !c.narrow);
        let own = columns.iter().enumerate().find(|(_, c)| c.key == self.at);
        own.and_then(|(n, c)| Some((n, row(c)?)))
            .or_else(|| columns.iter().enumerate().find_map(|(n, c)| Some((n, row(c)?))))
    }

    /// Стрелки: вверх и вниз по колонке, вбок — в соседнюю, где есть карточки.
    fn walk_board(&mut self, key: &str, extend: bool, cx: &mut Context<Self>) {
        let Some(view) = self.shared.state.read(cx).view() else { return };
        let columns = self.board_columns(view, cx);
        let full = |n: &usize| !columns[*n].narrow && !columns[*n].rows.is_empty();
        let to = match self.spot_of(&columns) {
            None => (0..columns.len()).find(full).map(|c| (c, 0)),
            Some((c, row)) => match key {
                "up" => row.checked_sub(1).map(|row| (c, row)),
                "down" => (row + 1 < columns[c].rows.len()).then_some((c, row + 1)),
                _ => {
                    let next = if key == "left" { (0..c).rev().find(full) } else { (c + 1..columns.len()).find(full) };
                    next.map(|n| (n, row.min(columns[n].rows.len() - 1)))
                }
            },
        };
        let Some((column, row)) = to else { return };
        let at = columns[column].key.clone();
        let id = columns[column].rows[row].id.clone();
        let ids: Vec<String> = columns[column].rows.iter().map(|r| r.id.clone()).collect();
        let slot = columns[column].slot(&id);
        if extend && at == self.at {
            self.picked.range(&id, &ids);
        } else {
            self.picked = Picked::only(&id);
        }
        self.at = at;
        self.show_card(&slot);
        self.picked_anew(cx);
    }

    /// Выбранная клавишей не должна остаться за краем.
    fn show_card(&self, slot: &str) {
        let Some(card) = self.memory.borrow().get(slot).map(|s| s.home) else { return };
        let Some(list) = self.lists.get(&self.at) else { return };
        reveal(&list.handle, &self.across, card);
    }

    /// `Enter`: меню карточки под курсором, как по правой кнопке.
    pub(super) fn menu_here(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.shared.state.read(cx).view() else { return };
        let columns = self.board_columns(view, cx);
        let Some((c, r)) = self.spot_of(&columns) else { return };
        let row = columns[c].rows[r].clone();
        let at = self
            .memory
            .borrow()
            .get(&columns[c].slot(&row.id))
            .map(|s| s.shown + gpui::point(s.home.size.width / 2., s.home.size.height / 2.));
        let Some(at) = at else { return };
        self.at = columns[c].key.clone();
        menu::open(self, &row, at, window, cx);
    }

    pub(super) fn board_key(&mut self, key: &Keystroke, cx: &mut Context<Self>) -> bool {
        let mods = key.modifiers;
        match key.key.as_str() {
            "up" | "down" if mods.alt => {
                let Some(id) = self.picked.cursor.clone() else { return true };
                self.step(&id, if key.key == "up" { -1 } else { 1 }, cx);
            }
            "up" | "down" | "left" | "right" if !mods.secondary(cx) => self.walk_board(&key.key, mods.shift, cx),
            "enter" => {
                self.menu_asked = true;
                cx.notify();
            }
            _ => return false,
        }
        true
    }

    /// Что стоит на досках: название колонки, узкая ли она, номера задач — для тестов.
    pub fn board(&self, cx: &App) -> Vec<(String, bool, Vec<String>)> {
        let Some(view) = self.shared.state.read(cx).view() else { return Vec::new() };
        let shown = |c: Column| (c.name, c.narrow, c.rows.iter().map(|r| r.number.clone()).collect());
        self.board_columns(view, cx).into_iter().map(shown).collect()
    }
}
