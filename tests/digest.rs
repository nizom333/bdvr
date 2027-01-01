//! Утренняя сводка: собирается по одной доске, даже когда очередь уже забыта.

use std::fs;
use std::path::Path;
use std::process::Command;

use bdvr::board::{Board, Total};
use bdvr::bug::Secret;
use bdvr::digest::{self, Landed, Lines, Look, Share, State, Stint, Track, Tries, Week};
use bdvr::engine::{Parked, Pause, Queue, Why, Words};
use bdvr::forecast::{Took, Usual};
use bdvr::forest::Target;
use bdvr::journal::Spend;
use bdvr::leak::{self, Leak};
use bdvr::pace::{Limits, Span as Window_, Window};
use bdvr::rate::{self, Level};
use bdvr::revert::{self, Span};
use bdvr::review::Place;
use bdvr::spans::{self, Mark, Phase, Stage};
use bdvr::study::{self, Purpose, Study};
use bdvr::work::Work;
use bdvr::{summary, words};
use jiff::{Timestamp, ZonedDateTime};
use tempfile::TempDir;

const EVENING: &str = "2026-12-21T18:00:00Z";
const MORNING: &str = "2026-12-22T08:00:00Z";

fn t(s: &str) -> Timestamp {
    s.parse().unwrap()
}

fn open(dir: &TempDir) -> Board {
    Board::open(dir.path(), Path::new("/p/shop")).unwrap()
}

fn total(tokens: u64) -> Total {
    Total { spend: Spend { input: tokens, micros: tokens / 10, ..Spend::default() }, ..Total::default() }
}

fn span(from: &str, to: &str) -> Span {
    Span { from: from.repeat(40), to: to.repeat(40), undone: None }
}

/// Задачу делали с `from` до `to` и влили.
fn done(board: &Board, issue: &str, title: &str, from: &str, to: &str, tokens: u64) {
    digest::titled(board, issue, title).unwrap();
    let session = format!("s-{issue}");
    board.started(&session, issue, t(from)).unwrap();
    board.measured(&session, &total(tokens), Some(t(to))).unwrap();
    board.tell(t(to), Some(issue), &format!("{} за 1 мин", words::DONE)).unwrap();
}

fn night(board: &Board, running: bool) -> digest::Digest {
    digest::collect(board, t(EVENING), t(MORNING), running).unwrap()
}

#[test]
fn the_night_is_told_after_the_queue_is_forgotten() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    board.save(&Queue::new(Target::Epic("shop-pay".into()), t(EVENING))).unwrap();
    done(&board, "shop-0", "Вчерашняя", "2026-12-21T10:00:00Z", "2026-12-21T11:00:00Z", 900);
    done(&board, "shop-1", "Схема", "2026-12-21T20:00:00Z", "2026-12-21T20:30:00Z", 5_000);
    // Начата до вечера, кончилась ночью: доска знает только итог сессии.
    done(&board, "shop-2", "Вход\u{1b}[31m", "2026-12-21T17:00:00Z", "2026-12-21T19:00:00Z", 7_000);
    board.reviewed("shop-pay", total(300).spend, t("2026-12-22T01:00:00Z")).unwrap();
    board.rated(total(40).spend, t("2026-12-21T19:30:00Z")).unwrap();
    digest::titled(&board, "shop-pay", "Оплата").unwrap();
    let range = ("a".repeat(40), "c".repeat(40));
    let at = t("2026-12-22T01:05:00Z");
    digest::landed(&board, Landed { at, name: "shop-pay".into(), base: "develop".into(), range }).unwrap();
    board.clear().unwrap();

    let d = night(&board, false);
    assert_eq!(d.queue, State::None);
    let merged: Vec<_> = d.merged.iter().map(|m| (m.issue.as_str(), m.title.as_str(), m.seconds)).collect();
    assert_eq!(merged, [("shop-1", "Схема", 1800), ("shop-2", "Вход[31m", 7200)]);
    assert_eq!((d.landed[0].name.as_str(), d.landed[0].title.as_str()), ("shop-pay", "Оплата"));
    assert_eq!((d.spent.tokens, d.spent.review, d.spent.rating), (12_340, 300, 40));
    let tasks: Vec<_> = d.spent.tasks.iter().map(|c| (c.issue.as_str(), c.tokens)).collect();
    assert_eq!(tasks, [("shop-2", 7_000), ("shop-1", 5_000), ("shop-pay", 300)]);
    let said = words::digest(&d);
    assert!(said.contains("shop-pay «Оплата» → develop") && said.contains("«Схема», 30 мин"), "{said}");
    assert!(said.contains("Потрачено 12 тыс. токенов, из них ревью 300, оценка задач 40; по прайсу API $"), "{said}");
}

