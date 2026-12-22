//! Готовы ли задачи к очереди: чего в них не хватает.

use bdvr::check::{Kind, Problem, check};
use bdvr::forest::{Forest, Target};
use serde_json::{Value, json};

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
    check(&forest, target).unwrap().into_iter().map(|Problem { kind, ids }| (kind, ids)).collect()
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
    assert!(check(&forest, &Target::Group("rel".into())).is_none());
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
