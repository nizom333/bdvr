use std::collections::{HashMap, HashSet};

use bdvr::board::{Delay, Reason};
use bdvr::claude::Agent;
use bdvr::engine::{Job, Parked, Pause, Queue, Why, Words};
use bdvr::forest::{Forest, Hold, Target};
use bdvr::journal::Journal;
use bdvr::list::{self, By, Counts, Filter, Fold, Known, Line, Mark, Row};
use bdvr::model::Issue;
use bdvr::words;
use jiff::{SignedDuration, Timestamp};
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

/// Список одной строкой на строку: шапка со счётом, задачи со своими словами, а без них — с этапом.
fn seen(forest: &Forest, queue: Option<&Queue>, agents: &[Agent], fold: &Fold) -> Vec<String> {
    let mark = |open: bool| if open { '▾' } else { '▸' };
    list::rows(forest, queue, agents, fold, |_, _, _| None)
        .iter()
        .map(|row| match row {
            Row::Past => unreachable!("итог ставит экран, а не list"),
            Row::Shelf(shelf) => words::shelf(*shelf).to_owned(),
            Row::Part { mark: of, count, open, why } if why.is_empty() => {
                format!("{} {} {count}", mark(*open), words::part(*of))
            }
            Row::Part { mark: of, count, open, why } => format!("{} {} {count}: {why}", mark(*open), words::part(*of)),
            Row::Spec { title, open, counts: Counts { ready, waiting, later, closed }, .. } => {
                format!("{} {title}: {ready}/{waiting}/{later}/{closed}", mark(*open))
            }
            Row::Task { id, words, depth, .. } if *depth > 0 => {
                format!("  {}╰─ {id}{}{words}", "   ".repeat(depth - 1), if words.is_empty() { "" } else { " — " })
            }
            Row::Task { id, words, stage, .. } if words.is_empty() => format!("  {id} [{stage}]"),
            Row::Task { id, words, .. } => format!("  {id} — {words}"),
            Row::More { count, open, .. } => format!("  {} ещё {count}", mark(*open)),
        })
        .collect()
}

fn ids(rows: &[String]) -> Vec<&str> {
    let words = rows.iter().filter(|r| r.starts_with("  ")).map(|r| r.trim_start_matches([' ', '╰', '─']));
    words.filter(|r| r.starts_with('p')).filter_map(|r| r.split_whitespace().next()).collect()
}

/// Вид по этапам.
fn specs() -> Fold {
    view(|v| v.by = By::Specs)
}

#[test]
fn by_default_the_list_goes_by_state_and_only_the_done_is_folded() {
    let mut done = task("p-1.7", "p-1", "closed");
    done["closed_at"] = json!("2026-12-20T09:00:00Z");
    let mut last = task("p-1.8", "p-1", "closed");
    last["closed_at"] = json!("2026-12-21T09:00:00Z");
    let mut urgent = task("p-1.6", "p-1", "open");
    urgent["priority"] = 0.into();
    let f = forest(vec![
        epic("p-1", ""),
        task("p-1.1", "p-1", "deferred"),
        after(task("p-1.2", "p-1", "open"), &["p-1.3"]),
        task("p-1.3", "p-1", "open"),
        task("p-1.4", "p-1", "in_progress"),
        human(task("p-1.5", "p-1", "open")),
        urgent,
        done,
        last,
        task("p-2", "", "open"),
    ]);
    let rows = seen(&f, None, &[], &Fold::default());
    assert_eq!(
        rows,
        [
            "▾ Идёт 1: не из этой очереди",
            "  p-1.4 [Спека p-1]",
            "▾ Можно начать 3",
            // Порядок очереди: сначала срочная, дальше кто раньше заведён; ждущая — под той, что её держит.
            "  p-1.6 [Спека p-1]",
            "  p-2 []",
            "  p-1.3 [Спека p-1]",
            "  ╰─ p-1.2",
            "▾ Ваши дела, агент их не сделает 1",
            "  p-1.5 [Спека p-1]",
        ]
    );
    let queue = f.set(&Target::Project).unwrap().0.into_iter().map(|r| r.id).filter(|id| f.hold(id).is_none());
    assert_eq!(queue.collect::<Vec<_>>(), ["p-1.6", "p-2", "p-1.3"], "тот же порядок, что у очереди");
    let put_off = seen(&f, None, &[], &view(|v| v.filter = Filter::Backlog));
    assert_eq!(put_off, ["Отдельные задачи", "  p-1.1 [Спека p-1]"]);
    let done = seen(&f, None, &[], &view(|v| v.filter = Filter::Done));
    assert_eq!(done, ["▾ Готово 2", "  p-1.8 [Спека p-1]", "  p-1.7 [Спека p-1]"], "свежее — первым");
}

