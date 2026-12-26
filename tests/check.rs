//! Готовы ли задачи к очереди: чего в них не хватает.

use std::collections::{HashMap, HashSet};

use bdvr::check::{Fix, Kind, check, fixes};
use bdvr::forest::{Forest, Target, repoint};
use bdvr::merge::Reason;
use serde_json::{Value, json};

fn now() -> jiff::Timestamp {
    "2026-12-24T00:00:00Z".parse().unwrap()
}

/// Задача, в которой есть всё: в эпике `e`, с критерием, сложностью и местом начала.
fn good(id: &str, more: Value) -> Value {
    let mut v = json!({"id": id, "title": id, "status": "open", "issue_type": "task", "parent": "e",
        "labels": ["complexity:simple"],
        "description": "## Acceptance criteria\n- [ ] x\n\n## Where to look\n- `a.rs`\n"});
    v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    v
}

fn found(tasks: Vec<Value>, target: &Target) -> Vec<(Kind, Vec<String>)> {
    let mut all = vec![json!({"id": "e", "title": "e", "status": "open", "issue_type": "epic"})];
    all.extend(tasks);
    let forest = Forest::new(serde_json::from_value(Value::Array(all)).unwrap());
    check(&forest, target, &HashSet::new(), &[], &|_| 0, now()).unwrap().into_iter().map(|p| (p.kind, p.ids)).collect()
}

/// Предложенные к объединению пары с причиной.
fn too_fine(tasks: Vec<Value>, target: &Target, taken: &[&str]) -> Vec<(Vec<String>, Reason)> {
    let mut all = vec![json!({"id": "e", "title": "e", "status": "open", "issue_type": "epic"})];
    all.extend(tasks);
    let forest = Forest::new(serde_json::from_value(Value::Array(all)).unwrap());
    let taken: HashSet<String> = taken.iter().map(|&id| id.to_owned()).collect();
    let problems = check(&forest, target, &taken, &[], &|_| 0, now()).unwrap().into_iter();
    problems.filter_map(|p| Some((p.ids, p.reason?))).collect()
}

fn blocks(id: &str, on: &str) -> Value {
    json!([{"issue_id": id, "depends_on_id": on, "type": "blocks"}])
}

fn one(kind: Kind, ids: &[&str]) -> (Kind, Vec<String>) {
    (kind, ids.iter().map(|&i| i.to_owned()).collect())
}

#[test]
fn a_complete_task_and_an_empty_project_have_no_problems() {
    assert_eq!(found(vec![good("a", json!({}))], &Target::Project), []);
    assert_eq!(found(vec![], &Target::Project), []);
}

#[test]
fn every_missing_thing_is_named_once_with_all_its_tasks() {
    let bare = json!({"description": "", "labels": [], "parent": ""});
    let seven = format!("{}## Where to look\n- `a.rs`\n", "- [ ] x\n".repeat(7));
    let tasks = vec![
        good("t-10", bare.clone()),
        good("t-2", bare),
        good("big", json!({"description": seven})),
        good("six", json!({"description": format!("{}## Where to look\n", "- [ ] x\n".repeat(6))})),
        // Критерии в своём поле bd — тоже критерии.
        good("field", json!({"description": "## Where to look\n", "acceptance_criteria": "видно"})),
    ];
    let problems = found(tasks, &Target::Project);
    assert_eq!(
        problems,
        [
            one(Kind::NoCriteria, &["t-2", "t-10"]),
            one(Kind::NoComplexity, &["t-2", "t-10"]),
            one(Kind::TooManyCriteria, &["big"]),
            one(Kind::NoWhere, &["t-2", "t-10"]),
            one(Kind::NoEpic, &["t-2", "t-10"]),
        ]
    );
    let errors: Vec<Kind> = problems.iter().map(|p| p.0).filter(|k| k.error()).collect();
    assert_eq!(errors, [Kind::NoCriteria]);
}

#[test]
fn a_human_task_needs_neither_criteria_nor_complexity() {
    let human = good("a", json!({"labels": ["ready-for-human"], "description": "## Where to look\n"}));
    assert_eq!(found(vec![human], &Target::Project), []);
}

