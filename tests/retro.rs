//! Уроки: какие свидетельства собирает программа и какие предложения она пропускает.

use std::collections::{BTreeMap, HashMap};

use bdvr::board::{Board, Flaky, Total};
use bdvr::journal::Spend;
use bdvr::lesson::{self, Lesson};
use bdvr::model::Issue;
use bdvr::rate::{self, Level};
use bdvr::retro::{self, Kind, Scope, Sign};
use bdvr::store::Comment;
use bdvr::study::{Cause, Output, Study, Turn};
use bdvr::words;
use jiff::Timestamp;
use serde_json::{Value, json};
use tempfile::TempDir;

fn t(at: &str) -> Timestamp {
    format!("2026-12-{at}:00Z").parse().unwrap()
}

fn issue(id: &str, parent: &str) -> Issue {
    let v = json!({"id": id, "title": id, "status": "closed", "parent": parent, "created_at": "2026-12-01T00:00:00Z"});
    serde_json::from_value(v).unwrap()
}

/// Задача от запуска до слияния: `tokens` и разбор её сессии.
fn done(board: &Board, id: &str, tokens: u64, study: Study) {
    let session = format!("s-{id}");
    board.started(&session, id, t("20T10:00")).unwrap();
    let total = Total { spend: Spend { input: tokens, ..Spend::default() }, study, ..Total::default() };
    board.measured(&session, &total, Some(t("20T11:00"))).unwrap();
    board.put(&rate::level_note(id), &Some(Level::Medium)).unwrap();
    board.tell(t("20T11:00"), Some(id), words::DONE).unwrap();
}

/// Эпик `shop` с задачей `shop.1`, где было всё, и задача `other` вне его.
fn board(dir: &TempDir) -> (Board, Vec<Issue>, HashMap<String, Vec<Comment>>) {
    let board = Board::open(&dir.path().join("boards"), dir.path()).unwrap();
    let study = Study {
        turns: vec![Turn { cause: Cause::NoReady, ..Turn::default() }],
        rereads: BTreeMap::from([("src/a.rs".to_owned(), 2)]),
        biggest: vec![
            Output { what: "cargo test".into(), chars: 12_000, request: 1 },
            Output { what: "ls".into(), chars: 10_000, request: 2 },
        ],
        ..Study::default()
    };
    done(&board, "shop.1", 900, study);
    for n in 0..5 {
        done(&board, &format!("other-{n}"), 100, Study::default());
    }
    let returned = |why: &str| format!("{}{why}", words::RETURNED);
    board.tell(t("20T10:20"), Some("shop.1"), &returned("конфликт с общей веткой")).unwrap();
    board.tell(t("20T10:30"), Some("shop.1"), &returned("не прошла проверка проекта: test cart FAILED")).unwrap();
    board.add_flaky(&Flaky { at: t("20T10:40"), issue: "shop.1".into(), tail: "test pay FAILED".into() }).unwrap();
    let said = |text: &str| Comment { at: t("20T10:10"), who: "агент".into(), text: text.into() };
    let comments = HashMap::from([
        ("shop.1".to_owned(), vec![said("PROBLEM: нет сети\nerror: timeout"), said("DECISION: так")]),
        ("other-0".to_owned(), vec![said("PROBLEM: чужая")]),
    ]);
    (board, vec![issue("shop", ""), issue("shop.1", "shop")], comments)
}

#[test]
fn collects_the_troubles_of_an_epic_without_a_model() {
    let dir = TempDir::new().unwrap();
    let (board, issues, comments) = board(&dir);
    let all = retro::collect(&board, &issues, &comments, &Scope::Epics(vec!["shop".into()])).unwrap();
    assert!(all.iter().all(|e| e.task == "shop.1"), "{all:?}");
    let has = |sign, part: &str| all.iter().any(|e| e.sign == sign && e.text.contains(part));
    assert!(has(Sign::Problem, "нет сети error: timeout"), "{all:?}");
    assert!(has(Sign::Returned, "конфликт с общей веткой") && has(Sign::Returned, "без READY"), "{all:?}");
    assert!(has(Sign::Check, "test cart FAILED") && has(Sign::Flaky, "test pay FAILED"), "{all:?}");
    assert!(has(Sign::Reread, "src/a.rs") && has(Sign::Long, "cargo test"), "{all:?}");
    assert!(!has(Sign::Long, "ls"), "ровно 10 тыс. — не длиннее: {all:?}");
    assert!(has(Sign::Dear, "900"), "вдвое дороже медианы: {all:?}");
    assert_eq!(all.len(), 8, "{all:?}");
    assert!(words::retro_list(&all).contains("Комментарии PROBLEM:\n- shop.1: нет сети"));
}

#[test]
fn a_period_leaves_out_what_happened_earlier() {
    let dir = TempDir::new().unwrap();
    let (board, issues, comments) = board(&dir);
    let all = retro::collect(&board, &issues, &comments, &Scope::Since(t("20T10:25"))).unwrap();
    let signs: Vec<Sign> = all.iter().map(|e| e.sign).collect();
    // Сессия кончилась позже этого времени: всё, что видно по её журналу, входит.
    assert_eq!(signs, [Sign::Returned, Sign::Check, Sign::Flaky, Sign::Reread, Sign::Long, Sign::Dear], "{all:?}");
    assert!(!all.iter().any(|e| e.sign == Sign::Problem || e.text.contains("конфликт")), "{all:?}");
    assert!(retro::collect(&board, &issues, &comments, &Scope::Since(t("21T00:00"))).unwrap().is_empty());
}