/// Уведомление могли и пропустить, а очередь из-за этого не стоит.
#[test]
fn a_branch_with_a_key_is_told_until_it_goes_to_the_server() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    let tell = |at: &str, text: &str| board.tell(t(at), None, text).unwrap();
    let at = |path: &str| leak::Place::File { path: path.into(), line: 1, past: None };
    let found = ["pay.js", ".env"].map(|path| Leak { place: at(path), kind: Secret::Token });
    let held = |branch: &str| words::held(branch, "origin", &found);
    tell("2026-12-21T12:00:00Z", &held("вчерашняя"));
    tell("2026-12-21T20:00:00Z", &held("shop-pay-integration"));
    tell("2026-12-21T21:00:00Z", &held("rel"));
    tell("2026-12-21T21:30:00Z", &held("rel"));
    tell("2026-12-21T22:00:00Z", &held("develop"));
    // Общей ветки влитой спецификации уже нет: отправить её нельзя.
    let (at, range) = (t("2026-12-21T22:01:00Z"), ("a".repeat(40), "c".repeat(40)));
    digest::landed(&board, Landed { at, name: "shop-pay".into(), base: "develop".into(), range }).unwrap();
    let left = |d: &digest::Digest| d.held.iter().map(|h| h.command.clone()).collect::<Vec<_>>();
    let d = night(&board, false);
    assert_eq!(left(&d), ["git push origin rel", "git push origin develop"]);
    assert_eq!(d.held[1].branch, "develop");
    assert_eq!(d.held[1].places, ["pay.js:1 (ключ известного вида)", ".env:1 (ключ известного вида)"]);
    let said = words::digest(&d);
    assert!(said.contains("Не отправлено на сервер") && said.contains("git push origin develop"), "{said}");

    tell("2026-12-22T02:00:00Z", &words::sent("develop", "origin"));
    assert_eq!(left(&night(&board, false)), ["git push origin rel"]);
}

#[test]
fn a_wait_for_the_merge_written_by_the_former_program_is_read() {
    let old = r#"{"name":"shop","range":["a","b"],"rule":"ask"}"#;
    let held: digest::Landing = serde_json::from_str(old).unwrap();
    assert_eq!((held.name.as_str(), held.why), ("shop", None));
}

#[test]
fn what_stands_names_the_command_that_moves_it() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    let mut q = Queue::new(Target::Project, t(EVENING));
    let parked = |issue: &str, why| Parked {
        issue: issue.into(),
        session: Some("abc".into()),
        since: t("2026-12-20T00:00:00Z"),
        why,
        words: Words::GoOn,
    };
    q.parked = vec![
        parked("shop-1", Why::Question { text: "Какая\nвалюта?\u{1b}[2J".into() }),
        parked("shop-2", Why::Dialog),
        parked("shop-3", Why::Ended),
        parked("shop-4", Why::Limit { until: t(MORNING) }),
    ];
    q.pause = Some(Pause::Budget { spent: 5_000_000, limit: 5_000_000, day: true });
    board.save(&q).unwrap();
    let d = night(&board, false);
    assert_eq!(d.queue, State::Standing);
    let commands: Vec<_> = d.stuck.iter().map(|s| s.command.as_deref()).collect();
    assert_eq!(
        commands,
        [
            Some("bdvr answer shop-1 \"…\""),
            Some("claude attach abc"),
            Some("bdvr retry shop-3"),
            None,
            Some("bdvr resume --day-budget …"),
        ],
        "отложенное до вечера тоже ждёт"
    );
    let json = d.json().unwrap();
    assert!(json.contains("Какая валюта?[2J") && !json.contains("\\u001b"), "{json}");
    let whole = &serde_json::from_str::<serde_json::Value>(&json).unwrap()["stuck"][4];
    assert!(whole["issue"].is_null(), "{whole}");

    q.pause = None;
    board.save(&q).unwrap();
    assert_eq!(night(&board, false).stuck.last().unwrap().why, words::NOBODY);
    assert_eq!(night(&board, true).stuck.len(), 4, "очередь идёт — о ней говорить нечего");
}