#[test]
fn deferred_and_started_tasks_are_checked_and_closed_ones_are_not() {
    let bare = |id: &str, status: &str| good(id, json!({"status": status, "labels": []}));
    let tasks = vec![bare("a", "deferred"), bare("b", "in_progress"), bare("c", "closed")];
    for target in [Target::Project, Target::Epic("e".into())] {
        assert_eq!(found(tasks.clone(), &target), [one(Kind::NoComplexity, &["a", "b"])], "{target:?}");
    }
}

#[test]
fn only_the_target_is_checked() {
    let bare = |id: &str, group: &str| good(id, json!({"labels": [format!("group:{group}")]}));
    let tasks = vec![bare("a", "rel"), bare("b", "other")];
    assert_eq!(found(tasks, &Target::Group("rel".into())), [one(Kind::NoComplexity, &["a"])]);
    let forest = Forest::new(Vec::new());
    assert!(check(&forest, &Target::Group("rel".into()), &HashSet::new(), &[], &|_| 0, now()).is_none());
}

#[test]
fn a_circle_of_dependencies_names_its_tasks_in_waiting_order() {
    let tasks = vec![
        good("a", json!({"dependencies": blocks("a", "c")})),
        good("b", json!({"dependencies": blocks("b", "a")})),
        good("c", json!({"dependencies": blocks("c", "b")})),
        good("d", json!({"dependencies": blocks("d", "a")})),
    ];
    assert_eq!(found(tasks, &Target::Project), [one(Kind::Cycle, &["a", "c", "b"])]);
}

#[test]
fn a_circle_is_broken_by_a_closed_task_and_ignored_outside_the_target() {
    let tasks = vec![
        good("a", json!({"dependencies": blocks("a", "b")})),
        good("b", json!({"status": "closed", "dependencies": blocks("b", "a")})),
        good("c", json!({"parent": "", "dependencies": blocks("c", "d")})),
        good("d", json!({"parent": "", "dependencies": blocks("d", "c")})),
    ];
    assert_eq!(found(tasks, &Target::Epic("e".into())), []);
}

#[test]
fn a_circle_of_epics_is_found_from_their_tasks() {
    let epic = |id: &str, on: &str| json!({"id": id, "title": id, "status": "open", "issue_type": "epic", "dependencies": blocks(id, on)});
    let tasks = vec![epic("x", "y"), epic("y", "x"), good("a", json!({"parent": "x"}))];
    assert_eq!(found(tasks, &Target::Epic("x".into())), [one(Kind::Cycle, &["x", "y"])]);
}

/// Очередь по эпику берёт то, что лежит в нём прямо, и задачу с подзадачами тоже.
#[test]
fn a_task_with_subtasks_is_checked_in_its_epic_and_group() {
    let bare = json!({"description": "## Where to look\n", "labels": ["group:rel"]});
    let tasks = vec![good("t", bare), good("t.1", json!({"parent": "t"}))];
    for target in [Target::Epic("e".into()), Target::Group("rel".into())] {
        let problems = found(tasks.clone(), &target);
        assert_eq!(problems, [one(Kind::NoCriteria, &["t"]), one(Kind::NoComplexity, &["t"])], "{target:?}");
    }
}

#[test]
fn criteria_of_both_places_count_towards_the_size() {
    let field = "- [ ] x\n".repeat(8);
    let task = good("a", json!({"description": "## Where to look\n", "acceptance_criteria": field}));
    assert_eq!(found(vec![task], &Target::Project), [one(Kind::TooManyCriteria, &["a"])]);
}

#[test]
fn pairs_that_merge_would_offer_are_a_warning_with_the_reason() {
    let tasks = vec![good("a", json!({})), good("b", json!({"dependencies": blocks("b", "a")}))];
    let pair = vec![(vec!["a".to_owned(), "b".to_owned()], Reason::Chain)];
    assert_eq!(too_fine(tasks.clone(), &Target::Project, &[]), pair);
    assert_eq!(too_fine(tasks.clone(), &Target::Epic("e".into()), &[]), pair);
    assert_eq!(found(tasks.clone(), &Target::Project), [one(Kind::TooFine, &["a", "b"])]);
    assert!(!Kind::TooFine.error());
    for taken in ["a", "b"] {
        assert_eq!(too_fine(tasks.clone(), &Target::Project, &[taken]), [], "{taken}");
    }
}