#[test]
fn a_reason_shared_by_a_whole_part_is_said_once_in_its_head() {
    let f = forest(vec![
        task("p-1", "", "open"),
        human(task("p-2", "", "open")),
        human(task("p-3", "", "in_progress")),
        after(task("p-4", "", "open"), &["p-1", "p-2"]),
        after(task("p-5", "", "open"), &["p-1", "p-2"]),
        task("p-6", "", "in_progress"),
        task("p-7", "", "in_progress"),
    ]);
    let rows = seen(&f, None, &[], &Fold::default());
    assert_eq!(rows[..3], ["▾ Идёт 2: не из этой очереди", "  p-6 []", "  p-7 []"]);
    assert_eq!(rows[3..7], ["▾ Можно начать 1", "  p-1 []", "  ╰─ p-4 — ещё ждёт 2", "  ╰─ p-5 — ещё ждёт 2"]);
    assert_eq!(rows[7..], ["▾ Ваши дела, агент их не сделает 2", "  p-2 []", "  p-3 — делаете вы"]);
}

#[test]
fn a_word_from_the_outside_replaces_the_usual_one() {
    let f = forest(vec![task("p-1", "", "open"), task("p-2", "", "open")]);
    let rows = list::rows(&f, None, &[], &Fold::default(), |id, mark, said| {
        assert_eq!((mark, said), (Mark::Ready, ""));
        (id == "p-2").then(|| "мало места на диске".to_owned())
    });
    let words = |row: &Row| match row {
        Row::Task { words, .. } => words.clone(),
        Row::Part { why, .. } => format!("раздел:{why}"),
        _ => String::new(),
    };
    assert_eq!(rows.iter().map(words).collect::<Vec<_>>(), ["раздел:", "", "мало места на диске"]);
}

#[test]
fn the_number_is_short_and_is_not_repeated_in_the_title() {
    let named = |id: &str, title: &str| {
        let mut x = task(id, "", "open");
        x["title"] = title.into();
        x
    };
    let f = forest(vec![
        named("my-shop-4", "4. Заявка"),
        named("my-shop-5", "5 столбцов в таблице"),
        named("my-shop-6", "7. Чужой номер"),
        named("my-shop-8", "8."),
        named("my-shop-9", "9) Скобка"),
    ]);
    let rows = list::rows(&f, None, &[], &Fold::default(), |_, _, _| None);
    let shown: Vec<_> = rows
        .iter()
        .filter_map(|r| match r {
            Row::Task { number, title, .. } => Some(format!("{number}|{title}")),
            _ => None,
        })
        .collect();
    assert_eq!(shown, ["4|Заявка", "5|5 столбцов в таблице", "6|7. Чужой номер", "8|8.", "9|Скобка"]);
}

#[test]
fn a_part_is_folded_by_hand_and_the_chosen_task_stays_in_sight_in_every_view() {
    let f = filtered();
    let folded = |keep: &str| {
        seen(
            &f,
            None,
            &[],
            &view(|v| (v.specs, v.keep) = ([(Mark::Ready.id().into(), false)].into(), [keep.into()].into())),
        )
    };
    assert_eq!(folded("p-1.2")[..2], ["▸ Можно начать 1", "  p-1.2 [Спека p-1]"]);
    assert_eq!(folded("p-1.3")[..2], ["▸ Можно начать 1", "  p-1.3 — ждёт 1.2"]);
    // Отложенную «Все» не держит и выбранной: она в бэклоге.
    for by in [By::State, By::Specs, By::Groups] {
        for id in ["p-1.1", "p-1.2", "p-2.1"] {
            let rows = seen(&f, None, &[], &view(|v| (v.by, v.keep) = (by, [id.into()].into())));
            assert!(ids(&rows).contains(&id), "{by:?}, {id}: {rows:#?}");
        }
    }
    let every = [By::State, By::Specs, By::Groups, By::Board];
    assert_eq!(every.map(By::next), [By::Specs, By::Groups, By::Board, By::State]);
    assert_eq!(every.map(|by| By::named(by.name())), every, "слово ui.view читается назад");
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
        seen(&f, None, &[], &specs()),
        [
            "▾ Спека p-1: 2/0/0/0",
            "  p-1.1.1 — можно начать",
            "  p-1.2 — можно начать",
            "▸ Спека p-3: 1/0/0/0",
            "▸ Без этапа: 1/0/0/0",
        ]
    );
}

