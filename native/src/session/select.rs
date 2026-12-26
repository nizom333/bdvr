//! Выделенное мышью в ячейках терминала.
use bdvr::pane::picture::Line;

use super::cells;

/// Строка и столбец.
pub type Cell = (usize, usize);

/// Концы по порядку, оба входят.
pub fn ordered((a, b): (Cell, Cell)) -> (Cell, Cell) {
    if a <= b { (a, b) } else { (b, a) }
}

/// Текст от конца до конца: хвостовые пробелы строк не копируются.
pub fn text(lines: &[Line], ends: (Cell, Cell)) -> String {
    let (from, to) = ordered(ends);
    let row = |at: usize| {
        let all = lines.get(at).map(cells::cells).unwrap_or_default();
        let first = if at == from.0 { from.1 } else { 0 };
        let past = if at == to.0 { to.1 + 1 } else { all.len() };
        all.get(first.min(all.len())..past.min(all.len())).unwrap_or_default().concat().trim_end().to_owned()
    };
    (from.0..=to.0).map(row).collect::<Vec<_>>().join("\n")
}