#[test]
fn risky_code_is_named_with_its_diff_until_it_is_reverted() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    for issue in ["shop-1", "shop-2"] {
        done(&board, issue, "Вход", "2026-12-21T20:00:00Z", "2026-12-21T21:00:00Z", 10);
    }
    board.put(&rate::risk_note("shop-1"), &"high").unwrap();
    board.put(&rate::risk_note("shop-2"), &"low").unwrap();
    board.put(&revert::note("shop-1"), &vec![span("a", "b")]).unwrap();
    board.put(&revert::note("shop-2"), &vec![span("b", "c")]).unwrap();
    fs::create_dir_all(board.checks("shop-1")).unwrap();
    fs::write(board.checks("shop-1").join("touched"), "src/login.rs\ntests/login.rs\nREADME.md").unwrap();
    let place = |place: &str, why: &str| Place { place: place.into(), why: why.into() };
    let look = |places: Vec<Place>| Look {
        at: t("2026-12-22T01:00:00Z"),
        name: "shop-pay".into(),
        places,
        range: ("a".repeat(40), "d".repeat(40)),
    };
    digest::look(&board, look(vec![place("src/old.rs", "устарело")])).unwrap();
    let places = vec![place("src/login.rs:7", "вход"), place("db/моя схема.sql", "схема базы")];
    digest::look(&board, look(places)).unwrap();

    let d = night(&board, false);
    let read: Vec<_> = d.read.iter().map(|r| (r.issue.as_str(), r.files.join(","), r.command.as_str())).collect();
    assert_eq!(
        read,
        [
            ("shop-1", "src/login.rs".to_owned(), "git diff aaaaaaaaaaaa..bbbbbbbbbbbb"),
            ("shop-pay", "db/моя схема.sql".to_owned(), "git diff aaaaaaaaaaaa..dddddddddddd -- 'db/моя схема.sql'"),
        ],
        "об одном файле — один раз, прежняя просьба о той же работе забыта"
    );

    let undone = Span { undone: Some("e".repeat(40)), ..span("a", "b") };
    board.put(&revert::note("shop-1"), &vec![undone]).unwrap();
    let d = night(&board, false);
    assert!(d.merged[0].reverted && d.read.iter().all(|r| r.issue != "shop-1"), "{d:?}");
}

#[test]
fn an_empty_night_is_said_so() {
    let dir = TempDir::new().unwrap();
    let d = night(&open(&dir), false);
    assert!(d.quiet());
    let said = words::digest(&d);
    assert!(said.contains("очереди сейчас нет") && said.contains("ничего не было"), "{said}");
}