#[test]
fn nothing_to_show_is_an_empty_list() {
    assert_eq!(seen(&forest(vec![]), None, &[], &Fold::default()), [""; 0]);
    let mut shut = epic("p-1", "");
    shut["status"] = "closed".into();
    let f = forest(vec![shut, task("p-1.1", "p-1", "closed"), task("p-2", "", "closed"), epic("p-3", "")]);
    // Сделанное целиком не показывается; незакрытый пустой эпик — своей строкой.
    assert_eq!(seen(&f, None, &[], &specs()), ["▸ Без этапа: 0/1/0/0"]);
    assert_eq!(seen(&f, None, &[], &Fold::default()), ["▾ Ждут 1: эпик без задач", "  p-3 []"]);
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
    let rows = seen(&f, None, &[], &specs());
    assert_eq!(ids(&rows), ["p-1.3", "p-1.2", "p-1.1"], "отложенной нет ни в наборе, ни в списке");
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
    let fold = Fold { more: HashSet::from(["p-1".to_owned()]), ..specs() };
    let rows = seen(&f, Some(&q), &agents, &fold);
    let said = |id: &str| {
        let head = format!("  {id} — ");
        rows.iter().find_map(|r| r.strip_prefix(&head)).unwrap_or_else(|| panic!("нет {id}: {rows:#?}"))
    };
    assert_eq!(said("p-1.1"), "агент работает");
    assert_eq!(said("p-1.3"), "ждёт 1.2");
    assert_eq!(said("p-1.4"), "ждёт 1.2 и ещё 2");
    assert_eq!(said("p-1.5"), "ждёт свободного места");
    assert_eq!(said("p-1.7"), "очередь её не берёт: статус в bd не «open»");
    assert_eq!(said("p-1.8"), "сделайте сами и закройте");
    assert_eq!(said("p-1.9"), "ответьте на вопрос: Синий или зелёный?");
    assert_eq!(said("p-1.10"), "в работе не из этой очереди");
    assert!(said("p-1.11").ends_with("bdvr merge p-1.11 p-1.2"), "что сделать с недоделанным слиянием: {rows:#?}");

    // Её сессию остановили вместе с ней, а отметка «в работе» в bd осталась.
    q.dropped.insert("p-1.10".into());
    // Убранные из очереди и отложенная — в бэклоге.
    let put_off = seen(&f, Some(&q), &agents, &view(|v| v.filter = Filter::Backlog));
    assert_eq!(ids(&put_off), ["p-1.2", "p-1.10", "p-1.6"], "{put_off:#?}");
}

#[test]
fn a_task_waits_through_its_epic_too_and_an_unknown_one_is_named_by_id() {
    let f = forest(vec![
        epic("p-1", ""),
        task("p-1.1", "p-1", "open"),
        after(epic("p-2", ""), &["p-1.1"]),
        task("p-2.1", "p-2", "open"),
        after(task("p-3", "", "open"), &["x-0"]),
    ]);
    let fold = Fold { specs: [("p-2".into(), true), (String::new(), true)].into(), ..specs() };
    let rows = seen(&f, None, &[], &fold);
    assert!(rows.contains(&"  p-2.1 — ждёт 1.1".to_owned()), "{rows:#?}");
    assert!(rows.contains(&"  p-3 — ждёт x-0".to_owned()), "чужой номер целиком: {rows:#?}");
}

#[test]
fn a_session_is_told_by_what_it_does_now() {
    let f = forest(vec![epic("p-1", ""), task("p-1.1", "p-1", "in_progress")]);
    let said = |q: &Queue, agents: &[Agent]| seen(&f, Some(q), agents, &specs()).pop().unwrap();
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
    let open = heads(seen(&forest(all()), None, &[], &specs()));
    assert_eq!(open, ["▸ Спека p-1: 1/0/0/0", "▾ Спека p-2: 0/0/0/0", "▾ Спека p-3: 0/0/0/0", "▸ Спека p-4: 1/0/0/0"]);

    let calm = forest(vec![
        epic("p-0", ""),
        after(task("p-0.1", "p-0", "open"), &["p-1.1"]),
        epic("p-1", ""),
        task("p-1.1", "p-1", "open"),
        epic("p-4", ""),
        task("p-4.1", "p-4", "open"),
    ]);
    let open = heads(seen(&calm, None, &[], &specs()));
    let first = ["▸ Спека p-0: 0/1/0/0", "▾ Спека p-1: 1/0/0/0", "▸ Спека p-4: 1/0/0/0"];
    assert_eq!(open, first, "первая, где есть что начать");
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
    let fold = Fold { specs: [("p-1".into(), false)].into(), ..specs() };
    let rows = seen(&f, None, &[], &fold);
    assert_eq!(rows[0], "▸ Спека p-1: 1/1/0/0");
    assert_eq!(ids(&rows), ["p-1.2", "p-1.4"]);
    assert_eq!(rows.len(), 3, "без «ещё»: {rows:#?}");
}

#[test]
fn what_goes_after_the_nearest_five_is_one_line() {
    let mut all = vec![epic("p-1", ""), task("p-1.1", "p-1", "closed"), task("p-1.2", "p-1", "closed")];
    all.extend((3..=10).map(|n| task(&format!("p-1.{n}"), "p-1", "open")));
    all.push(human(task("p-1.11", "p-1", "open")));
    all.push(task("p-1.12", "p-1", "in_progress"));
    let f = forest(all);
    let mut fold = specs();
    let rows = seen(&f, None, &[], &fold);
    assert_eq!(ids(&rows), ["p-1.3", "p-1.4", "p-1.5", "p-1.6", "p-1.7", "p-1.11", "p-1.12"]);
    assert_eq!(rows.last().unwrap(), "  ▸ ещё 3");

    fold.more.insert("p-1".into());
    let rows = seen(&f, None, &[], &fold);
    let open: Vec<String> = (3..=12).map(|n| format!("p-1.{n}")).collect();
    assert_eq!(ids(&rows), open);
    assert_eq!(rows.last().unwrap(), "  ▾ ещё 3");
}

