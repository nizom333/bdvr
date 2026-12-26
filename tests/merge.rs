//! Какие задачи объединять и что при этом меняется. Без запуска bd.

use std::collections::HashSet;

use bdvr::forest::Forest;
use bdvr::merge::{Plan, Reason, plan, suggest};
use serde_json::{Value, json};

fn task(id: &str, title: &str, more: Value) -> Value {
    let mut v = json!({"id": id, "title": title, "status": "open", "issue_type": "task", "parent": "e",
        "priority": 2, "created_at": "2026-12-22T00:00:00Z"});
    v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    v
}

fn forest(tasks: Vec<Value>) -> Forest {
    Forest::new(serde_json::from_value(Value::Array(tasks)).unwrap())
}

fn waits(id: &str, on: &[&str]) -> Value {
    Value::Array(on.iter().map(|on| json!({"issue_id": id, "depends_on_id": on, "type": "blocks"})).collect())
}

fn pairs(tasks: Vec<Value>, taken: &[&str]) -> Vec<(String, String)> {
    let taken = taken.iter().map(|&s| s.to_owned()).collect();
    suggest(&forest(tasks), &taken).into_iter().map(|p| (p.keep, p.other)).collect()
}

fn chain(more: Value) -> Vec<Value> {
    let mut b = json!({"dependencies": waits("b", &["a"])});
    b.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    vec![task("a", "Схема", json!({})), task("b", "Экран", b)]
}

fn ab() -> Vec<(String, String)> {
    vec![("a".into(), "b".into())]
}

#[test]
fn a_task_waiting_for_one_task_of_the_same_epic_is_a_pair() {
    let found = suggest(&forest(chain(json!({}))), &HashSet::new());
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].keep.as_str(), found[0].other.as_str(), &found[0].reason), ("a", "b", &Reason::Chain));
    assert_eq!(pairs(chain(json!({"parent": "f"})), &[]), [], "другой эпик");
    let mut two = chain(json!({"dependencies": waits("b", &["a", "c"])}));
    two.push(task("c", "Права", json!({})));
    assert_eq!(pairs(two, &[]), [], "ждёт двоих");
    // Закрытый блокер уже не считается.
    let mut done = chain(json!({"dependencies": waits("b", &["a", "c"])}));
    done.push(task("c", "Права", json!({"status": "closed"})));
    assert_eq!(pairs(done, &[]), ab());
    assert_eq!(pairs(vec![], &[]), []);
}

#[test]
fn similar_titles_make_a_pair_led_by_the_more_urgent_task() {
    let tasks = vec![
        task("a", "Сброс пароля по почте", json!({})),
        task("b", "Письмо: сброс пароля", json!({"priority": 1})),
        task("c", "Сброс счётчика", json!({})),
    ];
    let found = suggest(&forest(tasks), &HashSet::new());
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!((found[0].keep.as_str(), found[0].other.as_str()), ("b", "a"));
    assert!(matches!(&found[0].reason, Reason::Similar(words) if words.len() == 2), "{found:?}");
}

#[test]
fn hard_big_taken_and_started_tasks_are_not_offered() {
    assert_eq!(pairs(chain(json!({"labels": ["complexity:hard"]})), &[]), []);
    assert_eq!(pairs(chain(json!({"status": "in_progress"})), &[]), []);
    assert_eq!(pairs(chain(json!({"labels": ["ready-for-human"]})), &[]), []);
    assert_eq!(pairs(chain(json!({})), &["a"]), []);
    assert_eq!(pairs(chain(json!({})), &["b"]), []);
    let lines = |n: usize| "- [ ] x\n".repeat(n);
    let mut six = chain(json!({"description": lines(3)}));
    six[0]["description"] = lines(3).into();
    assert_eq!(pairs(six.clone(), &[]), ab());
    six[0]["acceptance_criteria"] = lines(1).into();
    assert_eq!(pairs(six, &[]), [], "семь на двоих");
}

fn merge(tasks: Vec<Value>, keep: &str, others: &[&str]) -> Result<Plan, String> {
    let others: Vec<String> = others.iter().map(|&s| s.to_owned()).collect();
    plan(&forest(tasks), keep, &others, &HashSet::new()).map_err(|e| e.to_string())
}

fn edges(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter().map(|&(a, b)| (a.to_owned(), b.to_owned())).collect()
}