#[test]
fn the_start_is_local_time() {
    let now: ZonedDateTime = "2026-12-22T09:00:00+05:00[Asia/Tashkent]".parse().unwrap();
    let since = |text| digest::since(text, &now).map(|at| at.to_string());
    assert_eq!(since(None).unwrap(), "2026-12-21T13:00:00Z", "вчера в 18:00 по Ташкенту");
    assert_eq!(since(Some("07:30")).unwrap(), "2026-12-22T02:30:00Z");
    assert_eq!(since(Some("22:00")).unwrap(), "2026-12-21T17:00:00Z", "сегодня 22:00 ещё не было");
    assert_eq!(since(Some("2026-12-20")).unwrap(), "2026-12-19T19:00:00Z");
    assert_eq!(since(Some("2026-12-20 12:00")).unwrap(), "2026-12-20T07:00:00Z");
    for bad in ["вчера", "2026-12-23", "", "26-12-20", "226-12-20", "26-12-20 12:00"] {
        assert!(since(Some(bad)).is_err(), "{bad}");
    }
}

fn mark(board: &Board, issue: &str, marks: &[(&str, Phase)]) {
    let marks: Vec<Mark> = marks.iter().map(|&(at, phase)| Mark { at: t(at), phase }).collect();
    board.put(&spans::note(issue), &marks).unwrap();
}

#[test]
fn a_finished_queue_leaves_its_result_on_the_board() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    assert_eq!(digest::past(&board), None, "очереди ни разу не было");

    let mut q = Queue::new(Target::Epic("shop-pay".into()), t(EVENING));
    q.done = vec!["shop-1".into(), "shop-2".into()];
    digest::titled(&board, "shop-pay", "Оплата").unwrap();
    done(&board, "shop-0", "До очереди", "2026-12-21T10:00:00Z", "2026-12-21T11:00:00Z", 900);
    done(&board, "shop-1", "Схема", "2026-12-21T20:00:00Z", "2026-12-21T20:30:00Z", 5_000);
    mark(&board, "shop-1", &[("2026-12-21T20:20:00Z", Phase::Checks), ("2026-12-21T20:30:00Z", Phase::Closed)]);
    board
        .tell(
            t("2026-12-21T21:00:00Z"),
            Some("shop-2"),
            &format!("{}не прошла проверка проекта: cargo test", words::RETURNED),
        )
        .unwrap();
    done(&board, "shop-2", "Вход", "2026-12-21T20:40:00Z", "2026-12-21T21:10:00Z", 7_000);
    mark(&board, "shop-2", &[("2026-12-21T21:00:00Z", Phase::Human), ("2026-12-21T21:10:00Z", Phase::Closed)]);
    let range = ("a".repeat(40), "c".repeat(40));
    let at = t("2026-12-21T22:00:00Z");
    let places = vec![Place { place: "src/pay.rs".into(), why: "деньги".into() }];
    digest::look(&board, Look { at, name: "shop-pay".into(), places, range: range.clone() }).unwrap();
    digest::landed(&board, Landed { at, name: "shop-pay".into(), base: "develop".into(), range }).unwrap();

    digest::finished(&board, &q, Some("bdvr-shop-pay".into()), t(MORNING)).unwrap();
    board.clear().unwrap();
    let past = digest::past(&board).unwrap();
    assert_eq!((past.name.as_str(), past.title.as_str()), ("shop-pay", "Оплата"));
    assert_eq!((past.tasks, past.first_try, past.tokens), (2, 1, 12_000));
    assert_eq!(past.steps, [(Phase::Works, 2400), (Phase::Checks, 600), (Phase::Human, 600)]);
    assert_eq!(past.into.as_deref(), Some("develop"));
    assert_eq!(past.read.len(), 1);
    assert_eq!(
        (past.read[0].files.as_slice(), past.read[0].why.as_str()),
        (["src/pay.rs".to_owned()].as_slice(), "деньги")
    );

    // Следующая очередь не запустила ничего: прежний итог уже не о ней.
    digest::finished(&board, &Queue::new(Target::Project, t(MORNING)), None, t(MORNING)).unwrap();
    assert_eq!(digest::past(&board), None);
    board.put("past", &"мусор").unwrap();
    assert_eq!(digest::past(&board), None, "испорченная запись не мешает");
}

