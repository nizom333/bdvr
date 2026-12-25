//! Порядок задач: кто готов, кто ждёт, что входит в цель.

use bdvr::forest::{self, Forest, Hold, Set, Stuck, Target, Why};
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

/// Застрявшие строкой: `ID причина [вне] <- ждущие`.
fn stuck(f: &Forest, target: &Target, handed: &[&str]) -> Vec<String> {
    let found = f.stuck(target, &|id| handed.contains(&id));
    let line = |s: &Stuck| {
        let outside = if s.outside { " вне" } else { "" };
        format!("{} {:?}{outside} <- {}", s.id, s.why, s.waiting.join(" "))
    };
    found.iter().map(line).collect()
}

#[test]
fn every_stuck_blocker_is_named_once_with_all_who_wait() {
    let rel = json!(["group:rel"]);
    let task = |id: &str, status: &str, on: &[&str]| {
        issue(id, status, 1, json!({"labels": rel, "dependencies": blocks(id, on)}))
    };
    let f = forest(json!([
        task("t-1", "deferred", &[]),
        issue(
            "t-2",
            "open",
            2,
            json!({"labels": ["group:rel", "ready-for-human"], "dependencies": blocks("t-2", &["t-1"])})
        ),
        task("t-3", "open", &["t-2"]),
        task("t-4", "open", &["t-1"]),
        task("t-5", "in_progress", &[]),
        task("t-6", "open", &["t-5", "t-7"]),
        issue("t-7", "open", 3, json!({})),
        task("t-8", "open", &["t-9"]),
        task("t-9", "open", &[]),
        task("t-10", "blocked", &[]),
        task("t-11", "open", &["t-10", "t-gone"]),
    ]));
    let rel = Target::Group("rel".into());
    assert_eq!(
        stuck(&f, &rel, &[]),
        [
            "t-1 Held(Deferred(None)) <- t-4 t-2 t-3",
            "t-2 Held(Human) <- t-3",
            "t-5 Held(Working) <- t-6",
            "t-7 Outside вне <- t-6",
            "t-10 Held(Status) <- t-11",
            "t-gone Missing <- t-11",
        ]
    );
    // Сданную работу очередь вольёт сама.
    assert!(stuck(&f, &rel, &["t-5"]).iter().all(|l| !l.starts_with("t-5 ")));
}

#[test]
fn stuck_is_found_through_parents_and_containers() {
    let f = forest(json!([
        issue("e", "open", 1, json!({"issue_type": "epic", "dependencies": blocks("e", &["other"])})),
        issue("e.1", "open", 2, json!({"parent": "e", "dependencies": blocks("e.1", &["x"])})),
        issue("e.2", "open", 3, json!({"parent": "e", "dependencies": blocks("e.2", &["d"])})),
        issue("x", "open", 4, json!({"issue_type": "epic"})),
        issue("x.1", "deferred", 5, json!({"parent": "x"})),
        issue("x.2", "open", 6, json!({"parent": "x"})),
        issue("d", "closed", 7, json!({})),
        issue("other", "open", 8, json!({"dependencies": blocks("other", &["root"])})),
        issue("root", "deferred", 9, json!({})),
    ]));
    let e = Target::Epic("e".into());
    assert_eq!(
        stuck(&f, &e, &[]),
        [
            "other Outside вне <- e.1 e.2",
            "root Held(Deferred(None)) вне <- e.1 e.2",
            "x.1 Held(Deferred(None)) вне <- e.1",
            "x.2 Outside вне <- e.1",
        ]
    );
    // Во всём проекте «вне запуска» не бывает, а отложенная ждущая не называется.
    assert_eq!(
        stuck(&f, &Target::Project, &[]),
        ["root Held(Deferred(None)) <- e.1 e.2 other", "x.1 Held(Deferred(None)) <- e.1"]
    );
}

#[test]
fn a_long_list_of_waiting_tasks_is_cut_and_counted() {
    let waiting = (1..=8).map(|n| format!("t-{n}")).collect();
    let s = Stuck { id: "t-0".into(), why: Why::Held(Hold::Human), outside: true, awaited: false, waiting };
    assert_eq!(
        bdvr::words::run_stuck(&s, &Target::Group("rel".into()), &[]),
        "t-0 застряла: её делает человек; ждут: t-1, t-2, t-3, t-4, t-5 и ещё 3. Двинуть: сделайте сами и bd close t-0"
    );
}

