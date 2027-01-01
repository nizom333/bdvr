//! Что очередь решила сама: одна запись на событие, и возврат, который ещё можно сделать.

use std::path::Path;

use bdvr::board::{Board, Demand, Flaky};
use bdvr::decided::{self, Case, Decided, Shown, What};
use bdvr::engine::{Engine, Job, Parked, Queue, Raise, Why, Words};
use bdvr::finish::Flaw;
use bdvr::flaky;
use bdvr::forest::Target;
use bdvr::rate::Level;
use bdvr::revert::{self, Span};
use bdvr::words;
use jiff::Timestamp;
use tempfile::TempDir;

const NOW: &str = "2026-12-22T04:00:00Z";

fn t(s: &str) -> Timestamp {
    s.parse().unwrap()
}

fn open(dir: &TempDir) -> Board {
    Board::open(dir.path(), Path::new("/p/shop")).unwrap()
}

fn add(board: &Board, at: &str, issue: Option<&str>, case: Case) {
    decided::add(board, Decided { at: t(at), issue: issue.map(str::to_owned), case }).unwrap();
}

fn list(board: &Board) -> Vec<Shown> {
    decided::list(board, t("2026-12-21T18:00:00Z"), t("2026-12-22T08:00:00Z")).unwrap()
}

fn commands(one: &Shown) -> Vec<&str> {
    one.back.iter().map(|b| b.command.as_str()).collect()
}

fn merged(into: &str, to: &str) -> Case {
    Case::Merged { into: into.into(), to: to.into() }
}

fn spans(board: &Board, issue: &str, all: &[(&str, Option<&str>)]) {
    let span = |(to, undone): &(&str, Option<&str>)| Span {
        from: "0".into(),
        to: (*to).into(),
        undone: undone.map(str::to_owned),
    };
    board.put(&revert::note(issue), &all.iter().map(span).collect::<Vec<_>>()).unwrap();
}

fn job(issue: &str, words: Words) -> Job {
    Job { issue: issue.into(), session: None, since: t(NOW), stopped: true, words }
}

fn parked(issue: &str, until: &str) -> Parked {
    let why = Why::Limit { until: t(until) };
    Parked { issue: issue.into(), session: None, since: t(NOW), why, words: Words::default() }
}

#[test]
fn one_reset_of_the_limit_is_one_decision_however_many_tasks_waited() {
    let mut before = Queue::new(Target::Project, t(NOW));
    let past = "2026-12-22T03:59:00Z";
    before.parked = vec![parked("t-1", past), parked("t-2", past), parked("t-3", "2026-12-22T09:00:00Z")];
    let mut after = before.clone();
    after.parked.remove(0);
    after.parked.remove(0);
    after.jobs = vec![job("t-1", Words::Halted), job("t-2", Words::Halted)];
    let all = decided::between(&before, &after, t(NOW));
    assert_eq!(all, [Decided { at: t(NOW), issue: None, case: Case::AfterLimit { until: t(past) } }]);
    assert!(decided::between(&after, &after, t(NOW)).is_empty());

    // Ещё не сбросился, а задачу забрали: очередь ничего не продолжала.
    let mut taken = before.clone();
    taken.parked.clear();
    assert!(decided::between(&before, &taken, t(NOW)).is_empty());
}

#[test]
fn a_stronger_model_is_told_once_with_the_error_that_led_to_it() {
    let flaw = Flaw::Check { code: Some(1), tail: "нет скидки".into(), minutes: 20, both: String::new() };
    let before = Queue::new(Target::Project, t(NOW));
    let mut after = before.clone();
    after.jobs = vec![job("t-1", Words::Fix(flaw.clone()))];
    after.raised.insert("t-1".into(), Raise { level: Level::Hard, from: "s0".into(), tried: vec![flaw] });
    let all = decided::between(&before, &after, t(NOW));
    let [Decided { case: Case::Stronger { level: Level::Hard, from, why }, .. }] = &all[..] else { panic!("{all:?}") };
    assert!(from == "s0" && !why.is_empty(), "{all:?}");
    assert!(decided::between(&after, &after, t(NOW)).is_empty());
}

#[test]
fn a_start_by_the_clock_is_not_a_start_by_the_person() {
    let mut before = Queue::new(Target::Project, t(NOW));
    let after = before.clone();
    before.begin = Some(t("2026-12-22T03:59:30Z"));
    let begin = Case::ByClock { begin: t("2026-12-22T03:59:30Z") };
    assert_eq!(decided::between(&before, &after, t(NOW)), [Decided { at: t(NOW), issue: None, case: begin }]);
    before.begin = Some(t("2026-12-22T05:00:00Z"));
    assert!(decided::between(&before, &after, t(NOW)).is_empty(), "срок не пришёл: начал человек");
}