fn item(title: &str, kind: &str, place: &str, witnesses: &[&str], strength: &str) -> Value {
    json!({"title": title, "kind": kind, "mechanical": false, "place": place, "change": "что-то",
        "witnesses": witnesses, "strength": strength})
}

#[test]
fn keeps_only_new_proposals_with_a_witness() {
    let dir = TempDir::new().unwrap();
    let (board, issues, comments) = board(&dir);
    let evidence = retro::collect(&board, &issues, &comments, &Scope::Since(Timestamp::UNIX_EPOCH)).unwrap();
    let mut caught = item("Ловить программой", "rule", "CLAUDE.md: тесты", &["shop.1", "выдумка"], "weak");
    caught["mechanical"] = json!(true);
    let mut items = vec![
        caught,
        item("Без свидетеля", "tool", "a.sh", &[], "strong"),
        item("Чужой свидетель", "tool", "b.sh", &["нет-такой"], "strong"),
    ];
    items.extend((0..6).map(|n| item(&format!("Пункт {n}"), "tool", &format!("{n}.sh"), &["other-0"], "medium")));
    let answer = json!({"items": items});

    let first = retro::choose(answer.clone(), &evidence, &[]).unwrap();
    assert_eq!(first.len(), 5, "не больше пяти: {first:?}");
    assert!(first.iter().all(|i| i.title.starts_with("Пункт")), "сильные и средние раньше слабых: {first:?}");

    retro::keep(&board, &first, t("22T00:00")).unwrap();
    let shown = retro::shown(&board).unwrap();
    let second = retro::choose(answer.clone(), &evidence, &shown).unwrap();
    let titles: Vec<&str> = second.iter().map(|i| i.title.as_str()).collect();
    assert_eq!(titles, ["Пункт 5", "Ловить программой"], "показанное не повторяется");
    assert_eq!(second[1].kind, Kind::Check, "что ловит программа — проверка, а не правило");
    assert_eq!(second[1].witnesses, ["shop.1"]);
    assert_eq!(retro::last(&board).unwrap(), t("22T00:00"));
    assert!(retro::prompt(&evidence, &shown, "m").contains("- Пункт 0: tool 0.sh"));
    let criteria = first[0].description().lines().filter(|l| l.starts_with("- [ ] ")).count();
    assert!(criteria > 0, "без критериев очередь задачу отложит");

    // Новый разбор, даже пустой, не отнимает невзятого и не меняет номеров.
    retro::keep(&board, &second, t("23T00:00")).unwrap();
    retro::keep(&board, &[], t("24T00:00")).unwrap();
    assert_eq!(retro::kept(&board).unwrap(), [first.clone(), second.clone()].concat());

    // Прежняя версия оставляла только последний разбор: затёртое берётся из показанного.
    board.put("retro items", &second).unwrap();
    assert_eq!(retro::kept(&board).unwrap(), [second, first].concat());
}

#[test]
fn every_nth_epic_hands_over_the_epics_since_the_last_time() {
    let dir = TempDir::new().unwrap();
    let board = Board::open(&dir.path().join("boards"), dir.path()).unwrap();
    assert_eq!(retro::due(&board, "a", 0).unwrap(), None, "по умолчанию выключено");
    assert_eq!(retro::due(&board, "b", 2).unwrap(), None);
    assert_eq!(retro::due(&board, "c", 2).unwrap(), Some(vec!["b".to_owned(), "c".to_owned()]));
    assert_eq!(retro::due(&board, "d", 2).unwrap(), None);
}

#[test]
fn fixed_bugs_with_their_cause_are_evidence_and_a_shared_cause_wants_a_check() {
    let dir = TempDir::new().unwrap();
    let (board, mut issues, comments) = board(&dir);
    let before = retro::collect(&board, &issues, &comments, &Scope::Since(Timestamp::UNIX_EPOCH)).unwrap();
    assert!(!retro::prompt(&before, &[], "m").contains("why_no_check"), "без багов задание прежнее");
    for (id, tasks) in [("bug-1", vec!["shop.1".to_owned()]), ("bug-2", vec![])] {
        let mut bug = issue(id, "");
        bug.issue_type = "bug".into();
        issues.push(bug);
        let lesson = Lesson {
            at: t("21T00:00"),
            tasks,
            files: vec!["a.rs".into()],
            why: vec!["пустую корзину не проверяли".into()],
            ..Lesson::default()
        };
        board.put(&lesson::note(id), &lesson).unwrap();
    }
    let all = retro::collect(&board, &issues, &comments, &Scope::Since(t("20T23:00"))).unwrap();
    let texts: Vec<(&str, &str)> = all.iter().map(|e| (e.task.as_str(), e.text.as_str())).collect();
    assert_eq!(
        texts,
        [
            ("bug-1", "внесла shop.1; файлы: a.rs; причина: пустую корзину не проверяли"),
            ("bug-2", "кто внёс, не видно по истории; файлы: a.rs; причина: пустую корзину не проверяли"),
        ]
    );
    assert!(words::retro_list(&all).starts_with("Исправленные баги:\n- bug-1"));
    assert!(retro::prompt(&all, &[], "m").contains("why_no_check"));

    let rule = |place: &str, why: &str| {
        let mut v = item(place, "rule", place, &["bug-1", "bug-2"], "strong");
        v["why_no_check"] = json!(why);
        v
    };
    let answer = json!({"items": [rule("a", " "), rule("b", "это вопрос вкуса")]});
    let items = retro::choose(answer, &all, &[]).unwrap();
    assert_eq!([items[0].kind, items[1].kind], [Kind::Check, Kind::Rule]);
    assert!(words::retro_item(2, &items[1]).contains("это вопрос вкуса"));
    assert!(items[1].description().contains("это вопрос вкуса"));
}