#[test]
fn five_tasks_need_no_more_line_and_all_done_is_not_shown() {
    let mut all = vec![epic("p-1", "")];
    all.extend((1..=5).map(|n| task(&format!("p-1.{n}"), "p-1", "open")));
    all.extend([epic("p-2", ""), task("p-2.1", "p-2", "closed")]);
    let rows = seen(&forest(all), None, &[], &specs());
    assert_eq!(rows.len(), 6, "{rows:#?}");
}

fn view(change: impl FnOnce(&mut Fold)) -> Fold {
    let mut view = Fold::default();
    change(&mut view);
    view
}

fn named(mut x: Value, title: &str) -> Value {
    x["title"] = title.into();
    x
}

/// Спека с готовой и ждущей задачей, целиком закрытая спека и отложенная.
fn filtered() -> Forest {
    let mut later = epic("p-3", "");
    later["status"] = "deferred".into();
    let mut old = epic("p-2", "");
    old["status"] = "closed".into();
    forest(vec![
        epic("p-1", ""),
        task("p-1.1", "p-1", "closed"),
        task("p-1.2", "p-1", "open"),
        after(named(task("p-1.3", "p-1", "open"), "Экран оплаты"), &["p-1.2"]),
        old,
        task("p-2.1", "p-2", "closed"),
        later,
        task("p-3.1", "p-3", "open"),
    ])
}

#[test]
fn closed_tasks_and_specs_show_up_when_asked() {
    let f = filtered();
    let usual = seen(&f, None, &[], &specs());
    assert!(!usual.iter().any(|r| r.contains("сделано") || r.contains("p-2")), "{usual:?}");
    let done = seen(&f, None, &[], &view(|v| (v.by, v.filter) = (By::Specs, Filter::Done)));
    assert_eq!(done[..2], ["▾ Спека p-1: 0/0/0/1", "  p-1.1 — сделана"]);
    assert!(done.contains(&"▾ Спека p-2: 0/0/0/1".to_owned()), "{done:?}");
}

#[test]
fn a_search_shows_what_it_found_with_its_spec() {
    let f = filtered();
    let found = |by: By, find: &str| seen(&f, None, &[], &view(|v| (v.by, v.find) = (by, find.into())));
    assert_eq!(found(By::Specs, "ЭКРАН"), ["▾ Спека p-1: 0/1/0/0", "  p-1.3 — ждёт 1.2"]);
    assert_eq!(found(By::State, "ЭКРАН"), ["▾ Ждут 1: пока закроют 1.2", "  p-1.3 [Спека p-1]"]);
    for by in [By::State, By::Specs, By::Groups] {
        assert_eq!(ids(&found(by, "спека p-1")), ["p-1.2", "p-1.3"], "по названию этапа — все его задачи: {by:?}");
        assert_eq!(found(by, "нет такой"), [""; 0]);
    }
    // Отложенное «Все» не показывает и по поиску: оно в бэклоге.
    assert_eq!(found(By::State, "p-3.1"), [""; 0]);
    let put_off = view(|v| (v.filter, v.find) = (Filter::Backlog, "p-3.1".into()));
    assert_eq!(seen(&f, None, &[], &put_off), ["Эпики, отложены", "  p-3 — 1 задача"]);
}

#[test]
fn only_ready_leaves_what_the_queue_takes_now() {
    let rows = |by: By| seen(&filtered(), None, &[], &view(|v| (v.by, v.filter) = (by, Filter::Ready)));
    assert_eq!(rows(By::Specs), ["▾ Спека p-1: 1/0/0/0", "  p-1.2 — можно начать"]);
    assert_eq!(rows(By::State), ["▾ Можно начать 1", "  p-1.2 [Спека p-1]"]);
    assert_eq!(rows(By::Groups), ["▾ Без группы: 1/0/0/0", "  p-1.2 — можно начать"]);
}

#[test]
fn groups_gather_tasks_from_different_specs_and_the_rest_goes_last() {
    let labeled = |mut x: Value, labels: &[&str]| {
        x["labels"] = json!(labels);
        x
    };
    let f = forest(vec![
        epic("p-1", ""),
        labeled(task("p-1.1", "p-1", "open"), &["group:rel"]),
        task("p-1.2", "p-1", "open"),
        epic("p-2", ""),
        labeled(task("p-2.1", "p-2", "open"), &["group:rel", "group:ui"]),
        labeled(task("p-2.2", "p-2", "closed"), &["group:old"]),
    ]);
    let groups = |filter: Filter| {
        let open = ["group:rel", "group:ui", "group:"].map(|g| (g.to_owned(), true)).into();
        seen(&f, None, &[], &view(|v| (v.by, v.filter, v.specs) = (By::Groups, filter, open)))
    };
    let heads = |rows: &[String]| rows.iter().filter(|r| !r.starts_with(' ')).cloned().collect::<Vec<_>>();
    let all = groups(Filter::All);
    assert_eq!(heads(&all), ["▾ rel: 2/0/0/0", "▾ ui: 1/0/0/0", "▾ Без группы: 1/0/0/0"]);
    assert_eq!(ids(&all), ["p-1.1", "p-2.1", "p-2.1", "p-1.2"], "с двумя метками — в обеих");
    assert_eq!(heads(&groups(Filter::Done)), ["▾ old: 0/0/0/1"], "в «Готово» видна и сделанная группа");
}

