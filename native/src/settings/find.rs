//! Поиск настройки по названию, пояснению, ключу и разделу.
use super::{Row, Section};

/// Регистр и «ё» не различаются.
fn plain(text: &str) -> String {
    text.to_lowercase().replace('ё', "е")
}

/// Номер раздела и строка, где есть все набранные слова; пустой запрос не находит ничего.
pub fn matching(sections: &'static [Section], asked: &str) -> Vec<(usize, &'static Row)> {
    let asked = plain(asked);
    let asked: Vec<&str> = asked.split_whitespace().collect();
    if asked.is_empty() {
        return Vec::new();
    }
    let rows =
        sections.iter().enumerate().flat_map(|(at, s)| s.groups.iter().flat_map(|g| g.rows).map(move |r| (at, r)));
    rows.filter(|(at, row)| {
        let text = plain(&[row.key, row.title, row.hint, row.why, sections[*at].name].join(" "));
        asked.iter().all(|word| text.contains(word))
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::super::SECTIONS;
    use super::*;

    fn keys(asked: &str) -> Vec<&'static str> {
        matching(SECTIONS, asked).into_iter().map(|(_, row)| row.key).collect()
    }

    #[test]
    fn a_setting_is_found_by_title_explanation_key_and_section() {
        assert_eq!(keys("задач сразу"), ["queue.parallel"]);
        assert_eq!(keys("ПОРТЫ"), ["queue.ahead"]);
        assert_eq!(keys("rate.model"), ["rate.model"]);
        assert_eq!(keys("идет сессии"), ["queue.parallel"]);
        assert_eq!(keys("порядок").len(), 5);
        assert!(keys("нет такого").is_empty() && keys("  ").is_empty());
    }

    #[test]
    fn every_row_of_every_section_is_a_setting_once() {
        let rows: Vec<&Row> = SECTIONS.iter().flat_map(|s| s.groups).flat_map(|g| g.rows).collect();
        for row in &rows {
            assert!(bdvr::settings::find(row.key).is_ok(), "{}", row.key);
            assert_eq!(rows.iter().filter(|r| r.key == row.key).count(), 1, "{}", row.key);
        }
    }
}
