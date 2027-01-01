//! Доска: очередь пишет, экран читает, каждый через своё подключение.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::thread;
use std::time::Duration;

use bdvr::board::{self, Board, Delay, Demand, Flaky, Run, Sum, Total};
use bdvr::engine::{Cost, Parked, Pause, Queue, Raise, Why};
use bdvr::finish::{Flaw, Proof};
use bdvr::forest::Target;
use bdvr::journal::Spend;
use bdvr::rate::{self, Level};
use bdvr::spans::{self, Mark, Phase};
use bdvr::study::{Cause, Part, Purpose, Spent, Study, Turn};
use bdvr::summary::{self, Reason};
use bdvr::words;
use jiff::Timestamp;
use tempfile::TempDir;

fn t(s: &str) -> Timestamp {
    s.parse().unwrap()
}

fn open(dir: &TempDir) -> Board {
    Board::open(dir.path(), Path::new("/p/shop")).unwrap()
}

#[test]
fn done_line_says_when_the_task_outgrew_one_session() {
    let run = |session: &str, peak, compactions| Run {
        session: session.into(),
        issue: "shop-1".into(),
        started: t("2026-12-21T00:00:00Z"),
        ended: None,
        total: Total { compactions, study: Study { peak, ..Study::default() }, ..Total::default() },
    };
    let done = |runs: &[Run]| words::done(None, &runs.iter().collect::<Sum>());
    assert!(!done(&[run("a", 100_000, 0)]).contains("велика"), "ровно порог — ещё не выше");
    let big = done(&[run("a", 165_500, 0), run("b", 20_000, 0)]);
    assert!(big.ends_with(" · контекст до 166 тыс.: задача была велика"), "{big}");
    let squeezed = done(&[run("a", 90_000, 1)]);
    assert!(squeezed.ends_with(" · контекст до 90 тыс.: задача была велика"), "{squeezed}");
    assert!(!done(&[run("review a", 165_500, 1)]).contains("велика"), "взгляд со стороны — не размер задачи");
}

#[test]
fn both_sides_see_the_same() {
    let dir = TempDir::new().unwrap();
    let (queue, screen) = (open(&dir), open(&dir));
    assert!(screen.queue().unwrap().is_none());
    let q = Queue::new(Target::Epic("shop-pay".into()), t("2026-12-20T00:00:00Z"));
    queue.save(&q).unwrap();
    assert_eq!(screen.queue().unwrap(), Some(q));

    let drop = Demand::Drop { issue: "shop-2".into() };
    screen.demand(&Demand::Pause).unwrap();
    screen.demand(&drop).unwrap();
    let demands = queue.demands().unwrap();
    assert_eq!(demands.iter().map(|(_, d)| d.clone()).collect::<Vec<_>>(), [Demand::Pause, drop]);
    queue.settle(demands[0].0).unwrap();
    assert_eq!(screen.demands().unwrap().len(), 1);

    let other = Board::open(dir.path(), Path::new("/p/other")).unwrap();
    assert!(other.queue().unwrap().is_none(), "у каждого проекта своя доска");
}

#[test]
fn only_the_owner_reads_it() {
    let dir = TempDir::new().unwrap();
    let ours = dir.path().join("p-shop");
    fs::create_dir(&ours).unwrap();
    fs::set_permissions(&ours, fs::Permissions::from_mode(0o755)).unwrap();
    open(&dir);
    let [name] = folders(&dir).try_into().unwrap();
    let mode = fs::metadata(dir.path().join(name)).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
}

/// Имена папок досок в `dir`, по алфавиту.
fn folders(dir: &TempDir) -> Vec<String> {
    let mut names: Vec<String> =
        fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    names
}

#[test]
fn similar_paths_get_their_own_folders() {
    let dir = TempDir::new().unwrap();
    Board::open(dir.path(), Path::new("/work/app.rs")).unwrap();
    Board::open(dir.path(), Path::new("/work/app-rs")).unwrap();
    let names = folders(&dir);
    assert_eq!(names.len(), 2, "две папки, а не одна: {names:?}");
    assert!(names.iter().any(|n| n.starts_with("app.rs-")), "{names:?}");
    assert!(names.iter().any(|n| n.starts_with("app-rs-")), "{names:?}");
}

