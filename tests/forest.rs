//! Порядок задач: кто готов, кто ждёт, что входит в цель.

use bdvr::forest::{Forest, Set, Target};
use serde_json::{Value, json};

fn forest(v: Value) -> Forest {
    Forest::new(serde_json::from_value(v).unwrap())
}

fn issue(id: &str, status: &str, hour: u8, more: Value) -> Value {
    let mut v = json!({"id": id, "title": id, "status": status, "issue_type": "task", "created_at": format!("2026-11-27T{hour:02}:00:00Z")});
    v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    v
}

fn blocks(id: &str, on: &[&str]) -> Value {
    json!(on.iter().map(|o| json!({"issue_id": id, "depends_on_id": o, "type": "blocks"})).collect::<Vec<_>>())
}

fn ids(s: &Set) -> Vec<&str> {
    s.0.iter().map(|r| r.id.as_str()).collect()
}

fn ready(s: &Set) -> Vec<&str> {
    s.0.iter().filter(|r| r.ready).map(|r| r.id.as_str()).collect()
}

#[test]
fn task_follows_the_blocker_that_ends_last() {
    let f = forest(json!([
        issue("a", "open", 1, json!({})),
        issue("b", "open", 2, json!({"dependencies": blocks("b", &["a"])})),
        issue("c", "open", 3, json!({"dependencies": blocks("c", &["a", "b"])})),
        issue("d", "open", 0, json!({"priority": 1})),
    ]));
    let set = f.set(&Target::Project).unwrap();
    assert_eq!(ids(&set), ["a", "b", "c", "d"], "приоритет 0 раньше 1, c — после b");
    assert_eq!(ready(&set), ["a", "d"]);
}

#[test]
fn unknown_blocker_is_open_and_closed_one_is_not() {
    let f = forest(json!([
        issue("a", "open", 1, json!({"dependencies": blocks("a", &["gone"])})),
        issue("b", "closed", 2, json!({})),
        issue("c", "open", 3, json!({"dependencies": blocks("c", &["b"])})),
    ]));
    assert_eq!(ready(&f.set(&Target::Project).unwrap()), ["c"]);
}

#[test]
fn epic_gives_its_nested_tasks_and_holds_them_when_it_waits() {
    let f = forest(json!([
        issue("e", "open", 1, json!({"issue_type": "epic"})),
        issue("e.1", "open", 2, json!({"issue_type": "epic", "parent": "e"})),
        issue("e.1.1", "open", 3, json!({"parent": "e.1"})),
        issue("e.2", "open", 4, json!({"issue_type": "epic", "parent": "e", "dependencies": blocks("e.2", &["e.1"])})),
        issue("e.2.1", "open", 5, json!({"parent": "e.2"})),
        issue("e.x", "open", 6, json!({"issue_type": "event", "parent": "e"})),
    ]));
    let set = f.set(&Target::Epic("e".into())).unwrap();
    assert_eq!(ids(&set), ["e.1.1", "e.2.1"]);
    assert_eq!(ready(&set), ["e.1.1"], "e.2.1 ждёт вместе со своим эпиком");
    assert!(f.within("e.1.1", "e") && !f.within("e", "e.1.1"));
}

#[test]
fn deferred_tasks_are_not_part_of_the_work() {
    let f = forest(json!([
        issue("e", "deferred", 1, json!({"issue_type": "epic"})),
        issue("e.1", "open", 2, json!({"parent": "e"})),
        issue("b", "open", 3, json!({})),
    ]));
    assert_eq!(ids(&f.set(&Target::Project).unwrap()), ["b"]);
}

#[test]
fn circles_do_not_hang_and_lose_nothing() {
    let f = forest(json!([
        issue("a", "open", 1, json!({"parent": "b", "dependencies": blocks("a", &["b"])})),
        issue("b", "open", 2, json!({"parent": "a", "dependencies": blocks("b", &["a"])})),
        issue("c", "open", 3, json!({"labels": ["group:g"], "dependencies": blocks("c", &["d"])})),
        issue("d", "open", 4, json!({"labels": ["group:g"], "dependencies": blocks("d", &["c"])})),
    ]));
    let mut got = ids(&f.set(&Target::Group("g".into())).unwrap()).join(" ");
    assert!(got == "c d" || got == "d c", "{got}");
    got = ids(&f.set(&Target::Epic("a".into())).unwrap()).join(" ");
    assert_eq!(got, "b");
}

#[test]
fn reads_nulls_and_unknown_status() {
    let f = forest(json!([
        issue("shop-1", "review", 1, json!({"labels": null, "dependencies": null, "parent": null, "new_field": 1})),
        issue("shop-12", "open", 2, json!({})),
    ]));
    assert_eq!(ready(&f.set(&Target::Project).unwrap()), ["shop-12"]);
    assert_eq!(f.resolve("12"), Some("shop-12"));
    assert_eq!(f.resolve("2"), None);
    assert!(f.set(&Target::Group("nope".into())).is_none());
}

#[test]
fn an_urgent_task_is_first_among_ready_and_does_not_jump_its_blockers() {
    let urgent = json!({"labels": ["urgent"], "priority": 0});
    let mut fixed = urgent.clone();
    fixed["dependencies"] = blocks("late", &["done"]);
    let mut stuck = urgent.clone();
    stuck["dependencies"] = blocks("stuck", &["a"]);
    let f = forest(json!([
        issue("a", "open", 1, json!({"priority": 0})),
        issue("busy", "in_progress", 2, urgent.clone()),
        issue("done", "closed", 3, json!({"priority": 3})),
        issue("late", "open", 9, fixed),
        issue("stuck", "open", 4, stuck),
        issue("new", "open", 8, urgent),
    ]));
    let set = f.set(&Target::Project).unwrap();
    assert_eq!(ready(&set), ["new", "late", "a"], "срочные раньше старого P0, между собой по дате");
    assert_eq!(set.next(), Some("new"));
    let order = ids(&set);
    let at = |id| order.iter().position(|x| *x == id).unwrap();
    assert!(at("stuck") > at("a"), "ждущая не обгоняет блокер: {order:?}");
}