#[test]
fn the_chosen_task_is_not_folded_away() {
    let f = filtered();
    let kept = |id: &str| seen(&f, None, &[], &view(|v| (v.by, v.keep) = (By::Specs, [id.into()].into())));
    assert_eq!(kept("p-1.1")[1], "  p-1.1 — сделана");
    assert!(kept("p-2.1").contains(&"  p-2.1 — сделана".to_owned()), "и в скрытой целиком спеке");
}

#[test]
fn every_unfinished_task_is_in_exactly_one_filter_and_the_numbers_add_up() {
    let bug = |id: &str| {
        let mut x = task(id, "", "deferred");
        x["issue_type"] = "bug".into();
        x
    };
    let f = forest(vec![
        epic("p-1", ""),
        task("p-1.1", "p-1", "open"),
        task("p-1.2", "p-1", "in_progress"),
        after(task("p-1.3", "p-1", "open"), &["p-1.1"]),
        human(task("p-1.4", "p-1", "open")),
        human(after(task("p-1.5", "p-1", "open"), &["p-1.1"])),
        task("p-1.6", "p-1", "closed"),
        task("p-2", "", "deferred"),
        bug("p-3"),
    ]);
    let chips = list::chips(&f, None, &[]);
    // Все, нужны вы, идут, ждут других, начать, ваши дела, бэклог, готово.
    assert_eq!(chips, [5, 0, 1, 1, 1, 2, 2, 1]);
    assert_eq!(chips[0], chips[1..6].iter().sum::<usize>());
    let of = |filter| ids(&seen(&f, None, &[], &view(|v| v.filter = filter))).len();
    for (filter, count) in Filter::EVERY.into_iter().zip(chips) {
        assert_eq!(of(filter), count, "{filter:?}");
    }
    assert_eq!(Filter::All.turn(true), Filter::Done);
    assert_eq!(Filter::Done.turn(false), Filter::All);
}

#[test]
fn the_backlog_lists_put_off_epics_with_their_size_and_then_loose_tasks_and_bugs() {
    let put_off = |id: &str| {
        let mut x = epic(id, "");
        x["status"] = "deferred".into();
        x
    };
    let mut bug = task("p-6", "", "deferred");
    bug["issue_type"] = "bug".into();
    let f = forest(vec![
        put_off("p-1"),
        task("p-1.1", "p-1", "open"),
        task("p-1.2", "p-1", "closed"),
        task("p-1.3", "p-1", "deferred"),
        after(put_off("p-2"), &["p-1"]),
        task("p-2.1", "p-2", "open"),
        put_off("p-4"),
        task("p-5", "", "deferred"),
        bug,
    ]);
    let view = view(|v| v.filter = Filter::Backlog);
    assert_eq!(
        seen(&f, None, &[], &view),
        [
            "Эпики, отложены",
            "  p-1 — 2 задачи",
            "  ╰─ p-2 — 1 задача",
            "  p-4 — без задач",
            "Отдельные задачи",
            "  p-5 []",
            "Баги",
            "  p-6 []",
        ]
    );
    let found = Fold { find: "p-1.3".into(), ..view };
    assert_eq!(seen(&f, None, &[], &found), ["Эпики, отложены", "  p-1 — 2 задачи"], "эпик найден по задаче внутри");
}

#[test]
fn tells_why_the_queue_does_not_take_a_task() {
    let f = filtered();
    assert_eq!(f.hold("p-1.2"), None);
    assert_eq!(f.hold("p-1.3"), Some(Hold::Waits("p-1.2".into())));
    assert_eq!(f.hold("p-3.1"), Some(Hold::Deferred(Some("p-3".into()))));
    assert_eq!(f.hold("p-1"), Some(Hold::Container));
    assert_eq!(f.hold("p-1.1"), Some(Hold::Closed));
    assert_eq!(bdvr::words::hold(&f.hold("p-3.1").unwrap()), "лежит в отложенном p-3");
    assert_eq!(f.blocks("p-1.2"), ["p-1.3"]);
}

fn known<'a>(queue: Option<&'a Queue>, agents: &'a [Agent], journals: &'a HashMap<String, Journal>) -> Known<'a> {
    Known {
        queue,
        running: true,
        agents,
        journals,
        delays: &[],
        marks: Box::leak(Box::default()),
        sleeps: &[],
        now: Timestamp::UNIX_EPOCH,
    }
}