#[test]
fn folder_name_is_stable_for_one_path() {
    let dir = TempDir::new().unwrap();
    Board::open(dir.path(), Path::new("/work/app.rs")).unwrap();
    let first = folders(&dir);
    Board::open(dir.path(), Path::new("/work/app.rs")).unwrap();
    assert_eq!(folders(&dir), first);
}

#[test]
fn old_folder_is_used_and_never_renamed() {
    let dir = TempDir::new().unwrap();
    let path = Path::new("/work/app-rs");
    let b = Board::open(dir.path(), path).unwrap();
    let q = Queue::new(Target::Epic("app-1".into()), t("2026-12-20T00:00:00Z"));
    b.save(&q).unwrap();
    drop(b);
    // Так выглядела папка раньше: путь, где всё, кроме букв и цифр, заменено на «-».
    let [now] = folders(&dir).try_into().unwrap();
    fs::rename(dir.path().join(&now), dir.path().join("work-app-rs")).unwrap();

    // Живой процесс прежней сборки пишет в старый путь: папку под ним не трогаем.
    let again = Board::open(dir.path(), path).unwrap();
    assert_eq!(again.queue().unwrap(), Some(q), "очередь на месте");
    assert_eq!(folders(&dir), vec!["work-app-rs".to_owned()], "новая папка не создана, старая не переименована");
}

#[test]
fn history_survives_the_queue() {
    let dir = TempDir::new().unwrap();
    let b = open(&dir);
    b.tell(t("2026-12-20T00:00:00Z"), Some("shop-1"), "сессия a1 запущена").unwrap();
    b.tell(t("2026-12-20T00:00:01Z"), None, "очередь встала").unwrap();
    b.tell(t("2026-12-20T00:00:02Z"), Some("shop-1"), "сделана").unwrap();
    b.started("a1", "shop-1", t("2026-12-20T00:00:00Z")).unwrap();
    let total = Total { calls: 7, spend: Spend { output: 5, ..Spend::default() }, ..Total::default() };
    b.measured("a1", &total, Some(t("2026-12-20T00:10:00Z"))).unwrap();
    b.started("a1", "shop-1", t("2026-12-20T00:20:00Z")).unwrap();
    b.clear().unwrap();

    let texts = |issue, n| b.events(issue, n).unwrap().into_iter().map(|e| e.text).collect::<Vec<_>>();
    assert_eq!(texts(Some("shop-1"), 9), ["сессия a1 запущена", "сделана"]);
    assert_eq!(texts(None, 2), ["очередь встала", "сделана"], "последние, по порядку");
    let runs = b.runs(Timestamp::UNIX_EPOCH).unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!((runs[0].started, &runs[0].total), (t("2026-12-20T00:00:00Z"), &total), "продолжение не стирает итог");
    assert!(b.runs(t("2026-12-21T00:00:00Z")).unwrap().is_empty());
}

/// Шкала времени на экране показывает и кончившиеся паузы.
#[test]
fn a_pause_that_ended_is_remembered_until_the_queue_is_forgotten() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    let mut queue = Queue::new(Target::Project, t("2026-01-01T00:00:00Z"));
    let past = || board.note::<Vec<(Timestamp, Timestamp)>>(spans::PAUSES).unwrap().unwrap_or_default();
    queue.pause = Some(Pause::User);
    board.save(&queue).unwrap();
    let from = board.stood().unwrap().unwrap();
    board.save(&queue).unwrap();
    assert!(past().is_empty());
    queue.pause = None;
    board.save(&queue).unwrap();
    board.save(&queue).unwrap();
    assert!(past().len() == 1 && past()[0].0 == from && past()[0].1 >= from, "{:?}", past());
    board.clear().unwrap();
    assert!(past().is_empty());
}

#[test]
fn the_raised_models_outlive_the_forgotten_queue() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    let mut queue = Queue::new(Target::Project, t("2026-01-01T00:00:00Z"));
    let raise = Raise { level: Level::Medium, from: "s1".into(), tried: vec![] };
    queue.raised.insert("shop-1".into(), raise.clone());
    board.save(&queue).unwrap();
    board.clear().unwrap();
    board.clear().unwrap();
    assert_eq!(board.raised().unwrap().get("shop-1"), Some(&raise));
    // Следующая очередь подъёма не унаследовала — после неё его и нет.
    queue.raised.clear();
    board.save(&queue).unwrap();
    assert!(board.raised().unwrap().is_empty());
    board.clear().unwrap();
    assert!(board.raised().unwrap().is_empty());
}