#[test]
fn text_criteria_labels_and_waiting_tasks_move_to_the_main_task() {
    let tasks = vec![
        task("a", "Главная", json!({"description": "Первое", "labels": ["complexity:simple", "group:rel"]})),
        task(
            "b",
            "Вторая",
            json!({"description": "## Where to look\n`b.rs`", "acceptance_criteria": "- [ ] видно", "priority": 1,
                "labels": ["complexity:medium", "risk:high"], "dependencies": waits("b", &["a", "x"])}),
        ),
        task("c", "Ждала вторую", json!({"dependencies": waits("c", &["b"])})),
        task("x", "Нужна второй", json!({})),
    ];
    let p = merge(tasks, "a", &["b"]).unwrap();
    assert_eq!(
        p.description,
        "Первое\n\n## Из задачи b: Вторая\n\n### Where to look\n`b.rs`\n\n### Acceptance criteria\n\n- [ ] видно\n"
    );
    assert_eq!(p.priority, Some(1));
    assert_eq!(p.add_labels, ["complexity:medium", "risk:high"]);
    assert_eq!(p.remove_labels, ["complexity:simple"]);
    assert_eq!(p.add_blocks, edges(&[("a", "x"), ("c", "a")]));
    assert_eq!(p.remove_blocks, edges(&[("b", "a"), ("b", "x"), ("c", "b")]));
    assert_eq!(p.close, ["b"]);
}

#[test]
fn a_repeated_merge_does_not_write_the_text_twice() {
    let main = json!({"description": "Первое\n\n## Из задачи b: Вторая\n\nтекст"});
    let tasks = |status: &str| {
        vec![
            task("a", "Главная", main.clone()),
            task("b", "Вторая", json!({"description": "текст", "status": status})),
            task("c", "Третья", json!({"description": "ещё"})),
        ]
    };
    let p = merge(tasks("closed"), "a", &["b", "c"]).unwrap();
    assert_eq!(p.close, ["c"]);
    assert_eq!(p.sources, ["b", "c"]);
    assert_eq!(p.description.matches("## Из задачи b:").count(), 1);
    let p = merge(tasks("open"), "a", &["b"]).unwrap();
    assert_eq!((p.close, p.added), (vec!["b".to_owned()], String::new()));
}

/// Главная скрыта от очереди на время записи и возвращается, только если была открыта.
#[test]
fn the_main_task_is_held_and_returns_only_if_it_was_open() {
    let tasks = |status: &str, labels: &[&str]| {
        vec![
            task("a", "А", json!({"status": status, "labels": labels})),
            task("b", "Б", json!({"status": "deferred"})),
            task("c", "В", json!({})),
        ]
    };
    let marks = |p: &Plan| (p.hold, p.marks.join(" "));
    assert_eq!(marks(&merge(tasks("open", &[]), "a", &["b"]).unwrap()), (true, "merging:b".into()));
    assert_eq!(marks(&merge(tasks("deferred", &[]), "a", &["b"]).unwrap()), (false, String::new()), "отложил человек");
    let half = || tasks("deferred", &["merging:b"]);
    assert_eq!(marks(&merge(half(), "a", &["b"]).unwrap()), (false, "merging:b".into()), "повтор");
    assert_eq!(marks(&merge(half(), "a", &["b", "c"]).unwrap()), (true, "merging:b merging:c".into()));

    // Другая команда вернула бы главную без работы b.
    for (keep, others) in [("a", ["c"]), ("c", ["a"]), ("b", ["a"])] {
        let said = merge(half(), keep, &others).unwrap_err();
        assert!(said.contains("bdvr merge a b"), "{keep} {others:?}: {said}");
    }
    // Влитую уже закрыли, сбой был на последнем шаге.
    let mut last = half();
    last[0]["description"] = "## Из задачи b: Б".into();
    last[1]["status"] = "closed".into();
    let p = merge(last, "a", &["b"]).unwrap();
    assert_eq!((marks(&p), p.close.len()), ((false, "merging:b".into()), 0));
}