#[test]
fn the_flat_list_has_every_unfinished_task_once_as_the_unfolded_specs_do() {
    let mut urgent = task("p-1.7", "p-1", "open");
    urgent["priority"] = 0.into();
    let f = forest(vec![
        epic("p-1", ""),
        task("p-1.1", "p-1", "open"),
        task("p-1.2", "p-1", "deferred"),
        task("p-1.3", "p-1", "open"),
        after(task("p-1.4", "p-1", "open"), &["p-1.1", "p-1.3"]),
        task("p-1.5", "p-1", "open"),
        task("p-1.6", "p-1", "closed"),
        urgent,
        task("p-1.8", "p-1", "in_progress"),
    ]);
    let mut q = queue();
    q.jobs.push(job("p-1.1", Some("s1")));
    q.parked.push(parked("p-1.3", Why::Ready));
    q.dropped.insert("p-1.5".into());
    let agents = [Agent { id: "s1".into(), state: "working".into(), ..Agent::default() }];
    let journals = HashMap::new();
    let lines = list::flat(&f, &known(Some(&q), &agents, &journals));

    let order: Vec<&str> = lines.iter().map(|l| l.id.as_str()).collect();
    let next: Vec<String> = f.set(&Target::Project).unwrap().0.into_iter().map(|r| r.id).collect();
    let next: Vec<&str> = next.iter().map(String::as_str).filter(|id| *id != "p-1.6").collect();
    // Отложенных в наборе `bdvr next` нет: они после него.
    assert_eq!(order[..next.len()], next[..]);
    assert_eq!(order[next.len()..], ["p-1.2"]);

    let fold = Fold { more: HashSet::from(["p-1".to_owned()]), ..specs() };
    let rows = list::rows(&f, Some(&q), &agents, &fold, |_, _, _| None);
    let mut same: Vec<_> = rows
        .iter()
        .filter_map(|r| match r {
            Row::Task { id, mark, words, .. } => Some((id.as_str(), *mark, words.as_str())),
            _ => None,
        })
        .collect();
    let mut flat: Vec<_> = lines.iter().map(|l| (l.id.as_str(), l.mark, l.words.as_str())).collect();
    // Отложенные и убранные в «Все» не видны.
    flat.retain(|r| r.1 != Mark::Later);
    same.sort_by_key(|r| r.0);
    flat.sort_by_key(|r| r.0);
    assert_eq!(flat, same);
    let blockers = |id: &str| lines.iter().find(|l| l.id == id).map(|l: &Line| l.waits_for.clone()).unwrap();
    assert_eq!(blockers("p-1.4"), ["p-1.1", "p-1.3"]);
}

#[test]
fn a_journal_and_the_board_make_the_words_closer() {
    let f = forest(vec![task("p-1", "", "open"), task("p-2", "", "open"), task("p-3", "", "open")]);
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("list-closer/projects/p");
    std::fs::create_dir_all(&dir).unwrap();
    let journal = |session: &str, text: &str| {
        let line = json!({"type": "assistant", "timestamp": Timestamp::UNIX_EPOCH,
                          "message": {"id": "m", "content": [{"type": "text", "text": text}]}});
        std::fs::write(dir.join(format!("{session}.jsonl")), format!("{line}\n")).unwrap();
        let mut j = Journal::default();
        j.read(dir.parent().unwrap().parent().unwrap(), session);
        (session.to_owned(), j)
    };
    let journals = HashMap::from([journal("handed", "Готово\nREADY"), journal("quiet", "Смотрю")]);
    let mut q = queue();
    q.jobs.push(job("p-1", Some("handed")));
    q.jobs.push(job("p-2", Some("quiet")));
    let agent = |id: &str, state: &str| Agent { id: id.into(), state: state.into(), ..Agent::default() };
    let agents = [agent("handed", "done"), agent("quiet", "working")];
    let delays = [Delay { why: disk(), tasks: vec!["p-3".into()] }];
    let now = Timestamp::UNIX_EPOCH + SignedDuration::from_mins(7);
    let known = Known { delays: &delays, now, ..known(Some(&q), &agents, &journals) };
    let said: HashMap<String, String> = list::flat(&f, &known).into_iter().map(|l| (l.id, l.words)).collect();
    assert_eq!(said["p-1"], "очередь проверяет работу");
    assert_eq!(said["p-2"], "молчит 7 мин");
    assert_eq!(said["p-3"], words::delayed_task(&disk()));
}

/// Прерванная очередь оставляет в записи то, чего ждала: без неё никто ничего не ждёт и не проверяет.
#[test]
fn a_queue_nobody_runs_waits_for_nothing_and_checks_nothing() {
    let mut q = queue();
    q.jobs.push(job("p-1", Some("s")));
    q.reviewing.insert("p-1".into());
    q.handed.insert("p-1".into());
    let journals = HashMap::new();
    let run = known(Some(&q), &[], &journals);
    let stands = Known { running: false, ..run };
    assert_eq!(run.closer("p-1", Mark::Works, "сессия закончила ход").as_deref(), Some("жду проверку безопасности"));
    assert_eq!(stands.closer("p-1", Mark::Works, "сессия закончила ход"), None);
    q.reviewing.clear();
    let stands = Known { running: false, ..known(Some(&q), &[], &journals) };
    assert_eq!(stands.closer("p-1", Mark::Works, "сессия запускается"), None);
}