/// Иначе `bdvr stop` и новый запуск вливали бы такой коммит молча.
#[test]
fn what_was_not_reviewed_outlives_the_forgotten_queue() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    let mut queue = Queue::new(Target::Project, t("2026-01-01T00:00:00Z"));
    queue.unreviewed.insert("shop-1".into());
    board.save(&queue).unwrap();
    assert!(board.unreviewed().unwrap().contains("shop-1"));
    board.clear().unwrap();
    board.clear().unwrap();
    assert!(board.unreviewed().unwrap().contains("shop-1"));
    // Согласие снимает отметку и для следующих очередей.
    queue.unreviewed.clear();
    board.save(&queue).unwrap();
    board.clear().unwrap();
    assert!(board.unreviewed().unwrap().is_empty());
}

/// «Сама» дойдёт до того же эпика через несколько очередей.
#[test]
fn what_the_person_dropped_is_remembered_after_the_queue_until_the_next_one_has_it() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    let ids = |all: &[&str]| all.iter().map(|id| (*id).to_owned()).collect::<BTreeSet<_>>();
    let mut queue = Queue::new(Target::Project, t("2026-01-01T00:00:00Z"));
    queue.dropped = ids(&["e.1", "e.2"]);
    board.save(&queue).unwrap();
    assert_eq!(board.dropped().unwrap(), ids(&["e.1", "e.2"]));
    board.clear().unwrap();
    queue.dropped = ids(&["f.1"]);
    board.save(&queue).unwrap();
    board.clear().unwrap();
    assert_eq!(board.dropped().unwrap(), ids(&["e.1", "e.2", "f.1"]));

    // Очередь переняла убранное, человек вернул задачу — после неё та и осталась возвращённой.
    queue.dropped = ids(&["e.1"]);
    board.save(&queue).unwrap();
    board.take_dropped(&ids(&["e.1", "e.2", "e.3"])).unwrap();
    queue.dropped.clear();
    board.save(&queue).unwrap();
    board.clear().unwrap();
    assert_eq!(board.dropped().unwrap(), ids(&["f.1"]));

    // bdvr-look.15: задачу вела очередь новее — прежняя память о ней кончилась.
    queue.done.push("f.1".into());
    board.save(&queue).unwrap();
    board.clear().unwrap();
    assert_eq!(board.dropped().unwrap(), ids(&[]));
}

#[test]
fn one_queue_per_project() {
    let dir = TempDir::new().unwrap();
    let (a, b) = (open(&dir), open(&dir));
    let lock = a.lock().unwrap();
    assert!(b.running());
    assert!(b.lock().is_err());
    drop(lock);
    assert!(!b.running());
    b.lock().unwrap();
}

#[test]
fn a_new_leader_does_not_inherit_the_delays_of_a_dead_one() {
    let dir = TempDir::new().unwrap();
    let (queue, screen) = (open(&dir), open(&dir));
    let why = board::Reason::Disk { free: 1, need: 5 };
    // Процесс убит, и запись некому было стереть.
    queue.save_delays(&[Delay { why, tasks: vec!["shop-1".into()] }]).unwrap();
    let _lock = queue.lock().unwrap();
    assert!(screen.running());
    assert_eq!(screen.delays().unwrap(), [], "так решила не та очередь, что идёт сейчас");
}

#[test]
fn two_questions_at_once_do_not_take_each_other_for_a_queue() {
    let dir = TempDir::new().unwrap();
    // Экран и `bdvr status` спрашивают каждый через своё подключение.
    let ask = || {
        let board = open(&dir);
        (0..5000).filter(|_| board.running()).count()
    };
    let seen: usize = thread::scope(|s| [s.spawn(ask), s.spawn(ask)].map(|t| t.join().unwrap()).iter().sum());
    assert_eq!(seen, 0, "`resume` отдал бы поручение очереди, которой нет");
}