#[test]
fn a_blocker_the_target_waits_for_is_never_offered_to_be_moved_inside_it() {
    let said = |v: Value, epic: &str| -> Vec<String> {
        let target = Target::Epic(epic.into());
        let found = forest(v).stuck(&target, &|_| false);
        found.iter().map(|s| bdvr::words::run_stuck(s, &target, &[])).collect()
    };
    // Эпик ждёт сам, через чужую задачу и через чужой эпик.
    let lines = said(
        json!([
            issue("e", "open", 1, json!({"issue_type": "epic", "dependencies": blocks("e", &["other", "x"])})),
            issue("e.1", "open", 2, json!({"parent": "e"})),
            issue("other", "open", 3, json!({"dependencies": blocks("other", &["far"])})),
            issue("far", "deferred", 4, json!({})),
            issue("x", "open", 5, json!({"issue_type": "epic"})),
            issue("x.1", "open", 6, json!({"parent": "x"})),
        ]),
        "e",
    );
    assert_eq!(
        lines,
        [
            "far застряла: отложена, не входит в запуск; ждут: e.1. Двинуть: bd undefer far, затем сделайте отдельно, не перенося в e (e ждёт эту задачу): bdvr run far",
            "other застряла: не входит в запуск; ждут: e.1. Двинуть: сделайте отдельно, не перенося в e (e ждёт эту задачу): bdvr run other",
            "x.1 застряла: не входит в запуск; ждут: e.1. Двинуть: сделайте отдельно, не перенося в e (e ждёт эту задачу): bdvr run x.1",
        ]
    );
    // Одна задача вместо эпика: с подзадачей она выпала бы из своего же запуска.
    let lines = said(
        json!([
            issue("shop-12", "open", 1, json!({"dependencies": blocks("shop-12", &["shop-7"])})),
            issue("shop-7", "open", 2, json!({})),
        ]),
        "shop-12",
    );
    assert_eq!(
        lines,
        [
            "shop-7 застряла: не входит в запуск; ждут: shop-12. Двинуть: сделайте отдельно, не перенося в shop-12 (shop-12 ждёт эту задачу): bdvr run shop-7"
        ]
    );
    // Блокер, которого ждёт только задача внутри, переносить можно.
    let lines = said(
        json!([
            issue("e", "open", 1, json!({"issue_type": "epic"})),
            issue("e.1", "open", 2, json!({"parent": "e", "dependencies": blocks("e.1", &["other"])})),
            issue("other", "open", 3, json!({})),
        ]),
        "e",
    );
    assert_eq!(lines, ["other застряла: не входит в запуск; ждут: e.1. Двинуть: bd update other --parent e"]);
}

#[test]
fn a_task_with_subtasks_the_queue_takes_itself_is_judged_as_a_task() {
    let tasks = |status: &str, child: &str, labels: Value| {
        forest(json!([
            issue("e", "open", 1, json!({"issue_type": "epic"})),
            issue("e.1", status, 2, json!({"parent": "e", "labels": labels})),
            issue("e.1.1", child, 3, json!({"parent": "e.1"})),
            issue(
                "e.2",
                "open",
                4,
                json!({"parent": "e", "labels": ["group:g"], "dependencies": blocks("e.2", &["e.1"])})
            ),
        ]))
    };
    for target in [Target::Epic("e".into()), Target::Group("g".into())] {
        let found = |status, child, more: &str| {
            let labels = json!(["group:g", more]);
            stuck(&tasks(status, child, labels), &target, &[])
        };
        assert_eq!(found("open", "open", ""), [""; 0], "{target:?}");
        assert_eq!(found("open", "closed", ""), [""; 0], "{target:?}");
        assert_eq!(found("open", "closed", "ready-for-human"), ["e.1 Held(Human) <- e.2"], "{target:?}");
        assert_eq!(found("in_progress", "open", ""), ["e.1 Held(Working) <- e.2"], "{target:?}");
    }
}

#[test]
fn a_task_with_subtasks_inside_a_nested_epic_is_found_as_work() {
    let nested = |status: &str, labels: Value| {
        forest(json!([
            issue("e", "open", 1, json!({"issue_type": "epic"})),
            issue("s", "open", 2, json!({"issue_type": "epic", "parent": "e"})),
            issue("s.1", status, 3, json!({"parent": "s", "labels": labels})),
            issue("s.1.1", "closed", 4, json!({"parent": "s.1"})),
            issue("e.2", "open", 5, json!({"parent": "e", "dependencies": blocks("e.2", &["s"])})),
        ]))
    };
    let e = Target::Epic("e".into());
    // Очередь берёт s.1 сама, поэтому ждущая s не «застряла, всё закрыто»: сделать надо s.1.
    assert_eq!(stuck(&nested("open", json!([])), &e, &[]), [""; 0]);
    assert_eq!(stuck(&nested("open", json!(["ready-for-human"])), &e, &[]), ["s.1 Held(Human) <- e.2"]);
}

