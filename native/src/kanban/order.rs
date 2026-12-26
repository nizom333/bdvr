//! Кто в какой колонке и можно ли переставить ждущие. О рисовании не знает.
use bdvr::list::Mark;
use bdvr::view::Row;

/// Колонки по порядку: ждут, код, проверка, приёмка.
pub const COLUMNS: usize = 4;

/// Влита в общую ветку: своей колонки у неё больше нет.
pub fn landed(row: &Row) -> bool {
    row.mark == Mark::Done || row.step == Some(4)
}

/// `order` — порядок ждущих, о котором уже попросили, а снимок его ещё не показывает.
pub fn columns<'a>(queue: &'a [Row], order: &[String]) -> [Vec<&'a Row>; COLUMNS] {
    let mut out: [Vec<&Row>; COLUMNS] = Default::default();
    for row in queue.iter().filter(|r| !landed(r)) {
        // Слияние идёт из приёмки и колонки своей не имеет.
        out[row.step.map_or(0, |s| usize::from(s).min(2) + 1)].push(row);
    }
    reorder(&mut out[0], order);
    out
}

/// Как и в программе: названные меняются местами между собой, остальные стоят где стояли.
pub fn reorder(rows: &mut [&Row], order: &[String]) {
    let place = |r: &Row| order.iter().position(|id| *id == r.id);
    let mut named: Vec<&Row> = rows.iter().copied().filter(|r| place(r).is_some()).collect();
    named.sort_by_key(|r| place(r));
    let mut named = named.into_iter();
    for row in rows {
        if place(row).is_some() {
            *row = named.next().unwrap_or(row);
        }
    }
}

/// Переставляют только ждущих запуска: спросившая уже начата.
pub fn movable(row: &Row) -> bool {
    row.step.is_none() && row.mark != Mark::Yours && !landed(row)
}

/// Ждущая `task` не может встать раньше `blocker`, которую ждёт. Номера задач.
#[derive(Debug, PartialEq, Eq)]
pub struct Outrun {
    pub task: String,
    pub blocker: String,
}

/// Ждущую `id` — на место `to`. `None` — ничего не меняется. Смотрим только на тех, кого `id` обгоняет:
/// порядок остальных был таким и до неё, пусть и нарушенный.
pub fn moved(waiting: &[&Row], id: &str, to: usize) -> Option<Result<Vec<String>, Outrun>> {
    let from = waiting.iter().position(|r| r.id == id)?;
    if to >= waiting.len() || to == from {
        return None;
    }
    let row = waiting[from];
    let outrun = |task: &Row, blocker: &Row| Outrun { task: task.number.clone(), blocker: blocker.number.clone() };
    let refused = if to < from {
        waiting[to..from].iter().find(|r| row.waits_for.contains(&r.id)).map(|b| outrun(row, b))
    } else {
        waiting[from + 1..=to].iter().find(|r| r.waits_for.iter().any(|w| w == id)).map(|t| outrun(t, row))
    };
    if let Some(refused) = refused {
        return Some(Err(refused));
    }
    let mut ids: Vec<String> = waiting.iter().map(|r| r.id.clone()).collect();
    let taken = ids.remove(from);
    ids.insert(to, taken);
    Some(Ok(ids))
}