#[test]
fn a_pair_half_outside_the_target_is_not_named() {
    let group = json!({"labels": ["complexity:simple", "group:rel"]});
    let tasks = vec![good("a", group), good("b", json!({"dependencies": blocks("b", "a")}))];
    assert_eq!(too_fine(tasks, &Target::Group("rel".into()), &[]), []);
}

#[test]
fn a_file_the_project_does_not_have_is_a_warning_with_task_and_path() {
    let tracked: Vec<String> = ["src/a.rs", "README.md"].map(String::from).to_vec();
    let text = "## Where to look\n- `src/a.rs`: `Queue.step`, `gone`\n- `./src/gone.rs:12`, `src/gone.rs`, `a.rs`, `Queue.take`, `gone.md`\n\
        - `new:src/x.rs`: `step`, затем `src/x.rs`\n";
    let all = vec![
        json!({"id": "e", "title": "e", "status": "open", "issue_type": "epic"}),
        good("t", json!({"description": format!("- [ ] x\n{text}")})),
    ];
    let forest = Forest::new(serde_json::from_value(Value::Array(all)).unwrap());
    let problems = check(&forest, &Target::Project, &HashSet::new(), &tracked, &|_| 0, now()).unwrap();
    let got: Vec<_> = problems.iter().map(|p| (p.kind, p.ids.join(","), p.path.clone().unwrap())).collect();
    let missing = |path: &str| (Kind::NoFile, "t".to_owned(), path.to_owned());
    assert_eq!(got, [missing("gone.md"), missing("src/gone.rs")]);
    assert!(!Kind::NoFile.error());
}

#[test]
fn repeated_bugs_are_named_and_a_shared_file_is_not_too_fine() {
    let bug = |id: &str, more: Value| {
        let mut v = good(id, json!({"issue_type": "bug", "title": format!("Падает оплата {id}")}));
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        v
    };
    let done = json!({"status": "closed", "closed_at": "2026-12-20T00:00:00Z"});
    let tasks = vec![bug("a", json!({})), bug("b", json!({})), bug("c", done.clone())];
    assert_eq!(found(tasks, &Target::Project), [one(Kind::Repeated, &["a", "b", "c"])]);
    // Все закрыты: причина всё равно осталась. Чужой эпик о них не говорит.
    let closed: Vec<Value> = ["a", "b", "c"].map(|id| bug(id, done.clone())).into();
    assert_eq!(found(closed.clone(), &Target::Project), [one(Kind::Repeated, &["a", "b", "c"])]);
    let mut with_other = closed;
    with_other.push(json!({"id": "f", "title": "f", "status": "open", "issue_type": "epic"}));
    with_other.push(good("x", json!({"parent": "f", "description": "- [ ] x\n## Where to look\n- `b.rs`"})));
    assert_eq!(found(with_other, &Target::Epic("f".into())), []);
}

