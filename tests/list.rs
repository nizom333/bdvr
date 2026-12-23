use std::collections::HashSet;

use bdvr::claude::Agent;
use bdvr::engine::{Job, Parked, Pause, Queue, Why, Words};
use bdvr::forest::{Forest, Target};
use bdvr::list::{self, Fold, Row};
use bdvr::model::Issue;
use jiff::Timestamp;
use serde_json::{Value, json};

/// Заведены по порядку номеров: при равном приоритете так же и выполняются.
fn task(id: &str, parent: &str, status: &str) -> Value {
    let n = id.rsplit(['.', '-']).next().and_then(|n| n.parse().ok()).unwrap_or(0);
    json!({"id": id, "title": format!("Задача {id}"), "parent": parent, "status": status, "priority": 2,
           "created_at": Timestamp::from_second(n).unwrap()})
}

fn epic(id: &str, parent: &str) -> Value {
    let mut x = task(id, parent, "open");
    x["issue_type"] = "epic".into();
    x["title"] = format!("Спека {id}").into();
    x
}

fn after(mut x: Value, blockers: &[&str]) -> Value {
    let id = x["id"].clone();
    let on = |b: &&str| json!({"issue_id": id, "depends_on_id": b, "type": "blocks"});
    x["dependencies"] = blockers.iter().map(on).collect();
    x
}

fn human(mut x: Value) -> Value {
    x["labels"] = json!(["ready-for-human"]);
    x
}

fn forest(all: Vec<Value>) -> Forest {
    Forest::new(serde_json::from_value::<Vec<Issue>>(Value::Array(all)).unwrap())
}

fn queue() -> Queue {
    Queue::new(Target::Project, Timestamp::UNIX_EPOCH)
}

fn job(issue: &str, session: Option<&str>) -> Job {
    let session = session.map(str::to_owned);
    Job { issue: issue.into(), session, since: Timestamp::UNIX_EPOCH, stopped: false, words: Words::GoOn }
}

fn parked(issue: &str, why: Why) -> Parked {
    Parked { issue: issue.into(), session: None, since: Timestamp::UNIX_EPOCH, why, words: Words::GoOn }
}

/// Список одной строкой на строку: шапка со счётом, задачи со своими словами.
fn seen(forest: &Forest, queue: Option<&Queue>, agents: &[Agent], fold: &Fold) -> Vec<String> {
    let mark = |open: bool| if open { '▾' } else { '▸' };
    list::rows(forest, queue, agents, fold)
        .iter()
        .map(|row| match row {
            Row::Spec { title, open, ready, waiting, closed, .. } => {
                format!("{} {title}: {ready}/{waiting}/{closed}", mark(*open))
            }
            Row::Task { id, words, .. } => format!("  {id} — {words}"),
            Row::Done { count, open, .. } => format!("  {} сделано {count}", mark(*open)),
            Row::More { count, open, .. } => format!("  {} ещё {count}", mark(*open)),
        })
        .collect()
}

fn ids(rows: &[String]) -> Vec<&str> {
    rows.iter().filter(|r| r.starts_with("  p")).filter_map(|r| r.split_whitespace().next()).collect()
}

#[test]
fn two_levels_with_nested_epics_inside_and_the_rest_last() {
    let f = forest(vec![
        epic("p-1", ""),
        epic("p-1.1", "p-1"),
        task("p-1.1.1", "p-1.1", "open"),
        task("p-1.2", "p-1", "open"),
        task("p-2", "", "open"),
        task("p-2.1", "p-2", "open"),
        epic("p-3", ""),
        task("p-3.1", "p-3", "open"),
    ]);
    assert_eq!(
        seen(&f, None, &[], &Fold::default()),
        [
            "▾ Спека p-1: 2/0/0",
            "  p-1.1.1 — готова к началу",
            "  p-1.2 — готова к началу",
            "▸ Спека p-3: 1/0/0",
            "▸ Без спеки: 1/0/0",
        ]
    );
}

#[test]
fn nothing_to_show_is_an_empty_list() {
    assert_eq!(seen(&forest(vec![]), None, &[], &Fold::default()), [""; 0]);
    let mut shut = epic("p-1", "");
    shut["status"] = "closed".into();
    let f = forest(vec![shut, task("p-1.1", "p-1", "closed"), task("p-2", "", "closed"), epic("p-3", "")]);
    assert_eq!(seen(&f, None, &[], &Fold::default()), [""; 0], "сделанное целиком и пустое не показываются");
}