#[test]
fn a_stuck_task_inside_an_open_nested_epic_is_named_under_the_project() {
    // Целиком проект: s.1 не входит в набор (у неё есть закрытая подзадача), но открыта и держит s.
    let nested = |status: &str, labels: Value| {
        forest(json!([
            issue("s", "open", 1, json!({"issue_type": "epic"})),
            issue("s.1", status, 2, json!({"parent": "s", "labels": labels})),
            issue("s.1.1", "closed", 3, json!({"parent": "s.1"})),
            issue("t", "open", 4, json!({"dependencies": blocks("t", &["s"])})),
        ]))
    };
    // Внутри s.1 всё закрыто: назвать надо её, а не s. Причины и команды — в таблице ниже.
    assert_eq!(stuck(&nested("open", json!([])), &Target::Project, &[]), ["s.1 Subtasks(Some(\"s\")) <- t"]);
}

#[test]
fn what_is_said_about_a_container_with_nothing_open_inside() {
    // Контейнер `c` ждёт задача t; `parent` — тип того, в чём он лежит.
    let case = |kind: &str, status: &str, labels: Value, parent: Option<&str>, child: &str| {
        let mut list = vec![
            issue("c", status, 2, json!({"issue_type": kind, "labels": labels})),
            issue("c.1", child, 3, json!({"parent": "c"})),
            issue("t", "open", 4, json!({"dependencies": blocks("t", &["c"])})),
        ];
        if let Some(parent) = parent {
            list.push(issue("p", "open", 1, json!({"issue_type": parent})));
            list[0]["parent"] = json!("p");
        }
        forest(Value::Array(list))
    };
    let said = |f: &Forest| {
        let found = f.stuck(&Target::Project, &|_| false);
        let c = found.iter().find(|s| s.id == "c");
        c.map(|s| bdvr::words::run_stuck(s, &Target::Project, &[]))
    };
    let closed = "внутри всё закрыто, а сама открыта; ждут: t. Двинуть: bd close c";
    let run = "задача с подзадачами, этот запуск её не берёт; ждут: t. \
               Двинуть: bdvr run --epic p (bd close c — только если её работа сделана)";
    let close = "задача с подзадачами, этот запуск её не берёт; ждут: t. \
                 Двинуть: bd close c, только если её работа сделана";
    let working = "в работе, а сданной работы нет; ждут: t. \
                   Двинуть: bd update c --status open (если над ней никто не работает)";
    let human = "её делает человек; ждут: t. Двинуть: сделайте сами и bd close c";
    let off = "отложена; ждут: t. Двинуть: bd undefer c";
    let (no, mark) = (json!([]), json!(["ready-for-human"]));
    let epic = Some("epic");
    let table = [
        ("epic", "open", &no, epic, "closed", Some(closed)),
        ("epic", "in_progress", &no, None, "closed", Some(closed)),
        ("epic", "blocked", &no, None, "closed", Some(closed)),
        ("task", "open", &no, epic, "closed", Some(run)),
        ("task", "open", &no, None, "closed", Some(close)),
        ("task", "open", &no, Some("task"), "closed", Some(close)),
        ("task", "in_progress", &no, epic, "closed", Some(working)),
        ("epic", "open", &mark, None, "closed", Some(human)),
        ("task", "open", &mark, epic, "closed", Some(human)),
        ("epic", "deferred", &no, None, "closed", Some(off)),
        ("task", "deferred", &no, epic, "closed", Some(off)),
        ("epic", "open", &no, None, "open", None),
        ("task", "open", &no, epic, "open", None),
    ];
    for (kind, status, labels, parent, child, expected) in table {
        let f = case(kind, status, labels.clone(), parent, child);
        let row = format!("{kind} {status} {labels} в {parent:?}, внутри {child}");
        assert_eq!(said(&f), expected.map(|e| format!("c застряла: {e}")), "{row}");
        if expected == Some(run) {
            // Названная команда обязана брать задачу, а `--epic c` взяла бы только вложенное.
            let takes = |top: &str| f.set(&Target::Epic(top.into())).unwrap().0.iter().any(|r| r.id == "c" && r.ready);
            assert!(takes("p") && !takes("c"), "{row}");
        }
    }
}

