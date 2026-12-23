//! Справка о задаче: что в ней есть, чего в ней нет и что сказано, когда сказать нечего.

use std::path::Path;

use bdvr::brief;
use bdvr::forest::Forest;
use bdvr::model::{Dep, Issue, Status};
use bdvr::work::Left;

fn task(id: &str, title: &str, text: &str) -> Issue {
    Issue { id: id.into(), title: title.into(), description: text.into(), priority: 2, ..Issue::default() }
}

/// Задача `id`, которая ждёт `on`.
fn waits(id: &str, on: &str, status: Status) -> Issue {
    let dep = Dep { issue_id: id.into(), depends_on_id: on.into(), kind: "blocks".into() };
    Issue { status, dependencies: vec![dep], ..task(id, "Следующая", "") }
}

#[test]
fn everything_the_session_would_ask_for_is_in_one_text() {
    let mine = Issue {
        issue_type: "bug".into(),
        labels: vec!["complexity:simple".into()],
        parent: "shop-1".into(),
        design: "Скидка — свойство строки чека.".into(),
        acceptance_criteria: "- [ ] скидка не больше цены".into(),
        notes: "Done in shop-3 (Цены): отрицательная цена".into(),
        ..task("shop-2", "Скидка", "## What to build\nСчитать скидку.")
    };
    let epic = Issue {
        acceptance_criteria: "Чек сходится.".into(), ..task("shop-1", "Корзина", "Цель эпика.")
    };
    let forest = Forest::new(vec![
        epic,
        mine.clone(),
        waits("shop-4", "shop-2", Status::Open),
        waits("shop-5", "shop-2", Status::Closed),
    ]);
    let comments = ["DECISION: округляем вниз".to_owned(), "PROBLEM: git ждал замок\n".to_owned()];
    let text = brief::text(&forest, &mine, &comments, Some(&Left::default()));

    let at = |what: &str| text.find(what).unwrap_or_else(|| panic!("нет «{what}»:\n{text}"));
    let order = [
        "# Task shop-2: Скидка\nbug, P2, complexity:simple",
        "Считать скидку.",
        "## Design\nСкидка — свойство строки чека.",
        "## Acceptance criteria\n- [ ] скидка не больше цены",
        "## Notes\nDone in shop-3",
        "# Comments, oldest first\n\nDECISION: округляем вниз\n\n---\n\nPROBLEM: git ждал замок\n",
        "# Epic shop-1: Корзина",
        "Цель эпика.\n\n## Acceptance criteria\nЧек сходится.",
        "# Tasks that wait for this one\n\n- shop-4: Следующая",
        "# Branch of the task\n\nNo commits of its own and no uncommitted changes.",
    ];
    assert!(order.map(at).is_sorted(), "{text}");
    assert!(!text.contains("shop-5"), "закрытая уже никого не ждёт: {text}");
}

#[test]
fn what_is_absent_is_said_or_left_out() {
    let alone = task("shop-2", "Скидка", "Считать.");
    let text = brief::text(&Forest::new(vec![alone.clone()]), &alone, &[" ".to_owned()], None);
    assert!(text.contains("# Comments: none"), "пустой комментарий — не комментарий: {text}");
    assert!(text.contains("# Branch of the task: none of its own"), "{text}");
    for no in ["# Epic", "wait for this one", "Design", "Acceptance", "Notes"] {
        assert!(!text.contains(no), "{no}: {text}");
    }
}

#[test]
fn work_of_an_earlier_session_is_named() {
    let is = task("shop-2", "Скидка", "Считать.");
    let forest = Forest::new(vec![is.clone()]);
    let begun = |commits: &str, changes: &str| {
        brief::text(&forest, &is, &[], Some(&Left { commits: commits.into(), changes: changes.into() }))
    };
    let both = begun("1a2b3c4 shop-2: скидка", " M src/cart.rs");
    assert!(both.contains("newest first:\n1a2b3c4 shop-2: скидка\nUncommitted:\n M src/cart.rs"), "{both}");
    let dirty = begun("", "?? new.rs");
    assert!(dirty.contains("newest first:\nnone\nUncommitted:\n?? new.rs"), "{dirty}");
    assert!(!both.contains("No commits of its own") && !dirty.contains("No commits of its own"));
}

#[test]
fn a_long_epic_gives_its_last_notes_and_the_way_to_the_rest() {
    let done = |n: usize| format!("Done in shop-{n} (Задача): {}", "x".repeat(300));
    let notes = (10..40).map(done).collect::<Vec<_>>().join("\n");
    let epic = Issue { notes, ..task("shop-1", "Корзина", "Цель.") };
    let is = Issue {
        parent: "shop-1".into(), notes: "заметка ".repeat(1000), ..task("shop-2", "Скидка", "Считать.")
    };
    let text = brief::text(&Forest::new(vec![epic, is.clone()]), &is, &[], None);
    let (own, epic) = text.split_once("# Epic").unwrap();
    assert!(own.matches("заметка").count() == 1000, "свои заметки задачи целиком");
    assert!(epic.contains("all of them: `bd show shop-1`") && epic.contains("Done in shop-39 "), "{epic}");
    assert!(!epic.contains("Done in shop-10 ") && epic.len() < 4 * 1024, "{}", epic.len());
    // Первая из оставшихся — целая строка, а не её хвост.
    let first = epic.split_once("shop-1`)\n").unwrap().1;
    assert!(first.starts_with("Done in shop-"), "{first}");
}

#[test]
fn the_message_only_points_to_the_file() {
    let said = brief::message(Path::new("/доска задач/briefs/shop-2.md"));
    assert!(said.ends_with(r#"@"/доска задач/briefs/shop-2.md""#), "{said}");
}