#[test]
fn inside_a_spec_the_order_is_that_of_bdvr_next() {
    let mut urgent = task("p-1.3", "p-1", "open");
    urgent["priority"] = 0.into();
    let mut later = task("p-1.4", "p-1", "deferred");
    later["priority"] = 0.into();
    let f = forest(vec![
        epic("p-1", ""),
        after(task("p-1.1", "p-1", "open"), &["p-1.2"]),
        task("p-1.2", "p-1", "open"),
        urgent,
        later,
    ]);
    let next: Vec<String> = f.set(&Target::Project).unwrap().0.into_iter().map(|r| r.id).collect();
    assert_eq!(next, ["p-1.3", "p-1.2", "p-1.1"]);
    let rows = seen(&f, None, &[], &Fold::default());
    assert_eq!(ids(&rows), ["p-1.3", "p-1.2", "p-1.1", "p-1.4"], "отложенной в наборе нет: она в конце");
}

#[test]
fn every_task_says_in_words_what_is_with_it() {
    let mut merging = task("p-1.11", "p-1", "deferred");
    merging["labels"] = json!(["merging:p-1.2"]);
    let f = forest(vec![
        epic("p-1", ""),
        task("p-1.1", "p-1", "in_progress"),
        task("p-1.2", "p-1", "open"),
        after(task("p-1.3", "p-1", "open"), &["p-1.2"]),
        after(task("p-1.4", "p-1", "open"), &["p-1.2", "p-1.5", "p-9"]),
        task("p-1.5", "p-1", "open"),
        task("p-1.6", "p-1", "deferred"),
        task("p-1.7", "p-1", "blocked"),
        human(task("p-1.8", "p-1", "open")),
        task("p-1.9", "p-1", "in_progress"),
        task("p-1.10", "p-1", "in_progress"),
        merging,
    ]);
    let mut q = queue();
    q.jobs.push(job("p-1.1", Some("s1")));
    q.parked.push(parked("p-1.9", Why::Question { text: "Синий или зелёный?\nСоветую синий".into() }));
    q.parked.push(parked("p-1.5", Why::Ready));
    q.dropped.insert("p-1.2".into());
    let agents = [Agent { id: "s1".into(), state: "working".into(), ..Agent::default() }];
    let fold = Fold { more: HashSet::from(["p-1".to_owned()]), ..Fold::default() };
    let rows = seen(&f, Some(&q), &agents, &fold);
    let said = |id: &str| {
        let head = format!("  {id} — ");
        rows.iter().find_map(|r| r.strip_prefix(&head)).unwrap_or_else(|| panic!("нет {id}: {rows:#?}"))
    };
    assert_eq!(said("p-1.1"), "агент работает");
    assert_eq!(said("p-1.2"), "убрана из очереди");
    assert_eq!(said("p-1.3"), "ждёт «Задача p-1.2»");
    assert_eq!(said("p-1.4"), "ждёт «Задача p-1.2» и ещё 2");
    assert_eq!(said("p-1.5"), "ждёт свободного места");
    assert_eq!(said("p-1.6"), "отложена");
    assert_eq!(said("p-1.7"), "очередь её не берёт: статус в bd не «open»");
    assert_eq!(said("p-1.8"), "сделайте её сами и закройте");
    assert_eq!(said("p-1.9"), "ответьте на вопрос: Синий или зелёный?");
    assert_eq!(said("p-1.10"), "в работе не из этой очереди");
    assert!(said("p-1.11").ends_with("bdvr merge p-1.11 p-1.2"), "что сделать с недоделанным слиянием: {rows:#?}");
}

#[test]
fn a_waiting_task_is_named_by_title_through_its_epic_too() {
    let f = forest(vec![
        epic("p-1", ""),
        task("p-1.1", "p-1", "open"),
        after(epic("p-2", ""), &["p-1.1"]),
        task("p-2.1", "p-2", "open"),
        after(task("p-3", "", "open"), &["p-0"]),
    ]);
    let fold = Fold { specs: [("p-2".into(), true), (String::new(), true)].into(), ..Fold::default() };
    let rows = seen(&f, None, &[], &fold);
    assert!(rows.contains(&"  p-2.1 — ждёт «Задача p-1.1»".to_owned()), "{rows:#?}");
    assert!(rows.contains(&"  p-3 — ждёт «p-0»".to_owned()), "названия нет — ID: {rows:#?}");
}

#[test]
fn a_session_is_told_by_what_it_does_now() {
    let f = forest(vec![epic("p-1", ""), task("p-1.1", "p-1", "in_progress")]);
    let said = |q: &Queue, agents: &[Agent]| seen(&f, Some(q), agents, &Fold::default()).pop().unwrap();
    let agent = |state: &str, waiting: &str| {
        [Agent { id: "s".into(), state: state.into(), waiting_for: waiting.into(), ..Agent::default() }]
    };
    let mut q = queue();
    q.jobs.push(job("p-1.1", None));
    assert_eq!(said(&q, &[]), "  p-1.1 — сессия запускается");
    q.jobs[0].session = Some("s".into());
    assert_eq!(said(&q, &agent("blocked", "permission")), "  p-1.1 — откройте сессию: она просит разрешения");
    assert_eq!(said(&q, &agent("done", "")), "  p-1.1 — сессия закончила ход");
    q.jobs[0].stopped = true;
    q.pause = Some(Pause::Stopped);
    assert_eq!(said(&q, &[]), "  p-1.1 — вы остановили агента: продолжите или уберите задачу");
}

