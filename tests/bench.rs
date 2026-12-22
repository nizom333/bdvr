//! Сравнение настроек: граница расхода и таблица.

use bdvr::bench::{self, Bound, Cell, Range, Round};
use bdvr::words;
use jiff::Timestamp;

fn round(model: &str, cells: &[(&str, bool, u64)]) -> Round {
    let cell = |&(task, accepted, tokens): &(&str, bool, u64)| Cell {
        task: task.into(),
        accepted,
        tokens,
        micros: 100_000,
        secs: 60,
        requests: 5,
    };
    Round {
        at: Timestamp::UNIX_EPOCH,
        model: model.into(),
        effort: "low".into(),
        cells: cells.iter().map(cell).collect(),
    }
}

#[test]
fn the_bound_counts_every_run_at_its_cap() {
    // Opus: $4 за миллион входа, чтение кеша — 5% от него, то есть $0,2.
    assert_eq!(bench::bound(5, 3, 2, "opus"), Bound { sessions: 15, dollars: 30, tokens: 150_000_000 });
    assert_eq!(bench::bound(0, 3, 2, "opus").dollars, 0);
}

#[test]
fn the_score_shows_the_spread_not_one_run() {
    let r = round("opus", &[("a", true, 10), ("b", true, 5), ("a", false, 40), ("a", true, 20), ("a", true, 30)]);
    assert_eq!(r.tasks(), ["a", "b"]);
    let a = r.score("a").unwrap();
    assert_eq!((a.accepted, a.runs, a.tokens), (3, 4, Range { median: 25, min: 10, max: 40 }));
    assert_eq!(r.score("c"), None);
}

#[test]
fn a_difference_inside_the_spread_is_called_so() {
    let old = round("opus", &[("a", true, 10_000), ("a", true, 30_000), ("b", true, 50_000)]);
    let near = round("sonnet", &[("a", true, 20_000), ("a", false, 40_000), ("b", true, 1_000), ("c", true, 1_000)]);
    let table = words::bench_table(&near, Some(&old));
    let of =
        |task: &str| table.split(&format!("\n{task}\n")).nth(1).unwrap().lines().take(3).collect::<Vec<_>>().join("\n");
    assert!(of("a").contains("токены — в пределах разброса") && of("a").contains("стало    1/2"), "{table}");
    assert!(of("b").contains("токены — меньше"), "{table}");
    assert!(of("c").starts_with("  стало    1/1"), "новой задаче сравнивать не с чем: {table}");
    assert!(table.contains("всего было:  принято 3 из 3") && table.contains("всего стало: принято 3 из 4"), "{table}");
}