#[test]
fn the_same_event_is_written_once_even_after_a_restart() {
    let dir = TempDir::new().unwrap();
    let asked = t("2026-12-22T01:00:00Z");
    let strong = |why: &str, from: &str| Case::Stronger { level: Level::Hard, from: from.into(), why: why.into() };
    let question = |waited| Case::Answered { question: "цвет?".into(), advised: None, asked, waited };
    let cases = [
        (None, Case::AfterLimit { until: asked }, Case::AfterLimit { until: asked }),
        (None, Case::ByClock { begin: asked }, Case::ByClock { begin: asked }),
        (Some("t-1"), merged("rel", "c1"), merged("rel", "c1")),
        (Some("t-1"), strong("раз", "s0"), strong("два", "s0")),
        (Some("t-1"), question(1800), question(1860)),
    ];
    for (issue, first, again) in cases.clone() {
        add(&open(&dir), "2026-12-22T02:00:00Z", issue, first);
        add(&open(&dir), "2026-12-22T02:01:00Z", issue, again);
    }
    let board = open(&dir);
    assert_eq!(list(&board).len(), cases.len());
    add(&board, "2026-12-22T03:00:00Z", Some("t-2"), merged("rel", "c1"));
    add(&board, "2026-12-22T03:00:00Z", Some("t-1"), merged("rel", "c2"));
    add(&board, "2026-12-22T03:00:00Z", Some("t-1"), strong("раз", "s1"));
    assert_eq!(list(&board).len(), cases.len() + 3, "другое событие — своя запись");
    assert!(list(&board).iter().all(|one| !one.what.is_empty()));
}

#[test]
fn a_merge_is_taken_back_from_the_branch_where_the_work_is_now() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    spans(&board, "t-1", &[("c1", None)]);
    spans(&board, "t-2", &[("c2", None)]);
    add(&board, "2026-12-22T01:00:00Z", Some("t-1"), merged("rel", "c1"));
    assert_eq!(commands(&list(&board)[0]), ["bdvr revert t-1 --base rel"]);

    decided::landed(&board, "rel", "develop", t("2026-12-22T02:00:00Z")).unwrap();
    let tasks = vec!["t-1".to_owned(), "t-2".into()];
    let landed = Case::Landed { into: "rel".into(), base: "develop".into(), to: "c9".into(), tasks };
    add(&board, "2026-12-22T02:00:00Z", Some("rel"), landed);
    add(&board, "2026-12-22T03:00:00Z", Some("t-2"), merged("rel", "c2"));
    let all = list(&board);
    assert_eq!(commands(&all[0]), ["bdvr revert t-1 --base develop"]);
    assert_eq!(commands(&all[1]), ["bdvr revert t-2 --base develop", "bdvr revert t-1 --base develop"]);
    assert_eq!(commands(&all[2]), ["bdvr revert t-2 --base rel"], "влита уже в новую общую ветку");
}

#[test]
fn what_is_already_taken_back_is_not_offered_again() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    spans(&board, "t-1", &[("c1", Some("r1")), ("c2", None)]);
    spans(&board, "t-2", &[("c3", Some("r2"))]);
    let accepted = Case::Accepted { into: "rel".into(), lines: vec!["a_test.sh: файл удалён".into()] };
    add(&board, NOW, Some("t-1"), merged("rel", "c1"));
    add(&board, NOW, Some("t-1"), merged("rel", "c2"));
    add(&board, NOW, Some("t-2"), accepted);
    let risky = |tasks: &[&str]| Case::Risky {
        into: "rel".into(),
        to: "c9".into(),
        places: vec!["src/auth.rs".into()],
        tasks: tasks.iter().map(|t| (*t).to_owned()).collect(),
    };
    add(&board, NOW, Some("rel"), risky(&["t-1", "t-2"]));
    let all: Vec<_> = list(&board).iter().map(|one| one.back.len()).collect();
    assert_eq!(all, [0, 1, 0, 1], "от эпика остаётся только неоткаченное");
}

