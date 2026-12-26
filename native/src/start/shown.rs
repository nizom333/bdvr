//! Подписи строк ещё не начатого: когда задача пойдёт по прогнозу и после каких.
use bdvr::forecast::{Forecast, What};
use bdvr::view::{Row, Start};
use jiff::Timestamp;

use super::words;
use crate::words as say;

pub(crate) fn said(start: &Start, forecast: Option<&Forecast>, now: Timestamp) -> Vec<Row> {
    let spans: Vec<_> = forecast.iter().flat_map(|f| f.places.iter().flatten()).collect();
    let clock = |at: Timestamp| say::clock(at.as_second());
    let said = |row: &Row| {
        if start.unclear.contains(&row.id) {
            return Some(words::SKIPS.to_owned());
        }
        let mine = || spans.iter().filter(|s| matches!(&s.what, What::Task(id) if *id == row.id));
        let from = mine().map(|s| s.from.on(now)).min()?;
        let to = mine().map(|s| s.to.on(now)).max()?;
        let range = format!("{}–{}", clock(from), clock(to));
        Some(match row.waits_for.is_empty() {
            true => range,
            false => format!("{range}, {}", words::after(&row.waits_for)),
        })
    };
    start
        .view
        .queue
        .iter()
        .map(|row| Row { words: said(row).unwrap_or_else(|| row.words.clone()), ..row.clone() })
        .collect()
}