#[test]
fn board_of_another_version_is_refused() {
    let dir = TempDir::new().unwrap();
    drop(open(&dir));
    let [name] = folders(&dir).try_into().unwrap();
    let file = dir.path().join(name).join("board.db");
    rusqlite::Connection::open(file).unwrap().pragma_update(None, "user_version", 99).unwrap();
    let e = Board::open(dir.path(), Path::new("/p/shop")).unwrap_err();
    assert!(e.to_string().contains("версии 99"), "{e}");
}

#[test]
fn many_open_a_new_board_at_once() {
    for _ in 0..20 {
        let dir = TempDir::new().unwrap();
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| Board::open(dir.path(), Path::new("/p")).unwrap().demands().unwrap());
            }
        });
    }
}

#[test]
fn a_passed_check_is_remembered_within_its_epic_until_the_queue_is_forgotten() {
    let dir = TempDir::new().unwrap();
    let (board, thread) = (open(&dir), open(&dir).twin().unwrap());
    let proof = Proof { tree: "abc".into(), script: "make check\n".into() };
    thread.prove("shop-pay", &proof, "shop-pay.1", true).unwrap();
    assert_eq!(board.proven("shop-pay", &proof).unwrap(), Some("shop-pay.1".into()));
    assert_eq!(board.proven("shop-cart", &proof).unwrap(), None, "чужой эпик");
    assert_eq!(board.proven("shop-pay", &Proof { tree: "def".into(), ..proof.clone() }).unwrap(), None);
    assert_eq!(board.proven("shop-pay", &Proof { script: "make test\n".into(), ..proof.clone() }).unwrap(), None);
    board.prove("shop-pay", &proof, "shop-pay.2", false).unwrap();
    assert_eq!(board.proven("shop-pay", &proof).unwrap(), None, "упавшее не вспоминают");
    board.prove("shop-pay", &proof, "shop-pay.2", true).unwrap();
    board.clear().unwrap();
    assert_eq!(board.proven("shop-pay", &proof).unwrap(), None, "очередь забыта");
}

#[test]
fn sums_up_merged_tasks_by_level() {
    let dir = TempDir::new().unwrap();
    let b = open(&dir);
    let at = |min: u32| t(&format!("2026-12-21T{:02}:{:02}:00Z", min / 60, min % 60));
    let session = |id: &str, issue: &str, from: u32, first: u64, requests: u32, tokens: u64| {
        b.started(id, issue, at(from)).unwrap();
        let all = Part { requests, micros: 0, tokens };
        let study = Study { all, first, ..Study::default() };
        let total = Total { spend: Spend { read: tokens, ..Spend::default() }, study, ..Total::default() };
        b.measured(id, &total, Some(at(from + 1))).unwrap();
    };
    for (issue, level) in [("s-1", Level::Simple), ("m-1", Level::Medium), ("h-1", Level::Hard)] {
        b.put(&rate::level_note(issue), &Some(level)).unwrap();
    }
    b.put(&rate::level_note("m-2"), &Some(Level::Medium)).unwrap();
    b.put(&rate::level_note("m-3"), &Some(Level::Medium)).unwrap();
    session("a", "s-1", 0, 14_000, 10, 280_000);
    b.tell(at(12), Some("s-1"), "сделана за 12 мин").unwrap();

    session("b", "m-1", 0, 20_000, 20, 1_000_000);
    b.tell(at(5), Some("m-1"), &format!("{}проверка не прошла", words::RETURNED)).unwrap();
    // Полчаса задача ждала человека: это не её время.
    let parked = |since: u32| -> Queue {
        let mut queue = Queue::new(Target::Epic("m".into()), at(0));
        queue.parked.push(
            serde_json::from_value(serde_json::json!({
                "issue": "m-1", "since": at(since), "why": "ended"
            }))
            .unwrap(),
        );
        queue
    };
    summary::track(&b, &parked(10), at(10)).unwrap();
    summary::track(&b, &parked(10), at(20)).unwrap();
    summary::resumed(&b, "m-1", at(40)).unwrap();
    // Очередь ещё раз записала то же ожидание: дважды оно не вычитается.
    summary::track(&b, &parked(10), at(41)).unwrap();
    summary::resumed(&b, "m-1", at(42)).unwrap();
    b.tell(at(50), Some("m-1"), "сделана").unwrap();
    // Открыта заново через два часа: перерыв между слиянием и запуском не считается.
    session("b2", "m-1", 170, 20_000, 10, 500_000);
    b.tell(at(180), Some("m-1"), "сделана").unwrap();

    session("c", "m-2", 0, 0, 0, 0);
    b.tell(at(10), Some("m-2"), "сделана").unwrap();
    session("d", "m-3", 0, 10_000, 5, 100_000);

    session("e", "h-1", 0, 19_000, 150, 13_900_000);
    b.tell(at(90), Some("h-1"), "сделана").unwrap();

    let rows = summary::by_level(&b).unwrap();
    let lines = words::levels(&rows);
    let cells = |name: &str| {
        let line = lines.iter().find(|l| l.starts_with(name)).unwrap();
        line.split("  ").map(str::trim).filter(|c| !c.is_empty()).map(str::to_owned).collect::<Vec<_>>()
    };
    assert_eq!(cells("простые"), ["простые", "1", "1", "50%", "12 мин / 12 мин", "10 / 10", "280 тыс. / 280 тыс."]);
    // m-1: 50 − 30 + 10 = 30 мин, вместе с m-2 (10 мин); у m-2 без журнала токенов нет, m-3 не влита.
    assert_eq!(cells("средние"), ["средние", "2", "1", "40%", "20 мин / 30 мин", "30 / 30", "1,5 млн / 1,5 млн"]);
    assert_eq!(
        cells("сложные"),
        ["сложные", "1", "1", "21%", "1 ч 30 мин / 1 ч 30 мин", "150 / 150", "13,9 млн / 13,9 млн"]
    );
    assert_eq!(rows.len(), 3, "задач без оценки нет — и строки нет");
}