#[test]
fn open_by_default_are_specs_with_work_or_a_person_needed() {
    let all = || {
        vec![
            epic("p-1", ""),
            task("p-1.1", "p-1", "open"),
            epic("p-2", ""),
            task("p-2.1", "p-2", "in_progress"),
            epic("p-3", ""),
            human(task("p-3.1", "p-3", "open")),
            epic("p-4", ""),
            task("p-4.1", "p-4", "open"),
        ]
    };
    let heads = |rows: Vec<String>| rows.into_iter().filter(|r| !r.starts_with(' ')).collect::<Vec<_>>();
    let open = heads(seen(&forest(all()), None, &[], &Fold::default()));
    assert_eq!(open, ["▸ Спека p-1: 1/0/0", "▾ Спека p-2: 0/0/0", "▾ Спека p-3: 0/0/0", "▸ Спека p-4: 1/0/0"]);

    let calm = forest(vec![
        epic("p-0", ""),
        after(task("p-0.1", "p-0", "open"), &["p-1.1"]),
        epic("p-1", ""),
        task("p-1.1", "p-1", "open"),
        epic("p-4", ""),
        task("p-4.1", "p-4", "open"),
    ]);
    let open = heads(seen(&calm, None, &[], &Fold::default()));
    assert_eq!(open, ["▸ Спека p-0: 0/1/0", "▾ Спека p-1: 1/0/0", "▸ Спека p-4: 1/0/0"], "первая, где есть что начать");
}

#[test]
fn a_folded_spec_still_shows_work_and_what_needs_a_person() {
    let f = forest(vec![
        epic("p-1", ""),
        task("p-1.1", "p-1", "closed"),
        task("p-1.2", "p-1", "in_progress"),
        task("p-1.3", "p-1", "open"),
        human(task("p-1.4", "p-1", "open")),
        after(task("p-1.5", "p-1", "open"), &["p-1.3"]),
    ]);
    let fold = Fold { specs: [("p-1".into(), false)].into(), ..Fold::default() };
    let rows = seen(&f, None, &[], &fold);
    assert_eq!(rows[0], "▸ Спека p-1: 1/1/1");
    assert_eq!(ids(&rows), ["p-1.2", "p-1.4"]);
    assert_eq!(rows.len(), 3, "ни «сделано», ни «ещё»: {rows:#?}");
}

#[test]
fn done_is_one_line_and_so_is_what_goes_after_the_nearest_five() {
    let mut all = vec![epic("p-1", ""), task("p-1.1", "p-1", "closed"), task("p-1.2", "p-1", "closed")];
    all.extend((3..=10).map(|n| task(&format!("p-1.{n}"), "p-1", "open")));
    all.push(human(task("p-1.11", "p-1", "open")));
    all.push(task("p-1.12", "p-1", "in_progress"));
    let f = forest(all);
    let mut fold = Fold::default();
    let rows = seen(&f, None, &[], &fold);
    assert_eq!(rows[1], "  ▸ сделано 2");
    assert_eq!(ids(&rows), ["p-1.3", "p-1.4", "p-1.5", "p-1.6", "p-1.7", "p-1.11", "p-1.12"]);
    assert_eq!(rows.last().unwrap(), "  ▸ ещё 3");

    fold.done.insert("p-1".into());
    fold.more.insert("p-1".into());
    let rows = seen(&f, None, &[], &fold);
    assert_eq!(rows[1], "  ▾ сделано 2");
    let all: Vec<String> = (1..=12).map(|n| format!("p-1.{n}")).collect();
    assert_eq!(ids(&rows), all);
    assert_eq!(rows[2], "  p-1.1 — сделана");
    assert_eq!(rows.last().unwrap(), "  ▾ ещё 3");
}

#[test]
fn five_tasks_need_no_more_line_and_all_done_is_one_line() {
    let mut all = vec![epic("p-1", "")];
    all.extend((1..=5).map(|n| task(&format!("p-1.{n}"), "p-1", "open")));
    all.extend([epic("p-2", ""), task("p-2.1", "p-2", "closed")]);
    let fold = Fold { specs: [("p-2".into(), true)].into(), ..Fold::default() };
    let rows = seen(&forest(all), None, &[], &fold);
    assert_eq!(rows.len(), 8, "{rows:#?}");
    assert_eq!(rows[6..], ["▾ Спека p-2: 0/0/1", "  ▸ сделано 1"]);
}
