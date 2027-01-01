//! «Если бы так было последние 7 ночей»: счёт зовов по доске и журналу, без Claude.

use std::path::Path;

use bdvr::board::Board;
use bdvr::engine::{Parked, Pause, Why, Words};
use bdvr::finish::Flaw;
use bdvr::kinds::{Before, Kind, Rule, Rules};
use bdvr::model::Issue;
use bdvr::revert::{self, Span};
use bdvr::spans::{self, Mark, Phase};
use bdvr::whatif::{self, Fix, WhatIf};
use bdvr::words;
use jiff::{Timestamp, ZonedDateTime};
use serde_json::json;
use tempfile::TempDir;

/// Четверг, 24-е: седьмая ночь ещё идёт.
const NOW: &str = "2026-12-24T14:21:00Z";

fn t(s: &str) -> Timestamp {
    s.parse().unwrap()
}

fn open(dir: &TempDir) -> Board {
    Board::open(dir.path(), Path::new("/p/shop")).unwrap()
}

fn issue(id: &str, labels: &[&str]) -> Issue {
    serde_json::from_value(json!({"id": id, "title": format!("Задача {id}"), "status": "closed", "labels": labels}))
        .unwrap()
}

fn rules(named: &[(Kind, Rule)]) -> Rules {
    let mut rules = Rules::default();
    named.iter().for_each(|(kind, rule)| rules.set(*kind, *rule));
    rules
}

const CODE: Rule = Rule { code: true, check: false, accept: false, merge: false, answer: None };
const CHECK: Rule = Rule { code: false, check: true, accept: false, merge: false, answer: None };
const MERGE: Rule = Rule { code: false, check: false, accept: false, merge: true, answer: None };

fn waited(board: &Board, issue: &str, at: &[&str]) {
    let key = spans::note(issue);
    let mut marks: Vec<Mark> = board.note(&key).unwrap().unwrap_or_default();
    for at in at {
        spans::push(&mut marks, t(at), Phase::Human);
        spans::push(&mut marks, t(at), Phase::Works);
    }
    board.put(&key, &marks).unwrap();
    // Отметок без записей в ленте не бывает: по ней задачу и находят.
    said(board, issue, NOW, "сессия запущена");
}

fn said(board: &Board, issue: &str, at: &str, text: &str) {
    board.tell(t(at), Some(issue), text).unwrap();
}

fn parked(why: Why) -> String {
    words::parked(&Parked { issue: "a".into(), session: None, since: t(NOW), why, words: Words::GoOn })
}

/// Задача встала перед слиянием и ждала человека.
fn held(board: &Board, issue: &str, at: &str) {
    held_before(board, issue, at, Before::Merge);
}

fn held_before(board: &Board, issue: &str, at: &str, before: Before) {
    waited(board, issue, &[at]);
    said(board, issue, at, &parked(Why::Check { flaw: Flaw::Held { mark: "c".into(), before }, repeated: false }));
}

fn ran(board: &Board, issue: &str, from: &str, to: &str) {
    board.started(&format!("s-{issue}"), issue, t(from)).unwrap();
    let mut marks: Vec<Mark> = board.note(&spans::note(issue)).unwrap().unwrap_or_default();
    spans::push(&mut marks, t(from), Phase::Works);
    board.put(&spans::note(issue), &marks).unwrap();
    said(board, issue, to, &format!("{} за 1 мин", words::DONE));
}

fn count(board: &Board, issues: &[Issue], rules: &Rules) -> WhatIf {
    let now: ZonedDateTime = t(NOW).to_zoned_datetime(jiff::tz::TimeZone::UTC);
    whatif::what_if(&whatif::history(board, issues).unwrap(), rules, false, &now)
}

/// Что по ночам: день месяца, позвала бы, звала.
fn nights(all: &WhatIf) -> Vec<(i8, usize, usize)> {
    all.nights.iter().map(|n| (n.day.day(), n.would, n.actual)).collect()
}