#[test]
fn a_blinking_check_is_offered_as_a_task_until_it_has_one() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    let fell = t("2026-12-22T01:00:00Z");
    let tail = "FAIL cart_sum 12ms";
    let repeated = Case::Repeated { fell, line: tail.into() };
    add(&board, NOW, Some("t-1"), repeated);
    assert!(list(&board)[0].back.is_empty(), "список мигнувших очистили: заводить не о чем");

    board.add_flaky(&Flaky { at: fell, issue: "t-1".into(), tail: tail.into() }).unwrap();
    let one = &list(&board)[0];
    assert_eq!((one.back[0].what, commands(one)), (What::Flaky, vec!["bdvr flaky --task t-1"]));
    assert_eq!(one.why, tail);

    board.put(&flaky::note(&flaky::keys(tail)[0]), &"t-9").unwrap();
    assert!(list(&board)[0].back.is_empty());
}

#[test]
fn checks_of_one_task_are_filed_once_each_with_every_time_they_fell() {
    let fell = |at: &str, issue: &str, tail: &str| Flaky { at: t(at), issue: issue.into(), tail: tail.into() };
    let all = [
        fell("2026-12-22T01:00:00Z", "t-1", "FAIL cart_sum 12ms"),
        fell("2026-12-22T02:00:00Z", "t-2", "FAIL cart_sum 7ms"),
        fell("2026-12-22T03:00:00Z", "t-1", "FAIL cart_sum 9ms"),
        fell("2026-12-22T03:30:00Z", "t-1", "FAIL login_page 9ms"),
    ];
    let new = flaky::unfiled(&all, "t-1", |_| false);
    assert_eq!(new.iter().map(|r| r.seen.len()).collect::<Vec<_>>(), [3, 1]);
    assert!(new[0].seen.iter().any(|(_, issue, _)| issue == "t-2"), "{:?}", new[0]);
    assert_eq!(flaky::unfiled(&all, "t-1", |key| key == new[0].key).len(), 1);
    assert!(flaky::unfiled(&all, "t-3", |_| false).is_empty());
}

#[test]
fn another_answer_is_offered_only_while_the_agent_takes_it() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    let asked = t("2026-12-22T01:00:00Z");
    let case = Case::Answered { question: "цвет?".into(), advised: Some("синий".into()), asked, waited: 1800 };
    add(&board, NOW, Some("t-1"), case);
    let one = &list(&board)[0];
    assert!(one.back.is_empty() && one.what.contains("синий") && one.why.contains("30 минут"), "{one:?}");

    let mut queue = Queue::new(Target::Project, t(NOW));
    queue.parked = vec![Parked { why: Why::Question { text: "а размер?".into() }, ..parked("t-1", NOW) }];
    assert!(Engine::new(queue.clone()).takes_answer("t-1"));
    board.save(&queue).unwrap();
    assert_eq!(list(&board)[0].back[0].what, What::Answer);

    // Отправленный, но ещё не прочитанный очередью ответ: второй не предлагают.
    board.demand(&Demand::Answer { issue: "t-1".into(), text: "синий".into() }).unwrap();
    assert!(list(&board)[0].back.is_empty());
}

#[test]
fn the_digest_names_the_decisions_and_the_way_back() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    spans(&board, "t-1", &[("c1", None)]);
    add(&board, "2026-12-20T01:00:00Z", Some("t-0"), merged("rel", "c0"));
    add(&board, NOW, Some("t-1"), merged("rel", "c1"));
    add(&board, NOW, None, Case::AfterLimit { until: t(NOW) });
    let d = bdvr::digest::collect(&board, t("2026-12-21T18:00:00Z"), t("2026-12-22T08:00:00Z"), false).unwrap();
    let said = words::digest(&d);
    assert!(said.contains("Решила сама:") && said.contains("вернуть: bdvr revert t-1 --base rel"), "{said}");
    assert!(said.contains("вся очередь — продолжила после сброса лимита") && !said.contains("t-0"), "{said}");
    let json: serde_json::Value = serde_json::from_str(&d.json().unwrap()).unwrap();
    let (first, second) = (&json["decided"][0], &json["decided"][1]);
    assert_eq!((&first["case"], &first["issue"]), (&"merged".into(), &"t-1".into()));
    assert_eq!(first["back"][0]["command"], "bdvr revert t-1 --base rel");
    assert_eq!((&first["back"][0]["what"], &first["back"][0]["base"]), (&"revert".into(), &"rel".into()));
    assert_eq!((&second["case"], &second["back"]), (&"after_limit".into(), &serde_json::json!([])));
}

#[test]
fn an_id_cannot_add_a_command_to_the_way_back() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    let id = "t-1;touch x";
    spans(&board, id, &[("c1", None)]);
    add(&board, NOW, Some(id), merged("rel", "c1"));
    assert_eq!(commands(&list(&board)[0]), ["bdvr revert 't-1;touch x' --base rel"]);
}