#[test]
fn flaky_checks_outlive_the_queue_until_the_person_clears_them() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    let one = |at: &str, issue: &str| Flaky { at: t(at), issue: issue.into(), tail: "FAIL a_test\n1 failed".into() };
    let all = [one("2026-12-21T00:00:00Z", "shop-1"), one("2026-12-22T00:00:00Z", "shop-1")];
    all.iter().rev().for_each(|f| board.add_flaky(f).unwrap());
    board.clear().unwrap();
    assert_eq!(open(&dir).flaky().unwrap(), all);
    board.clear_flaky().unwrap();
    assert!(board.flaky().unwrap().is_empty());
}

#[test]
fn a_session_keeps_the_account_it_was_started_on() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    let (main, work) = (Path::new("/h/.claude"), Path::new("/h/.claude-work"));
    let start = |session: &str, issue: &str, account, at: &str| {
        board.lives(session, account).unwrap();
        board.started(session, issue, t(at)).unwrap();
    };
    start("a", "shop-1", main, "2026-12-21T00:00:00Z");
    start("b", "shop-1", main, "2026-12-21T01:00:00Z");
    board.reviewed("shop-1", Spend::default(), t("2026-12-21T02:00:00Z")).unwrap();
    start("c", "shop-2", work, "2026-12-21T03:00:00Z");
    board.started("old", "shop-3", t("2026-12-21T04:00:00Z")).unwrap(); // запущена прежней сборкой
    let away = |own| -> Vec<_> { board.away(own).unwrap().into_iter().map(|a| (a.session, a.open)).collect() };
    assert_eq!(away(work), [("a".into(), false), ("b".into(), true)], "работать может только последняя");
    // Очередь другого аккаунта разбудила сессию: та осталась, где была.
    start("b", "shop-1", work, "2026-12-21T05:00:00Z");
    board.measured("b", &Total::default(), Some(t("2026-12-21T06:00:00Z"))).unwrap();
    assert_eq!(away(work), [("a".into(), false), ("b".into(), false)]);
    assert_eq!(away(main), [("c".into(), true)]);
}

