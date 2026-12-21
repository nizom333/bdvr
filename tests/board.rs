//! Доска: очередь пишет, экран читает, каждый через своё подключение.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use bdvr::board::{Board, Demand, Run, Sum, Total};
use bdvr::engine::Queue;
use bdvr::finish::Proof;
use bdvr::forest::Target;
use bdvr::journal::Spend;
use bdvr::study::Study;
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