#[test]
fn like_tasks_are_counted_from_five() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    for n in 1..=5 {
        assert!(summary::typical(&board).unwrap().0.is_empty(), "похожих меньше пяти");
        let id = format!("shop-{n}");
        let to = format!("2026-12-21T10:{:02}:00Z", n * 10);
        board.put(&rate::level_note(&id), &Some(Level::Medium)).unwrap();
        done(&board, &id, "Задача", "2026-12-21T10:00:00Z", &to, n * 1_000);
    }
    let (like, _) = summary::typical(&board).unwrap();
    assert_eq!(like.len(), 1);
    assert_eq!((like[0].level, like[0].secs, like[0].tokens), (Level::Medium, (1200, 2400), Some(3_000)));
}

#[test]
fn the_usual_time_is_the_median_of_code_and_checks_without_sleep_and_waiting() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    assert_eq!(summary::typical(&board).unwrap().1, Usual::default());
    board.put(spans::SLEEPS, &[(t("2026-12-21T10:02:00Z"), t("2026-12-21T10:05:00Z"))]).unwrap();
    // Простая: 7 минут кода, из них 3 проспали, 10 ждали человека, 4 проверок и 1 слияния.
    let marks = [("10:00", Phase::Works), ("10:07", Phase::Human), ("10:17", Phase::Checks), ("10:21", Phase::Merge)];
    let marks = marks.map(|(at, phase)| (format!("2026-12-21T{at}:00Z"), phase));
    let marks: Vec<_> = marks.iter().map(|(at, phase)| (at.as_str(), *phase)).collect();
    board.put(&rate::level_note("shop-1"), &Some(Level::Simple)).unwrap();
    done(&board, "shop-1", "Задача", "2026-12-21T10:00:00Z", "2026-12-21T10:22:00Z", 1);
    mark(&board, "shop-1", &marks);
    let stages = |name: &str, all: &[(&str, Option<Stage>)]| {
        let all: Vec<_> = all.iter().map(|&(at, stage)| (t(&format!("2026-12-21T{at}:00Z")), stage)).collect();
        board.put(&spans::stages(name), &all).unwrap();
    };
    stages("a", &[("11:00", Some(Stage::Review)), ("11:02", Some(Stage::Run)), ("11:07", None)]);
    // Идущий этап ещё ничего не говорит.
    stages("b", &[("12:00", Some(Stage::Review)), ("12:06", Some(Stage::Run))]);

    let (_, usual) = summary::typical(&board).unwrap();

    let took = Took { code: 4 * 60, program: 5 * 60 };
    let tasks = [(Some(Level::Simple), took)].into();
    assert_eq!(usual, Usual { tasks, review: Some(4 * 60), run: Some(5 * 60) });
}

#[test]
fn what_was_done_beyond_the_task_is_in_the_digest_and_keeps_the_risky_places() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    let range = ("a".repeat(40), "c".repeat(40));
    let one = |place: &str, why: &str| Look {
        at: t(MORNING),
        name: "shop-pay".into(),
        places: vec![Place { place: place.into(), why: why.into() }],
        range: range.clone(),
    };
    // Риск и лишнее в одном файле — разные сведения, и одно другого не стирает.
    digest::beyond(&board, one("src/pay.rs:3", "сверх задачи: новый ключ")).unwrap();
    digest::beyond(&board, one("src/pay.rs:9", "сверх задачи: письмо клиенту")).unwrap();
    digest::look(&board, one("src/pay.rs:1", "деньги")).unwrap();
    let why: Vec<_> = night(&board, false).read.into_iter().map(|r| r.why).collect();
    assert_eq!(why, ["деньги", "сверх задачи: новый ключ", "сверх задачи: письмо клиенту"]);
}

#[test]
fn plans_are_named_apart_in_the_spend_of_the_night() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    done(&board, "shop-1", "Схема", "2026-12-21T20:00:00Z", "2026-12-21T20:30:00Z", 5_000);
    assert!(!words::digest(&night(&board, false)).contains("планы"));
    board.planned("shop-1", total(2_000).spend, t("2026-12-21T20:01:00Z")).unwrap();
    let said = words::digest(&night(&board, false));
    assert!(said.contains("Потрачено 7 тыс. токенов") && said.contains("планы 2 тыс."), "{said}");
}