#[test]
fn costs_are_kept_by_task_until_it_is_done() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    let spend = |input| Spend { input, micros: 7, ..Spend::default() };
    let run = |session: &str, at: &str, input| {
        board.started(session, "shop-1", t(at)).unwrap();
        board.measured(session, &Total { spend: spend(input), ..Total::default() }, None).unwrap();
    };
    run("a", "2026-12-21T00:00:00Z", 100);
    run("b", "2026-12-21T01:00:00Z", 200);
    board.reviewed("shop-1", spend(900), t("2026-12-21T02:00:00Z")).unwrap();
    board.planned("shop-1", spend(900), t("2026-12-21T02:10:00Z")).unwrap();
    let of = |id: &str, tokens| (id.to_owned(), Cost { micros: 7, tokens });
    assert_eq!(board.costs().unwrap()["shop-1"], [of("a", 100), of("b", 200)], "ревью и план не в счёт");
    board.tell(t("2026-12-21T03:00:00Z"), Some("shop-1"), &words::done(None, &Sum::default())).unwrap();
    assert!(board.costs().unwrap().is_empty());
    run("c", "2026-12-21T04:00:00Z", 300);
    assert_eq!(board.costs().unwrap()["shop-1"], [of("c", 300)], "открыта заново — другая работа");
}

#[test]
fn names_why_merged_tasks_were_returned_and_first_tries_by_model() {
    let dir = TempDir::new().unwrap();
    let b = open(&dir);
    let at = |min: u32| t(&format!("2026-12-21T{:02}:{:02}:00Z", min / 60, min % 60));
    let task = |issue: &str, model: &str, turns: Vec<Turn>, events: Vec<String>| {
        b.started(issue, issue, at(0)).unwrap();
        let study = Study { turns, ..Study::default() };
        b.measured(issue, &Total { model: model.into(), study, ..Total::default() }, Some(at(1))).unwrap();
        for text in events {
            b.tell(at(2), Some(issue), &text).unwrap();
        }
        b.tell(at(3), Some(issue), "сделана").unwrap();
    };
    let back = |flaw: Flaw| format!("{}{}", words::RETURNED, words::flaw(&flaw));
    let check = |code, tail: &str| Flaw::Check { code, tail: tail.into(), minutes: 20, both: String::new() };
    let red = "FAIL tests/cart.rs::total_sum\n1 failed";
    let flaky = "FAIL tests/mail.rs::sends_once\n1 failed";
    b.add_flaky(&Flaky { at: at(0), issue: "x".into(), tail: flaky.into() }).unwrap();

    let files = || "a.rs".to_owned();
    // Дважды по одной причине — задача одна.
    task("t-1", "opus", vec![], vec![back(check(Some(1), red)), back(check(Some(1), red))]);
    let accept = Flaw::Accept { what: "- нет кнопки".into(), both: String::new() };
    task("t-2", "opus", vec![], vec![back(accept), back(Flaw::Conflict { files: files() })]);
    let silent = vec![Turn { cause: Cause::NoReady, ..Turn::default() }];
    task("t-3", "opus", silent, vec![back(Flaw::Uncommitted { files: files() })]);
    // Так возвращало прежнее ревью: записи на доске остались.
    let review = format!("{}взгляд со стороны нашёл дефекты\na:1: мимо", words::RETURNED);
    task("t-4", "sonnet", vec![], vec![review]);
    task("t-5", "opus", vec![], vec![back(check(None, ""))]);
    let killed =
        Parked { why: Why::Check { flaw: check(Some(137), "Killed"), repeated: false }, ..parked("t-6", at(2)) };
    task("t-6", "opus", vec![], vec![words::parked(&killed)]);
    task("t-7", "opus", vec![], vec![back(check(Some(1), flaky))]);
    // Рядом с мигающим тестом упал настоящий: это вина задачи.
    task("t-8", "sonnet", vec![], vec![back(check(Some(1), &format!("{flaky}\n{red}")))]);
    task("t-9", "opus", vec![], vec![]);
    // Прошедший тест с «error» в имени — не падение: вернул задачу всё тот же мигающий.
    let passed = format!("test cart::returns_error_on_empty ... ok\n{flaky}");
    task("t-10", "haiku", vec![], vec![back(check(Some(1), &passed))]);

    let returns = summary::returns(&b).unwrap();
    let of: Vec<_> = returns.iter().map(|r| (r.reason, r.fault, r.tasks.join(" "))).collect();
    assert_eq!(
        of,
        [
            (Reason::Check, true, "t-1 t-8".to_owned()),
            (Reason::Accept, true, "t-2".into()),
            (Reason::Conflict, true, "t-2".into()),
            (Reason::Uncommitted, true, "t-3".into()),
            (Reason::NoReady, true, "t-3".into()),
            (Reason::Review, true, "t-4".into()),
            (Reason::Flaky, false, "t-10 t-7".into()),
            (Reason::Busy, false, "t-5 t-6".into()),
        ]
    );
    let lines = words::returns(&returns).join("\n");
    for name in [
        "проверка проекта",
        "приёмочные проверки",
        "конфликт",
        "незакоммиченное",
        "нет READY",
        "ревью",
        "не по вине задачи",
        "нестабильная проверка",
        "занятый компьютер",
    ] {
        assert!(lines.contains(name), "нет {name}: {lines}");
    }

    let models = words::models(&summary::by_model(&b).unwrap());
    let row = |name: &str| models.iter().find(|l| l.starts_with(name)).unwrap().split_whitespace().collect::<Vec<_>>();
    // Семь задач: t-5, t-6, t-7 и t-9 с первого раза.
    assert_eq!(row("opus"), ["opus", "7", "4", "(57%)"]);
    assert_eq!(row("sonnet"), ["sonnet", "2", "0"], "меньше пяти задач — без процента");
    assert_eq!(summary::by_level(&b).unwrap().iter().map(|r| r.first_try).sum::<usize>(), 5);
}