/// Сданный ход список сессий может ещё показывать занятым: без очереди это тоже конец хода.
#[test]
fn work_handed_over_to_a_stopped_queue_is_neither_working_nor_silent() {
    let dir = tempfile::TempDir::new().unwrap();
    let at = dir.path().join("projects/p");
    std::fs::create_dir_all(&at).unwrap();
    let line = r#"{"type":"assistant","timestamp":"2026-12-20T09:00:00Z","message":{"content":[{"type":"text","text":"READY"}]}}"#;
    std::fs::write(at.join("full.jsonl"), format!("{line}\n")).unwrap();
    let mut journal = bdvr::journal::Journal::default();
    journal.read(dir.path(), "full");
    let journals = HashMap::from([("s".to_owned(), journal)]);
    let mut q = queue();
    q.jobs.push(job("p-1", Some("s")));
    let agents = [Agent { id: "s".into(), state: "working".into(), ..Agent::default() }];
    let now = "2026-12-20T11:00:00Z".parse().unwrap();
    let stands = Known { running: false, now, ..known(Some(&q), &agents, &journals) };
    assert_eq!(stands.closer("p-1", Mark::Works, "агент работает").as_deref(), Some("сессия закончила ход"));
    // Сдал человек, а агент занят и молчит: сама по себе сдача молчания не отменяет.
    q.jobs[0].session = Some("s2".into());
    q.handed.insert("p-1".into());
    let mut quiet = bdvr::journal::Journal::default();
    std::fs::write(at.join("other.jsonl"), line.replace("READY", "Смотрю") + "\n").unwrap();
    quiet.read(dir.path(), "other");
    let journals = HashMap::from([("s2".to_owned(), quiet)]);
    let agents = [Agent { id: "s2".into(), state: "working".into(), ..Agent::default() }];
    let stands = Known { running: false, now, ..known(Some(&q), &agents, &journals) };
    assert_eq!(stands.silent("p-1"), Some(SignedDuration::from_hours(2)));
}

fn disk() -> Reason {
    Reason::Disk { free: 1, need: 5 }
}

#[test]
fn a_held_task_stands_under_the_one_that_holds_it_and_names_the_others() {
    let f = forest(vec![
        epic("p-9", ""),
        task("p-1", "", "open"),
        task("p-2", "", "in_progress"),
        // Держат двое: встаёт под тем, что выше на экране, а не под названным первым.
        after(task("p-3", "", "open"), &["p-1", "p-2"]),
        after(task("p-4", "", "open"), &["p-3"]),
        after(task("p-5", "", "open"), &["p-9"]),
        task("p-9.1", "p-9", "open"),
        after(task("p-6", "", "deferred"), &["p-1"]),
        human(after(task("p-7", "", "open"), &["p-9"])),
        after(task("p-8", "", "open"), &["p-10"]),
        after(task("p-10", "", "open"), &["p-8"]),
    ]);
    let rows = seen(&f, None, &[], &Fold::default());
    assert_eq!(
        rows,
        [
            "▾ Идёт 1: не из этой очереди",
            "  p-2 []",
            "  ╰─ p-3 — ещё ждёт 1",
            "     ╰─ p-4",
            "▾ Можно начать 2",
            "  p-1 []",
            "  p-9.1 [Спека p-9]",
            // Эпик в списке задач не стоит, а круг не прячет ни одну из двух.
            "▾ Ждут 2",
            "  p-5 — ждёт 9",
            "  p-10 — ждёт 8",
            "  ╰─ p-8",
            "▾ Ваши дела, агент их не сделает 1: пока закроют 9",
            "  p-7 []",
        ]
    );
}

#[test]
fn what_a_person_does_is_a_part_of_its_own_below_the_work() {
    let f =
        forest(vec![human(task("p-1", "", "open")), human(task("p-2", "", "in_progress")), task("p-3", "", "open")]);
    assert_eq!(
        seen(&f, None, &[], &Fold::default()),
        ["▾ Можно начать 1", "  p-3 []", "▾ Ваши дела, агент их не сделает 2", "  p-1 []", "  p-2 — делаете вы",]
    );
    assert_eq!(list::counts(&f, None, &[]), [(Mark::Ready, 1), (Mark::Own, 2)], "«нужно от вас» их не считает");
    let none = HashMap::new();
    let text = words::listing(&list::flat(&f, &known(None, &[], &none)), false);
    assert_eq!(
        text,
        "Можно начать (1)\n  p-3  P2  Задача p-3\n\n\
         Ваши дела, агент их не сделает (2)\n  p-1  P2  Задача p-1\n  p-2  P2  Задача p-2 — делаете вы"
    );
}