#[test]
fn a_rename_of_one_name_in_more_than_twenty_files_is_a_warning() {
    let spread = |name: &str| match name {
        "Issue" => 21,
        "Level" => 20,
        "src/a.rs" | "Queue.step" => 99,
        _ => 0,
    };
    let warned = |title: &str, text: &str| {
        let description = format!("{text}\n- [ ] x\n\n## Where to look\n- `src/a.rs`: `Issue`\n");
        let all = vec![
            json!({"id": "e", "title": "e", "status": "open", "issue_type": "epic"}),
            good("t", json!({"title": title, "description": description})),
        ];
        let forest = Forest::new(serde_json::from_value(Value::Array(all)).unwrap());
        let problems = check(&forest, &Target::Project, &HashSet::new(), &[], &spread, now()).unwrap();
        problems.into_iter().map(|p| (p.kind, p.ids, p.rename)).collect::<Vec<_>>()
    };
    let huge = [(Kind::HugeRename, vec!["t".to_owned()], Some(("Issue".to_owned(), 21)))];
    assert_eq!(warned("Переименовать `Issue` в `Task`", ""), huge);
    assert_eq!(warned("Типы", "Сменить тип: `Issue()` станет `Task`."), huge);
    assert_eq!(warned("Names", "Rename `Issue` to `Task`, then replace `Issue` in docs."), huge);
    assert!(!Kind::HugeRename.error());
    // Двадцать файлов — ещё одна задача.
    assert_eq!(warned("Переименовать `Level`", ""), []);
    // Имя без переделки, переделка без имени, путь и слово внутри имени — не переименование.
    assert_eq!(warned("Показать `Issue`", "Поле `Issue` видно."), []);
    assert_eq!(warned("Переименовать кнопку", "Where: `Queue.step`, `src/a.rs`, `replace_all`."), []);
    assert_eq!(warned("Флаг", "`replace` пишет в `Issue`."), []);
}

/// Задача с местом работы `files` в эпике `e`.
fn at(id: &str, files: &str) -> Value {
    good(id, json!({"description": format!("- [ ] x\n\n## Where to look\n{files}\n")}))
}

fn before_queue(tasks: Vec<Value>, taken: &[&str], tracked: &[&str]) -> Vec<Fix> {
    let mut all = vec![json!({"id": "e", "title": "e", "status": "open", "issue_type": "epic"})];
    all.extend(tasks);
    let forest = Forest::new(serde_json::from_value(Value::Array(all)).unwrap());
    let taken: HashSet<String> = taken.iter().map(|&id| id.to_owned()).collect();
    let tracked: Vec<String> = tracked.iter().map(|&f| f.to_owned()).collect();
    let moved = HashMap::from([("old.rs".to_owned(), "new.rs".to_owned())]);
    fixes(&forest, &taken, &tracked, &moved, now())
}

#[test]
fn before_the_queue_each_hindrance_has_one_fix() {
    let tasks = vec![
        good("bare", json!({"description": "## Where to look\n- Read: `a.rs`\n"})),
        at("one", "- Change: `b.rs`\n- Read: `a.rs`"),
        at("two", "- Change: `b.rs`"),
        at("three", "- Change: `b.rs`"),
        at("gone", "- `old.rs`, `lost.rs`, `new:later.rs`"),
    ];
    let id = |id: &str| id.to_owned();
    assert_eq!(
        before_queue(tasks, &[], &["a.rs", "b.rs", "new.rs"]),
        [
            Fix::Criteria { id: id("bare") },
            // Третья в том же файле пары уже не получает: после объединения проверка идёт заново.
            Fix::Merge { keep: id("one"), other: id("three"), path: id("b.rs") },
            Fix::Path { id: id("gone"), from: id("lost.rs"), to: None },
            Fix::Path { id: id("gone"), from: id("old.rs"), to: Some(id("new.rs")) },
        ]
    );
}

#[test]
fn what_the_queue_already_holds_is_not_offered() {
    let tasks = vec![good("bare", json!({"description": ""})), at("one", "- `b.rs`, `old.rs`"), at("two", "- `b.rs`")];
    assert_eq!(before_queue(tasks, &["bare", "one"], &["b.rs"]), []);
}

#[test]
fn a_lost_path_is_replaced_or_dropped_only_where_places_are_listed() {
    let text = "Было `old.rs`.\n\n## Where to look\n- Change: `old.rs:12`, `a.rs`\n- `lost.rs`\n- Read: `lost.rs`: `f`; `b.rs`\n";

    assert_eq!(
        repoint(text, "old.rs", Some("new.rs")),
        "Было `old.rs`.\n\n## Where to look\n- Change: `new.rs:12`, `a.rs`\n- `lost.rs`\n- Read: `lost.rs`: `f`; `b.rs`\n"
    );
    assert_eq!(
        repoint(text, "lost.rs", None),
        "Было `old.rs`.\n\n## Where to look\n- Change: `old.rs:12`, `a.rs`\n- Read: `b.rs`\n"
    );
}