#[test]
fn an_empty_board_has_no_nights() {
    let dir = TempDir::new().unwrap();
    let all = count(&open(&dir), &[], &Rules::default());
    assert_eq!(all, WhatIf::default());
    assert_eq!(words::whatif_seen(0).unwrap(), "Истории ещё нет: считать не по чему.");
}

#[test]
fn a_journal_without_time_marks_is_not_counted() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    said(&board, "a", "2026-12-23T10:00:00Z", "сделана за 1 мин");
    board.tell(t("2026-12-23T11:00:00Z"), None, "очередь стоит: все задачи закрыты").unwrap();
    assert!(count(&board, &[], &Rules::default()).nights.is_empty());
}

#[test]
fn a_night_is_from_evening_to_evening_and_only_known_ones_are_counted() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    // 21-го в 19:00 — уже ночь 22-го; 22-го в 02:00 — та же; 23-го тихо.
    waited(&board, "a", &["2026-12-21T19:00:00Z", "2026-12-22T02:00:00Z", "2026-12-24T09:00:00Z"]);
    let all = count(&board, &[], &Rules::default());
    assert_eq!(nights(&all), [(22, 2, 2), (23, 0, 0), (24, 1, 1)]);
    assert_eq!((all.would(), all.actual()), (3, 3));
    assert_eq!(words::whatif_seen(all.nights.len()).unwrap(), "Данные есть только за 3 из 7 ночей.");
}

#[test]
fn older_history_is_cut_to_seven_nights() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    waited(&board, "a", &["2026-12-01T09:00:00Z", "2026-12-17T17:00:00Z", "2026-12-18T09:00:00Z"]);
    let all = count(&board, &[], &Rules::default());
    assert_eq!(all.nights.iter().map(|n| n.day.day()).collect::<Vec<_>>(), [18, 19, 20, 21, 22, 23, 24]);
    assert_eq!(all.actual(), 1);
    assert_eq!(words::whatif_seen(7), None);
}

#[test]
fn a_standing_queue_is_a_call_but_the_persons_pause_is_not() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    waited(&board, "a", &["2026-12-23T09:00:00Z"]);
    let told = |why: &Pause| {
        let text = format!("{}{}", words::QUEUE_STANDS, words::pause(why));
        board.tell(t("2026-12-23T10:00:00Z"), None, &text).unwrap();
    };
    told(&Pause::NothingReady);
    told(&Pause::User);
    assert_eq!(nights(&count(&board, &[], &Rules::default()))[0], (23, 2, 2));
}

#[test]
fn an_agent_the_person_stopped_is_not_a_call() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    let stopped = format!("{}{}", words::QUEUE_STANDS, words::pause(&Pause::Stopped));
    board.tell(t("2026-12-23T09:00:00Z"), None, &stopped).unwrap();
    waited(&board, "a", &["2026-12-23T09:00:01Z"]);
    said(&board, "b", "2026-12-23T11:00:00Z", words::TAKEN);
    waited(&board, "b", &["2026-12-23T11:00:01Z"]);
    assert_eq!(count(&board, &[], &Rules::default()).actual(), 0);
}

#[test]
fn a_new_rule_adds_a_stop_and_a_dropped_one_takes_it_away() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    let issues = [issue("a", &["complexity:simple"]), issue("b", &["complexity:hard"])];
    // Простая прошла сама, сложная ждала слияния.
    ran(&board, "a", "2026-12-23T09:00:00Z", "2026-12-23T10:00:00Z");
    held(&board, "b", "2026-12-23T11:00:00Z");
    assert_eq!(nights(&count(&board, &issues, &rules(&[(Kind::Hard, MERGE)])))[0], (23, 1, 1));
    assert_eq!(nights(&count(&board, &issues, &rules(&[(Kind::Simple, MERGE)])))[0], (23, 1, 1));
    let both = rules(&[(Kind::Simple, CODE.join(MERGE)), (Kind::Hard, MERGE)]);
    assert_eq!(nights(&count(&board, &issues, &both))[0], (23, 3, 1));
    assert_eq!(nights(&count(&board, &issues, &Rules::default()))[0], (23, 0, 1));
}