fn parked(issue: &str, since: Timestamp) -> Parked {
    serde_json::from_value(serde_json::json!({"issue": issue, "since": since, "why": "ended"})).unwrap()
}

#[test]
fn queue_is_outdated_when_its_program_was_replaced_while_it_runs() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    let program = dir.path().join("bdvr");
    fs::write(&program, "v1").unwrap();
    let lock = board.lock().unwrap();
    assert!(!board.outdated(), "отпечатка на доске нет");
    board.remember_program(&program).unwrap();
    assert!(!board.outdated(), "файл тот же");

    let was = fs::metadata(&program).unwrap().modified().unwrap();
    let touch = |at| fs::File::options().write(true).open(&program).unwrap().set_modified(at).unwrap();
    touch(was + Duration::from_secs(1));
    assert!(board.outdated(), "другое время изменения");
    fs::write(&program, "v2 longer").unwrap();
    touch(was);
    assert!(board.outdated(), "другой размер");
    fs::remove_file(&program).unwrap();
    assert!(!board.outdated(), "файл как раз переписывают");
    fs::write(&program, "v3").unwrap();
    assert!(board.outdated());
    drop(lock);
    assert!(!board.outdated(), "очередь не идёт");
}

#[test]
fn since_splits_merged_tasks_by_their_first_run_and_counts_returns() {
    let dir = TempDir::new().unwrap();
    let b = open(&dir);
    // Задача запущена в `from`, влита в `to`; `back` токенов из `tokens` пошло на возвраты.
    let done = |issue: &str, from: &str, to: &str, tokens: u64, back: u64, returned: bool| {
        let session = format!("s-{issue}");
        b.started(&session, issue, t(from)).unwrap();
        let mut purposes = BTreeMap::new();
        purposes.insert(Purpose::Edit, Spent { tokens: tokens - back, ..Spent::default() });
        purposes.insert(Purpose::Returns, Spent { tokens: back, ..Spent::default() });
        let study = Study { all: Part { requests: 1, micros: 0, tokens }, purposes, ..Study::default() };
        let total = Total { spend: Spend { read: tokens, ..Spend::default() }, study, ..Total::default() };
        b.measured(&session, &total, Some(t(to))).unwrap();
        if returned {
            b.tell(t(to), Some(issue), &format!("{}проверка не прошла", words::RETURNED)).unwrap();
        }
        b.tell(t(to), Some(issue), &format!("{} за 1 мин", words::DONE)).unwrap();
    };
    done("a-1", "2026-12-10T10:00:00Z", "2026-12-10T11:00:00Z", 100_000, 0, false);
    done("a-2", "2026-12-20T10:00:00Z", "2026-12-20T12:00:00Z", 300_000, 150_000, true);
    // Начата в день границы: входит в «с».
    done("a-3", "2026-12-24T00:00:00Z", "2026-12-24T10:00:00Z", 200_000, 0, false);
    done("a-4", "2026-12-24T12:00:00Z", "2026-12-24T13:00:00Z", 500_000, 0, false);

    let (before, after) = summary::around(&b, t("2026-12-24T00:00:00Z")).unwrap();
    assert_eq!((before.tasks, before.first_try), (2, 1));
    assert_eq!(before.tokens, Some(200_000), "медиана двух: между 100 и 300 тыс.");
    assert_eq!(before.secs, Some(5_400), "медиана 1 ч и 2 ч");
    assert_eq!((before.returned, before.studied), (150_000, 400_000));
    assert_eq!((after.tasks, after.first_try), (2, 2));
    assert_eq!(after.tokens, Some(350_000));
    assert_eq!(after.secs, Some(19_800), "медиана 10 ч и 1 ч");
    assert_eq!((after.returned, after.studied), (0, 700_000));

    let (none, all) = summary::around(&b, t("2026-12-01T00:00:00Z")).unwrap();
    assert_eq!((none.tasks, none.tokens, none.secs), (0, None, None), "пустая сторона — без медианы");
    assert_eq!(all.tasks, 4);
}