#[test]
fn a_merge_that_would_break_the_tasks_is_refused() {
    let tasks = || {
        vec![
            task("a", "А", json!({})),
            task("b", "Б", json!({"dependencies": waits("b", &["x"])})),
            task("x", "Х", json!({"dependencies": waits("x", &["a"])})),
            task("shut", "З", json!({"status": "closed"})),
            task("busy", "Р", json!({"status": "in_progress"})),
            task("e", "Э", json!({"issue_type": "epic", "parent": ""})),
            task("top", "С подзадачей", json!({})),
            task("top.1", "Подзадача", json!({"parent": "top"})),
        ]
    };
    for (keep, others, why) in [
        ("a", &[][..], "назовите"),
        ("a", &["a"][..], "дважды"),
        ("a", &["x", "x"][..], "дважды"),
        ("a", &["nope"][..], "нет задачи nope"),
        ("a", &["shut"][..], "закрыта"),
        ("shut", &["a"][..], "закрыта"),
        ("a", &["busy"][..], "в работе"),
        ("busy", &["a"][..], "в работе"),
        ("a", &["e"][..], "эпик"),
        ("a", &["top"][..], "подзадачи"),
        ("a", &["b"][..], "сама себя"),
    ] {
        let said = merge(tasks(), keep, others).unwrap_err();
        assert!(said.contains(why), "{keep} {others:?}: {said}");
    }
}

#[test]
fn files_of_every_where_to_look_stay_seen_after_a_merge() {
    let tasks = vec![
        task("a", "А", json!({"description": "## Where to look\n`a.rs`\n## Trap\n`no.rs`"})),
        task("b", "Б", json!({"description": "## Where to look\n`b.rs`"})),
    ];
    let p = merge(tasks, "a", &["b"]).unwrap();
    assert_eq!(bdvr::forest::named(&p.description), ["a.rs", "b.rs"]);
}

/// Задачу с подзадачами очередь не берёт и после их закрытия: влитая работа пропала бы.
#[test]
fn a_main_task_with_subtasks_takes_nothing_in() {
    for status in ["open", "closed"] {
        let tasks = vec![
            task("top", "Выгрузка отчёта в файл", json!({})),
            task("top.1", "Шаг", json!({"parent": "top", "status": status})),
            task("b", "Выгрузка отчёта в почту", json!({"priority": 3})),
        ];
        let refused = merge(tasks.clone(), "top", &["b"]).unwrap_err();
        assert!(refused.contains("top: у неё есть подзадачи"), "{refused}");
        assert_eq!(pairs(tasks, &[]), [], "{status}");
    }
}

fn bug(id: &str, title: &str, file: &str, more: Value) -> Value {
    let mut v = json!({"issue_type": "bug", "description": format!("## Where to look\n- `{file}`\n")});
    v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    task(id, title, v)
}

#[test]
fn open_bugs_naming_one_file_are_a_pair() {
    let found = |tasks| suggest(&forest(tasks), &HashSet::new());
    let two = found(vec![
        bug("a", "Оплата падает", "src/pay.rs", json!({})),
        bug("b", "Корзина пустеет", "src/pay.rs:12", json!({})),
        bug("c", "Письмо не уходит", "src/mail.rs", json!({})),
    ]);
    assert_eq!(two.len(), 1);
    assert_eq!((two[0].keep.as_str(), two[0].other.as_str()), ("a", "b"));
    assert_eq!(two[0].reason, Reason::SharedFile("src/pay.rs".into()));
    // Похожие названия причину не подменяют.
    let alike = found(vec![
        bug("a", "Сброс пароля падает", "src/pay.rs", json!({})),
        bug("b", "Сброс пароля молчит", "src/pay.rs", json!({})),
    ]);
    assert_eq!(alike.iter().map(|p| &p.reason).collect::<Vec<_>>(), [&Reason::SharedFile("src/pay.rs".into())]);
    // Только баги и только открытые.
    let other = found(vec![
        bug("a", "Оплата падает", "src/pay.rs", json!({})),
        bug("b", "Корзина пустеет", "src/pay.rs", json!({"issue_type": "task"})),
        bug("c", "Письмо не уходит", "src/pay.rs", json!({"status": "closed"})),
    ]);
    assert_eq!(other, []);
}

#[test]
fn a_merged_task_stays_urgent() {
    let tasks = vec![task("a", "Схема", json!({})), task("b", "Экран", json!({"labels": ["urgent"]}))];
    let merged = plan(&forest(tasks), "a", &["b".to_owned()], &HashSet::new()).unwrap();
    assert_eq!(merged.add_labels, ["urgent"]);
}

#[test]
fn a_task_that_stops_before_the_merge_leaves_its_stop_to_the_main_task() {
    let p = merge(
        vec![task("a", "Главная", json!({})), task("b", "Влитая", json!({"labels": ["stop:merge", "mode:steps"]}))],
        "a",
        &["b"],
    )
    .unwrap();
    assert_eq!(p.add_labels, ["mode:steps", "stop:merge"]);
}