#[test]
fn tasks_that_would_pass_and_were_fixed_later_are_named() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    let ids = ["plan", "merge", "reverted", "fine", "approved"];
    let issues = ids.map(|id| issue(id, &[]));
    // План вернули с замечанием.
    let shown = parked(Why::Plan { steps: vec!["шаг".into()], left: 3 });
    waited(&board, "plan", &["2026-12-23T09:00:00Z"]);
    said(&board, "plan", "2026-12-23T09:00:00Z", &shown);
    said(&board, "plan", "2026-12-23T09:05:00Z", words::REPLAN);
    // Остановленную вернули с замечанием, другую просто влили.
    held(&board, "merge", "2026-12-23T10:00:00Z");
    said(&board, "merge", "2026-12-23T10:05:00Z", words::ANSWERED);
    held(&board, "approved", "2026-12-23T10:00:00Z");
    said(&board, "approved", "2026-12-23T10:05:00Z", "разрешение принято: волью");
    ran(&board, "reverted", "2026-12-23T11:00:00Z", "2026-12-23T12:00:00Z");
    let span = Span { from: "a".into(), to: "b".into(), undone: Some("c".into()) };
    board.put(&revert::note("reverted"), &vec![span]).unwrap();
    ran(&board, "fine", "2026-12-23T11:00:00Z", "2026-12-23T12:00:00Z");

    let missed = |rules: &Rules| {
        let all = count(&board, &issues, rules);
        all.missed.into_iter().map(|m| (m.issue, m.title, m.fix)).collect::<Vec<_>>()
    };
    let named = |id: &str, fix| (id.to_owned(), format!("Задача {id}"), fix);
    assert_eq!(
        missed(&Rules::default()),
        [named("merge", Fix::Held(Before::Merge)), named("plan", Fix::Plan), named("reverted", Fix::Reverted)]
    );
    // Задача с остановкой мимо человека не проходит.
    assert!(missed(&rules(&[(Kind::Medium, MERGE)])).is_empty());
}

#[test]
fn stops_before_check_are_counted_by_their_own_rule() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    let issues = [issue("a", &[])];
    held_before(&board, "a", "2026-12-23T11:00:00Z", Before::Check);
    said(&board, "a", "2026-12-23T11:05:00Z", words::ANSWERED);
    let on = |rule| count(&board, &issues, &rules(&[(Kind::Medium, rule)]));
    assert_eq!(nights(&on(CHECK))[0], (23, 1, 1));
    assert!(on(CHECK).missed.is_empty());
    let merge = on(MERGE);
    assert_eq!((merge.would(), merge.actual()), (0, 1));
    let all = count(&board, &issues, &Rules::default());
    assert_eq!(all.missed[0].fix, Fix::Held(Before::Check));
    assert_eq!(words::whatif_fix(all.missed[0].fix), "проверка");
}

#[test]
fn a_bug_in_its_lines_is_a_fix_too() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    ran(&board, "a", "2026-12-23T09:00:00Z", "2026-12-23T10:00:00Z");
    let lesson = bdvr::lesson::Lesson { tasks: vec!["a".into()], ..Default::default() };
    board.put(&bdvr::lesson::note("bug"), &lesson).unwrap();
    let mut bug = issue("bug", &[]);
    bug.issue_type = "bug".into();
    let all = count(&board, &[issue("a", &[]), bug], &Rules::default());
    assert_eq!(all.missed.iter().map(|m| (m.issue.as_str(), m.fix)).collect::<Vec<_>>(), [("a", Fix::Bug)]);
}

#[test]
fn the_words_agree_with_numbers() {
    assert_eq!(words::whatif_would(21), "Позвала бы 21 раз");
    assert_eq!(words::whatif_actual(7, 22), "На самом деле за эти 7 ночей звала 22 раза.");
    assert_eq!(words::whatif_actual(1, 1), "На самом деле за эту 1 ночь звала 1 раз.");
    assert_eq!(words::whatif_missed(2), "Пропустила бы 2 задачи, которые вы потом правили:");
    assert_eq!(words::whatif_fix(Fix::Plan), "план");
}