fn at(time: &str) -> Timestamp {
    t(&format!("2026-12-21T{time}:00Z"))
}

fn track(issue: &str, from: &str, marks: &[(&str, Phase)]) -> Track {
    let marks = marks.iter().map(|&(time, phase)| Mark { at: at(time), phase }).collect();
    Track { issue: issue.into(), whole: false, from: at(from), marks }
}

fn told(stints: &[Stint]) -> Vec<(String, Phase, String)> {
    let hm = |t: Timestamp| t.to_string()[11..16].to_owned();
    stints.iter().map(|s| (s.issue.clone(), s.phase, format!("{}-{}", hm(s.from), hm(s.to)))).collect()
}

fn row(issue: &str, phase: Phase, time: &str) -> (String, Phase, String) {
    (issue.into(), phase, time.into())
}

#[test]
fn tasks_take_the_first_free_place_and_a_person_is_apart() {
    use Phase::{Checks, Closed, Human, Limit, Works};
    let tracks = [
        track("a", "20:00", &[("20:30", Checks), ("20:40", Closed)]),
        track("b", "20:10", &[("20:20", Human), ("20:50", Works), ("21:00", Closed)]),
        track("c", "20:40", &[("20:45", Limit), ("21:30", Closed)]),
    ];
    let sleeps = [(at("20:50"), at("20:55"))];
    let (places, waited) = digest::seats(&tracks, &sleeps, at("20:05"), at("22:00"), at("22:00"));
    assert_eq!(places.len(), 2);
    // «c» начата, когда «a» освободила место; сон вырезан.
    assert_eq!(
        told(&places[0]),
        [
            row("a", Works, "20:05-20:30"),
            row("a", Checks, "20:30-20:40"),
            row("c", Works, "20:40-20:45"),
            row("c", Limit, "20:45-20:50"),
            row("c", Limit, "20:55-21:30"),
        ]
    );
    // «b», пока ждала человека, место не держала.
    assert_eq!(told(&places[1]), [row("b", Works, "20:10-20:20"), row("b", Works, "20:55-21:00")]);
    assert_eq!(told(&waited), [row("b", Human, "20:20-20:50")]);
}

#[test]
fn what_the_board_does_not_know_is_empty_not_zero() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    // Сделана по ленте, а ни сессий, ни отметок о ней нет.
    board.tell(at("20:00"), Some("shop-1"), words::DONE).unwrap();
    let d = night(&board, false);
    assert_eq!((d.merged[0].lines, d.first_try, d.week), (None, None, None));
    assert!(d.places.is_empty() && d.waited.is_empty() && d.purposes.is_empty());
    let json = d.json().unwrap();
    assert!(json.contains("\"first_try\": null") && json.contains("\"week\": null"), "{json}");
}

#[test]
fn the_places_the_purposes_and_the_first_try_stay_after_all_is_done() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    board.save(&Queue::new(Target::Epic("shop-pay".into()), t(EVENING))).unwrap();
    done(&board, "shop-1", "Схема", "2026-12-21T20:00:00Z", "2026-12-21T20:30:00Z", 5_000);
    let spent = |tokens| study::Spent { tokens, ..study::Spent::default() };
    let purposes = [(Purpose::Edit, spent(3_000)), (Purpose::Test, spent(1_000))].into();
    let total = Total { study: Study { purposes, ..Study::default() }, ..total(5_000) };
    board.measured("s-shop-1", &total, Some(at("20:30"))).unwrap();
    mark(&board, "shop-1", &[("2026-12-21T20:00:00Z", Phase::Works), ("2026-12-21T20:30:00Z", Phase::Closed)]);
    let stages = vec![(at("21:00"), Some(Stage::Run)), (at("21:10"), None)];
    board.put(&spans::stages("shop-pay"), &stages).unwrap();
    board.reviewed("shop-pay", Spend::default(), at("21:00")).unwrap();
    board.clear().unwrap();

    let d = night(&board, false);
    assert_eq!(d.places.len(), 1);
    assert_eq!(
        told(&d.places[0]),
        [row("shop-1", Phase::Works, "20:00-20:30"), row("shop-pay", Phase::Checks, "21:00-21:10")]
    );
    assert_eq!((d.places[0][0].title.as_str(), d.places[0][0].whole, d.places[0][1].whole), ("Схема", false, true));
    assert_eq!(
        d.purposes,
        [
            Share { purpose: Purpose::Edit, tokens: 3_000, permille: 750 },
            Share { purpose: Purpose::Test, tokens: 1_000, permille: 250 },
        ]
    );
    assert_eq!(d.first_try, Some(Tries { first: 1, of: 1 }));
}

