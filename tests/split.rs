//! Как делится большая задача. Без запуска bd.

use std::collections::HashSet;

use bdvr::accept;
use bdvr::forest::{Forest, Hold};
use bdvr::merge;
use bdvr::split::{self, Plan, plan};
use bdvr::store::{Id, New, Store};
use bdvr::tasks::{Door, Kind};
use serde_json::{Value, json};

const WHERE: &str = "## Where to look\n- `src/a.rs`\n";

fn task(id: &str, more: Value) -> Value {
    let mut v = json!({"id": id, "title": "Оплата", "status": "open", "issue_type": "task", "parent": "e",
        "priority": 2, "created_at": "2026-12-22T00:00:00Z"});
    v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    v
}

fn lines(from: usize, to: usize) -> String {
    (from..=to).map(|n| format!("- [ ] к{n}\n")).collect()
}

fn big(n: usize) -> Value {
    json!({"description": format!("Что сделать\n\n## Acceptance criteria\n{}\n{WHERE}", lines(1, n))})
}

fn waits(id: &str, on: &str) -> Value {
    json!([{"issue_id": id, "depends_on_id": on, "type": "blocks"}])
}

fn forest(tasks: Vec<Value>) -> Forest {
    Forest::new(serde_json::from_value(Value::Array(tasks)).unwrap())
}

fn split(tasks: Vec<Value>) -> Result<Plan, String> {
    plan(&forest(tasks), "a", &HashSet::new()).map_err(|e| e.to_string())
}

/// Номера критериев каждой части по порядку.
fn chunks(plan: &Plan) -> Vec<Vec<String>> {
    let texts = plan.parts.iter().map(|p| format!("{}\n{}", p.description, p.acceptance));
    texts.map(|t| t.lines().filter_map(|l| l.trim().strip_prefix("- [ ] ").map(str::to_owned)).collect()).collect()
}

fn named(list: &[&[usize]]) -> Vec<Vec<String>> {
    list.iter().map(|c| c.iter().map(|n| format!("к{n}")).collect()).collect()
}

#[test]
fn criteria_go_in_order_into_parts_of_at_most_six() {
    let plan = split(vec![task("a", big(13))]).unwrap();
    assert_eq!(chunks(&plan), named(&[&[1, 2, 3, 4, 5], &[6, 7, 8, 9], &[10, 11, 12, 13]]));
    for part in &plan.parts {
        assert!(part.description.starts_with("Что сделать\n") && part.description.ends_with(WHERE), "{part:?}");
    }
    assert_eq!(plan.parts[1].title, "Оплата (часть 2 из 3)");
}

#[test]
fn a_hard_task_is_split_from_four_criteria_into_parts_of_three() {
    let hard = |n| {
        let mut t = task("a", big(n));
        t["labels"] = json!(["complexity:hard", "group:rel"]);
        vec![t]
    };
    assert!(split(hard(3)).unwrap_err().contains("делить нечего"));
    let plan = split(hard(4)).unwrap();
    assert_eq!(chunks(&plan), named(&[&[1, 2], &[3, 4]]));
    assert_eq!(plan.labels, ["complexity:hard", "group:rel"]);
    assert!(split(vec![task("a", big(6))]).unwrap_err().contains("делить нечего"));
}

#[test]
fn criteria_of_the_field_are_split_too_and_keep_their_continuation() {
    let more = json!({"description": "## Acceptance criteria\n- [ ] к1\n  подробно о первом\n- [ ] к2\n- [ ] к3\n- [ ] к4\n",
        "acceptance_criteria": lines(5, 8)});
    let plan = split(vec![task("a", more)]).unwrap();
    assert_eq!(chunks(&plan), named(&[&[1, 2, 3, 4], &[5, 6, 7, 8]]));
    assert!(plan.parts[0].description.contains("подробно о первом"));
    assert!(!plan.parts[1].description.contains("подробно") && plan.parts[0].acceptance.is_empty(), "{plan:?}");
}

#[test]
fn those_who_waited_for_the_task_are_named() {
    let tasks = vec![
        task("a", big(7)),
        task("b", json!({"dependencies": waits("b", "a")})),
        task("c", json!({"status": "closed", "dependencies": waits("c", "a")})),
    ];
    assert_eq!(split(tasks).unwrap().waiters, ["b"]);
}

#[test]
fn a_task_that_cannot_be_split_is_refused_with_the_reason() {
    let with = |more: Value| {
        let mut t = task("a", big(7));
        t.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        vec![t]
    };
    for (tasks, why) in [
        (with(json!({"status": "closed"})), "закрыта"),
        (with(json!({"status": "in_progress"})), "уже в работе"),
        (with(json!({"issue_type": "epic"})), "это эпик"),
        (with(json!({"description": "Что сделать"})), "нет критериев"),
        (with(json!({"labels": ["merging:x"]})), "bdvr merge"),
    ] {
        let refused = split(tasks).unwrap_err();
        assert!(refused.contains(why), "{why}: {refused}");
    }
    let taken = HashSet::from(["a".to_owned()]);
    assert!(plan(&forest(with(json!({}))), "a", &taken).unwrap_err().to_string().contains("уже в работе"));
    let kid = vec![task("a", big(7)), task("a.1", json!({"parent": "a"}))];
    assert!(split(kid).unwrap_err().contains("подзадачи"));
    assert!(split(vec![]).unwrap_err().contains("нет задачи"));
}