#[test]
fn the_time_of_a_merged_task_leaves_out_the_days_nobody_led_the_queue() {
    let dir = TempDir::new().unwrap();
    let b = open(&dir);
    b.started("s", "a-1", t("2026-12-18T10:00:00Z")).unwrap();
    // Очередь не вели с пятницы 11:00 по понедельник 09:00, а из них два часа ждали и человека.
    let marks = [("2026-12-18T11:00:00Z", Phase::Closed), ("2026-12-21T09:00:00Z", Phase::Works)]
        .map(|(at, phase)| Mark { at: t(at), phase });
    b.put("phases a-1", &marks).unwrap();
    let waits = [(t("2026-12-18T10:30:00Z"), t("2026-12-18T12:00:00Z"))];
    b.put("wait a-1", &waits).unwrap();
    b.tell(t("2026-12-21T10:00:00Z"), Some("a-1"), &format!("{} за 1 ч", words::DONE)).unwrap();

    let runs = b.runs(Timestamp::UNIX_EPOCH).unwrap();
    let events = b.events(None, u32::MAX).unwrap();
    assert_eq!(summary::time(&b, "a-1", &runs, &events).unwrap(), 5_400, "30 мин в пятницу и час в понедельник");
}

#[test]
fn the_time_the_queue_stood_still_is_kept_until_it_goes_on() {
    let dir = tempfile::TempDir::new().unwrap();
    let board = Board::open(dir.path(), Path::new("/p/shop")).unwrap();
    let mut queue = Queue::new(Target::Project, "2026-12-20T09:00:00Z".parse().unwrap());
    board.save(&queue).unwrap();
    assert_eq!(board.stood().unwrap(), None);
    queue.pause = Some(Pause::User);
    board.save(&queue).unwrap();
    let since = board.stood().unwrap().expect("с этого времени стоит");
    // Очередь пишут снова и снова: отсчёт идёт от первой остановки.
    thread::sleep(Duration::from_millis(5));
    board.save(&queue).unwrap();
    assert_eq!(board.stood().unwrap(), Some(since));
    queue.pause = None;
    board.save(&queue).unwrap();
    assert_eq!(board.stood().unwrap(), None);
    queue.pause = Some(Pause::User);
    board.save(&queue).unwrap();
    board.clear().unwrap();
    assert_eq!(board.stood().unwrap(), None);
}

#[test]
fn clearing_tells_whether_a_person_asked_to_halt() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    assert!(!board.clear().unwrap());
    for (asked, halts) in
        [(Demand::Call { accept: true, always: false }, false), (Demand::Pause, true), (Demand::Stop, true)]
    {
        board.demand(&asked).unwrap();
        assert_eq!(board.clear().unwrap(), halts, "{asked:?}");
        assert!(board.demands().unwrap().is_empty());
    }
}

#[test]
#[allow(clippy::disallowed_methods)]
fn a_lock_held_by_a_queue_is_not_given() {
    let dir = TempDir::new().unwrap();
    let board = open(&dir);
    let led = board.lock().unwrap();
    assert!(Board::hold(board.dir()).is_none());
    assert!(Board::hold_waiting(board.dir()).is_none());
    drop(led);
    assert!(Board::hold(board.dir()).is_some());
    assert!(Board::hold(&dir.path().join("нет такой доски")).is_none());
}
