//! Доска: очередь пишет, экран читает, каждый через своё подключение.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use bdvr::board::{Board, Demand, Total};
use bdvr::engine::Queue;
use bdvr::forest::Target;
use bdvr::journal::Spend;
use jiff::Timestamp;
use tempfile::TempDir;

fn t(s: &str) -> Timestamp {
    s.parse().unwrap()
}

fn open(dir: &TempDir) -> Board {
    Board::open(dir.path(), Path::new("/p/shop")).unwrap()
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
    assert_eq!(fs::metadata(&ours).unwrap().permissions().mode() & 0o777, 0o700);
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
    let file = dir.path().join("p-shop/board.db");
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