#[test]
fn an_empty_container_in_progress_is_closed_not_reopened() {
    // Очередь не берёт контейнер ни в каком статусе: «bd update --status open» ничего не сдвинет.
    let f = forest(json!([
        issue("s", "in_progress", 1, json!({"issue_type": "epic"})),
        issue("s.1", "closed", 2, json!({"parent": "s"})),
        issue("t", "open", 3, json!({"dependencies": blocks("t", &["s"])})),
    ]));
    let found = f.stuck(&Target::Project, &|_| false);
    let said: Vec<String> = found.iter().map(|s| bdvr::words::run_stuck(s, &Target::Project, &[])).collect();
    assert_eq!(said, ["s застряла: внутри всё закрыто, а сама открыта; ждут: t. Двинуть: bd close s"]);
}

/// Что из раздела задача будет менять: по этому очередь разводит параллельные.
#[test]
fn a_change_list_is_not_lost_by_its_layout() {
    let changed = |lines: &str| {
        let all = forest::places(&format!("## Where to look\n{lines}"));
        all.into_iter().filter(|p| !p.read).map(|p| p.path).collect::<Vec<_>>()
    };
    for (lines, want) in [
        ("Change:\n- `src/a.rs`\n- `src/b.rs`\nRead:\n- `src/x.rs`", &["src/a.rs", "src/b.rs"][..]),
        ("Change:\n\n  - `src/a.rs`\n\nRead: `src/x.rs`", &["src/a.rs"]),
        ("- Change:\n- the parser: `src/a.rs`\n- Read: `src/x.rs`", &["src/a.rs"]),
        ("Change:\n\n1. `src/a.rs`\n2. `src/b.rs`", &["src/a.rs", "src/b.rs"]),
        ("Change:\n`src/a.rs`, `src/b.rs`", &["src/a.rs", "src/b.rs"]),
        ("- Change: `src/a.rs`\n\n  - `src/b.rs`\n- `src/c.rs`", &["src/a.rs", "src/b.rs", "src/c.rs"]),
        // Прежнее: соседний пункт словами и абзац после списка в «менять» не входят.
        ("- Change: `src/a.rs`\n- Example: `src/x.rs`", &["src/a.rs"]),
        ("Change:\n- `src/a.rs`\n\nСверьте с `src/x.rs`.", &["src/a.rs"]),
    ] {
        assert_eq!(changed(lines), want, "{lines}");
    }
}

/// Сомнение — в пользу «менять»: под меткой «Read:» соседний пункт списка читать не велит.
#[test]
fn a_read_label_does_not_take_its_neighbours() {
    let changed = |lines: &str| {
        let all = forest::places(&format!("## Where to look\n{lines}"));
        all.into_iter().filter(|p| !p.read).map(|p| p.path).collect::<Vec<_>>()
    };
    for (lines, want) in [
        ("- Read: `src/x.rs`\n- `src/a.rs`: `foo`", &["src/a.rs"][..]),
        ("- Read: `docs/`\n- Start with: `src/a.rs`", &["src/a.rs"]),
        ("- Read:\n- Start with: `src/a.rs`", &["src/a.rs"]),
        ("Read: `src/x.rs`\n`src/a.rs`", &["src/a.rs"]),
        ("- Read: `src/x.rs`\n\n- `src/a.rs`", &["src/a.rs"]),
        // Свой список под меткой остаётся «прочитать».
        ("Change:\n- `src/a.rs`\nRead:\n- `src/x.rs`\n- `src/y.rs`", &["src/a.rs"]),
        ("Read:\n\n1. `src/x.rs`\n2. `src/y.rs`", &[]),
        ("Read:\n`src/x.rs`, `src/y.rs`", &[]),
        ("- Read: `src/x.rs`\n  - `src/y.rs`\n  `src/z.rs`", &[]),
        ("- Read:\n  - the parser: `src/x.rs`", &[]),
        ("Read:\n- `src/x.rs`\n\n- `src/a.rs`", &["src/a.rs"]),
        ("Read: `docs/`\n- Start with: `src/a.rs`", &["src/a.rs"]),
        ("Read:\n- `new:src/a.rs`", &["src/a.rs"]),
    ] {
        assert_eq!(changed(lines), want, "{lines}");
    }
}