#[test]
fn the_week_of_the_subscription_is_told_for_one_account() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    let read = |time: &str, account: &str, used: f64| {
        let week = Window { span: Window_::Week, model: None, used, resets: t("2026-12-27T00:00:00Z") };
        digest::week_read(&board, t(time), account, &Limits(vec![week])).unwrap();
    };
    read("2026-12-21T09:00:00Z", "main", 10.0);
    assert_eq!(night(&board, false).week, None, "за ночь не снимали");
    read("2026-12-21T17:50:00Z", "main", 44.0);
    read("2026-12-21T21:00:00Z", "other", 5.0);
    read("2026-12-21T22:00:00Z", "main", 50.0);
    read("2026-12-22T02:00:00Z", "main", 61.4);
    read("2026-12-22T09:00:00Z", "main", 70.0);
    assert_eq!(night(&board, false).week, Some(Week { from: 44, to: 61 }));
}

#[test]
fn lines_of_every_merged_task_come_from_the_project() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    let project = TempDir::new().unwrap();
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(project.path())
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}");
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    let commit = |file: &str, text: &str| {
        fs::write(project.path().join(file), text).unwrap();
        git(&["add", file]);
        git(&["commit", "-qm", file]);
        git(&["rev-parse", "HEAD"])
    };
    git(&["init", "-q"]);
    let start = commit("a", "1\n2\n3\n");
    let first = commit("a", "1\n4\n5\n");
    let second = commit("b", "x\0");
    // Третьей коммита в проекте уже нет, у четвёртой не записано слияния.
    let gone = "f".repeat(40);
    for (issue, from, to) in [("shop-1", &start, &first), ("shop-2", &first, &second), ("shop-3", &second, &gone)] {
        let span = Span { from: from.clone(), to: to.clone(), undone: None };
        board.put(&revert::note(issue), &vec![span]).unwrap();
    }
    for issue in ["shop-1", "shop-2", "shop-3", "shop-4"] {
        board.tell(at("20:00"), Some(issue), words::DONE).unwrap();
    }
    let mut merged = night(&board, false).merged;
    let work =
        Work { project: project.path().to_owned(), into: String::new(), base: None, agreed: None, build: vec![] };
    digest::lines(&board, &work, &mut merged).unwrap();
    let lines: Vec<_> = merged.iter().map(|m| m.lines).collect();
    let some = |added, removed| Some(Lines { added, removed });
    assert_eq!(lines, [some(2, 2), some(0, 0), None, None]);
}

#[test]
fn a_queue_nobody_leads_stops_the_work_but_not_the_wait_for_a_person() {
    use Phase::{Human, Works};
    let tracks = [track("a", "20:00", &[("20:05", Works)]), track("b", "20:00", &[("20:10", Human)])];
    let (places, waited) = digest::seats(&tracks, &[], at("20:00"), at("23:00"), at("21:00"));
    assert_eq!(told(&places[0]), [row("a", Works, "20:00-21:00")]);
    assert_eq!(told(&waited), [row("b", Human, "20:10-23:00")]);
}