#[test]
fn the_printed_list_nests_as_the_screen_does_and_hides_the_put_off_without_their_tasks() {
    let f = forest(vec![
        task("p-1", "", "open"),
        task("p-2", "", "deferred"),
        after(task("p-3", "", "open"), &["p-1", "p-2"]),
        after(task("p-4", "", "open"), &["p-2"]),
    ]);
    let none = HashMap::new();
    let lines = list::flat(&f, &known(None, &[], &none));
    assert_eq!(
        words::listing(&lines, false),
        "Можно начать (1)\n  p-1  P2  Задача p-1\n  ╰─ p-3  P2  Задача p-3 — ещё ждёт p-2\n\n\
         Ждут (1)\n  p-4  P2  Задача p-4 — ждёт p-2\n\nОтложено: 1. Показать: bdvr list --deferred"
    );
    let all = words::listing(&lines, true);
    assert!(all.ends_with("Отложены (1)\n  p-2  P2  Задача p-2\n  ╰─ p-4  P2  Задача p-4"), "{all}");
}

#[test]
fn an_open_epic_without_tasks_has_its_own_row() {
    let mut put_off = epic("p-3", "");
    put_off["status"] = "deferred".into();
    let mut over = epic("p-4", "");
    over["status"] = "closed".into();
    let f = forest(vec![epic("p-1", ""), task("p-1.1", "p-1", "open"), epic("p-2", ""), put_off, over]);
    // Открытый виден во «Всех», отложенный — в бэклоге, во всех видах.
    for (fold, id) in [Fold::default(), specs(), view(|v| v.by = By::Groups)]
        .into_iter()
        .flat_map(|f| [(f.clone(), "p-2"), (Fold { filter: Filter::Backlog, ..f }, "p-3")])
    {
        let fold = Fold { specs: HashMap::from([(String::new(), true)]), ..fold };
        let rows = list::rows(&f, None, &[], &fold, |_, _, _| None);
        let shown: Vec<&str> = rows
            .iter()
            .filter_map(|r| match r {
                Row::Task { id, .. } => Some(id.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(shown.iter().filter(|s| **s == id).count(), 1, "{:?} {id}: {rows:#?}", fold.by);
        assert!(!shown.contains(&"p-4") && !shown.contains(&"p-1"), "{rows:#?}");
    }
    let known = bdvr::list::Known {
        queue: None,
        running: false,
        agents: &[],
        journals: &HashMap::new(),
        delays: &[],
        marks: &HashMap::new(),
        sleeps: &[],
        now: Timestamp::UNIX_EPOCH,
    };
    let lines = list::flat(&f, &known);
    let said = |id: &str| lines.iter().find(|l| l.id == id).map(|l| (l.mark, l.words.as_str()));
    assert_eq!(said("p-2"), Some((Mark::Waits, "эпик без задач")), "{lines:#?}");
    assert_eq!(said("p-3"), Some((Mark::Later, "эпик без задач")), "{lines:#?}");
}

/// Все сочетания признаков: первая подошедшая строка называет ответ. `None` — всё равно.
#[test]
fn who_has_the_task_for_every_combination_of_signs() {
    use bdvr::list::{Signs, Stand};
    const Y: Option<bool> = Some(true);
    const N: Option<bool> = Some(false);
    const ANY: Option<bool> = None;
    // Очередь идёт, ждёт проверку безопасности, сдал человек, READY, ход кончен, занята, ждёт фоновое,
    // отметка проверки.
    let table = [
        ([Y, Y, ANY, ANY, ANY, ANY, ANY, ANY], Stand::Reviewing),
        ([Y, N, ANY, ANY, ANY, ANY, ANY, Y], Stand::Checking),
        ([Y, N, ANY, Y, ANY, ANY, ANY, N], Stand::Checking),
        ([Y, N, Y, N, ANY, N, ANY, N], Stand::Checking),
        ([ANY, ANY, ANY, Y, ANY, ANY, ANY, ANY], Stand::Over),
        ([ANY, ANY, ANY, N, Y, N, ANY, ANY], Stand::Over),
        ([ANY, ANY, ANY, N, Y, Y, N, ANY], Stand::Over),
        ([ANY, ANY, ANY, N, Y, Y, Y, ANY], Stand::Open),
        ([ANY, ANY, ANY, N, N, ANY, ANY, ANY], Stand::Open),
    ];
    for bits in 0..256u32 {
        let v: [bool; 8] = std::array::from_fn(|i| bits >> i & 1 == 1);
        let [running, reviewing, by_person, ready, ended, busy, background, checks] = v;
        let phase = checks.then_some(bdvr::spans::Phase::Checks);
        let signs = Signs { running, reviewing, by_person, ready, ended, busy, background, phase };
        let fits = |row: &[Option<bool>; 8]| row.iter().zip(v).all(|(want, is)| want.is_none_or(|w| w == is));
        let want = table.iter().find(|(row, _)| fits(row)).map(|(_, stand)| *stand);
        assert_eq!(Some(signs.stand()), want, "{signs:?}");
    }
}