/// Повтор после сбоя узнаёт заведённые части и не заводит их заново.
#[test]
fn a_broken_split_is_finished_without_a_second_copy_of_a_part() {
    let first = split(vec![task("a", big(13))]).unwrap();
    let mut original = task("a", big(13));
    original["status"] = json!("deferred");
    original["labels"] = json!([first.mark]);
    let mut second = task("a.2", json!({"dependencies": waits("a.2", "a")}));
    second["labels"] = json!([first.parts[1].label]);
    let again = split(vec![original.clone(), second]).unwrap();
    let ids: Vec<_> = again.parts.iter().map(|p| p.id.as_deref()).collect();
    assert_eq!(ids, [Some("a"), Some("a.2"), None]);
    assert!(again.waiters.is_empty(), "своя часть не из ждавших: {again:?}");

    let f = forest(vec![original.clone()]);
    assert_eq!(f.hold("a"), Some(Hold::Splitting("a".into())));
    let taken = HashSet::new();
    let merged = merge::plan(&forest(vec![original.clone(), task("z", json!({}))]), "z", &["a".into()], &taken);
    assert!(merged.unwrap_err().to_string().contains("bdvr split a"));

    original["description"] = big(14)["description"].clone();
    assert!(split(vec![original]).unwrap_err().contains("изменены"));
}

/// Возврат недоделанного: критерии, проверки и ждущие снова у исходной, и её можно поделить опять.
#[test]
fn a_broken_split_is_put_back_together() {
    let root = tempfile::tempdir().unwrap();
    let (home, project) = (root.path().join("home"), root.path().join("project"));
    std::fs::create_dir(&project).unwrap();
    let git = std::process::Command::new("git").args(["init", "-q"]).current_dir(&project).status();
    assert!(git.unwrap().success());
    let store = Store::create(&home.join(".config/bdvr"), &project, "shop", "Анна").unwrap();
    let text = lines(1, 13);
    let labels = ["group:rel".to_owned()];
    let new = |id, links| New {
        id: Id::Named(id),
        title: "Оплата",
        description: &text,
        labels: &labels,
        links,
        ..New::default()
    };
    store.add(&new("a", &[])).unwrap();
    store.add(&new("b", &[("blocks", "shop-a")])).unwrap();
    let (door, checks) = (Door::named(Kind::Own, &home, &project), root.path().join("accept"));
    let (script, limit) = ("test -e paid.txt\n", std::time::Duration::from_secs(60));
    accept::add(&checks, &project, "shop-a", Some("paid"), "оплата", script, &project, limit).unwrap();
    let forest = || Forest::new(door.list().unwrap());
    let fresh = || plan(&forest(), "shop-a", &HashSet::new()).unwrap();
    let held = |id: &str| accept::list(&checks, &project, id).unwrap().len();

    // Части заведены, `shop-b` уже ждёт последнюю, а на несуществующей всё встаёт.
    let mut broken = fresh();
    broken.waiters.push("shop-zzz".into());
    assert!(split::apply(&door, &checks, &project, &broken).is_err());
    let last = fresh().parts[2].id.clone().unwrap();
    assert!(forest().get("shop-b").unwrap().blockers().eq([last.as_str()]));
    // Проверки тоже успели уйти.
    accept::transfer(&checks, &project, "shop-a", &last).unwrap();
    accept::remove(&checks, &project, "shop-a", None).unwrap();
    assert_eq!(split::finished(&forest(), "shop-a"), None);

    split::undo(&door, &checks, &project, &forest(), "shop-a").unwrap();
    let now = forest();
    let a = now.get("shop-a").unwrap();
    assert_eq!((a.status, &a.labels[..], &a.description), (bdvr::model::Status::Open, &labels[..], &text));
    assert!(now.get("shop-b").unwrap().blockers().eq(["shop-a"]));
    assert_eq!((held("shop-a"), held(&last)), (1, 0));
    assert!(now.issues().filter(|p| !["shop-a", "shop-b"].contains(&p.id.as_str())).all(|p| p.closed()));
    // Повтор ничего не портит, а новое деление заводит новые части.
    split::undo(&door, &checks, &project, &now, "shop-a").unwrap();
    let ids = split::apply(&door, &checks, &project, &fresh()).unwrap();
    assert!(ids.len() == 3 && !ids.contains(&last), "{ids:?}");
    assert_eq!(split::finished(&forest(), "shop-a"), Some(ids));
}
