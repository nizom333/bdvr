//! Своё хранилище задач: путь задачи, журнал, несколько процессов сразу, сбой посреди записи, отказы.

use std::collections::HashSet;
use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use bdvr::model::{Issue, Status};
use bdvr::store::{Change, Edit, Id, New, Store};
use rusqlite::Connection;
use tempfile::TempDir;

struct Place {
    dir: TempDir,
}

impl Place {
    fn new() -> Self {
        let place = Self { dir: TempDir::new().unwrap() };
        fs::create_dir(place.project()).unwrap();
        git(&place.project(), &["init", "-q"]);
        place
    }

    fn root(&self) -> PathBuf {
        self.dir.path().join("home")
    }

    fn project(&self) -> PathBuf {
        self.dir.path().join("project")
    }

    fn create(&self) -> Store {
        Store::create(&self.root(), &self.project(), "app", "Анна").unwrap()
    }

    fn open(&self) -> anyhow::Result<Store> {
        Store::open(&self.root(), &self.project(), "Анна")
    }

    fn file(&self) -> PathBuf {
        Store::place(&self.root(), &self.project()).unwrap().unwrap()
    }

    /// Этот же файл тестов отдельным процессом: в нём работает только `worker`.
    fn worker(&self, job: &str) -> Child {
        Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "worker", "--nocapture"])
            .env("BDVR_TEST_JOB", job)
            .env("BDVR_TEST_DIR", self.dir.path())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap()
    }
}

fn git(dir: &Path, args: &[&str]) {
    let who = ["-c", "user.name=t", "-c", "user.email=t@t"];
    assert!(Command::new("git").current_dir(dir).args(who).args(args).status().unwrap().success());
}

fn task<'a>(title: &'a str) -> New<'a> {
    New { title, ..New::default() }
}

fn get(store: &Store, id: &str) -> Issue {
    store.list().unwrap().into_iter().find(|x| x.id == id).unwrap()
}

/// `(поле, было, стало)` с записи `from`.
fn changes(store: &Store, id: &str, from: usize) -> Vec<(String, Option<String>, Option<String>)> {
    store.log(id).unwrap().into_iter().skip(from).map(|c| (c.field, c.was, c.now)).collect()
}

fn change(field: &str, was: Option<&str>, now: Option<&str>) -> (String, Option<String>, Option<String>) {
    (field.into(), was.map(Into::into), now.map(Into::into))
}

fn said<T>(r: anyhow::Result<T>) -> String {
    format!("{:#}", r.err().expect("ждали отказ"))
}

const LABELS: usize = 40;

/// Не тест, а второй процесс для тестов ниже; сам по себе ничего не делает.
#[test]
fn worker() {
    let Ok(job) = std::env::var("BDVR_TEST_JOB") else { return };
    let dir = PathBuf::from(std::env::var_os("BDVR_TEST_DIR").unwrap());
    let store = Store::open(&dir.join("home"), &dir.join("project"), &job).unwrap();
    if job == "big" {
        let labels: Vec<String> = (0..LABELS).map(|i| format!("{i}{}", "м".repeat(100_000))).collect();
        println!("\nstart");
        store.add(&New { title: "Большая", labels: &labels, ..New::default() }).unwrap();
        println!("\ndone");
        return;
    }
    for i in 0..15 {
        let title = format!("{job}/{i}");
        let id = store.add(&New { id: Id::In("app-epic"), ..task(&title) }).unwrap();
        store.add(&task(&title)).unwrap();
        store.comment("app-epic", &title).unwrap();
        store.edit("app-epic", &Edit { append_notes: Some(&title), ..Edit::default() }).unwrap();
        store.close(&id).unwrap();
    }
}

#[test]
fn a_task_goes_all_the_way_and_the_log_tells_every_step() {
    let place = Place::new();
    let store = place.create();
    let labels = ["group:ночь".to_owned()];
    let epic = store.add(&New { id: Id::Named("night"), issue_type: "epic", labels: &labels, ..task("Ночь") }).unwrap();
    assert_eq!(epic, "app-night");
    let first = store.add(&New { id: Id::In(&epic), inherit: true, ..task("Первая") }).unwrap();
    let new = New {
        id: Id::In(&epic),
        description: "Текст",
        priority: 1,
        links: &[("discovered-from", &first)],
        ..task("Вторая")
    };
    let second = store.add(&new).unwrap();
    assert_eq!((first.as_str(), second.as_str()), ("app-night.1", "app-night.2"));
    assert_eq!(get(&store, &first).labels, labels);
    let x = get(&store, &second);
    assert_eq!((x.title.as_str(), x.description.as_str(), x.priority), ("Вторая", "Текст", 1));
    assert_eq!((x.parent.as_str(), x.issue_type.as_str(), x.status), (epic.as_str(), "task", Status::Open));
    assert!(x.labels.is_empty());
    let created = changes(&store, &second, 0);
    assert!(created.iter().all(|(_, was, _)| was.is_none()), "{created:?}");
    assert!(created.contains(&change("title", None, Some("Вторая"))));
    assert!(created.contains(&change("parent-child", None, Some(&epic))));
    assert!(created.contains(&change("discovered-from", None, Some(&first))));

    let base = created.len();
    let add = ["urgent".to_owned()];
    let edit =
        Edit { title: Some("Вторая, точнее"), priority: Some(0), add_labels: &add, ..Edit::default() };
    store.edit(&second, &edit).unwrap();
    store.block(&second, &first).unwrap();
    assert_eq!(get(&store, &second).blockers().collect::<Vec<_>>(), [first.as_str()]);
    store.unblock(&second, &first).unwrap();
    store.ask(&second, "синий?").unwrap();
    assert_eq!(store.question(&second).unwrap().as_deref(), Some("синий?"));
    store.answer(&second, "да").unwrap();
    assert_eq!(store.question(&second).unwrap(), None);
    store.close(&second).unwrap();
    let x = get(&store, &second);
    assert!(x.closed() && x.closed_at.is_some());
    assert_eq!(x.comment_count, 2);
    store.reopen(&second).unwrap();
    let x = get(&store, &second);
    assert_eq!((x.status, x.closed_at), (Status::Open, None));

    let expected = [
        change("title", Some("Вторая"), Some("Вторая, точнее")),
        change("priority", Some("1"), Some("0")),
        change("label", None, Some("urgent")),
        change("blocks", None, Some(&first)),
        change("blocks", Some(&first), None),
        change("comment", None, Some("QUESTION: синий?")),
        change("comment", None, Some("ANSWER: да")),
        change("status", Some("open"), Some("closed")),
        change("status", Some("closed"), Some("open")),
    ];
    assert_eq!(changes(&store, &second, base), expected);
    let log: Vec<Change> = store.log(&second).unwrap();
    assert!(log.iter().all(|c| c.who == "Анна") && log.is_sorted_by_key(|c| c.at));
    let wrote = store.comments(&second).unwrap();
    assert!(wrote.iter().all(|c| c.who == "Анна" && c.at >= x.created_at));
}

#[test]
fn a_repeated_action_changes_nothing_and_is_not_logged() {
    let place = Place::new();
    let store = place.create();
    let (a, b) = (store.add(&task("А")).unwrap(), store.add(&task("Б")).unwrap());
    let labels = ["x".to_owned()];
    let act = || {
        store.block(&a, &b).unwrap();
        let edit = Edit { status: Some(Status::Deferred), add_labels: &labels, title: Some("А"), ..Edit::default() };
        store.edit(&a, &edit).unwrap();
        store.close(&b).unwrap();
    };
    act();
    let closed = get(&store, &b).closed_at;
    let before = (store.log(&a).unwrap(), store.log(&b).unwrap());
    act();
    store.reopen(&a).unwrap();
    store.unblock(&b, &a).unwrap();
    assert_eq!((store.log(&a).unwrap(), store.log(&b).unwrap()), before);
    assert_eq!(get(&store, &a).status, Status::Deferred, "открыть снова можно только закрытую");
    assert_eq!(get(&store, &b).closed_at, closed);
}

#[test]
fn a_duplicate_is_closed_and_notes_grow() {
    let place = Place::new();
    let store = place.create();
    let (a, b) = (store.add(&task("А")).unwrap(), store.add(&task("Б")).unwrap());
    store.duplicate(&b, &a).unwrap();
    let x = get(&store, &b);
    assert!(x.closed());
    assert_eq!((x.dependencies[0].kind.as_str(), &x.dependencies[0].depends_on_id), ("duplicates", &a));
    for text in ["раз", "два"] {
        store.edit(&a, &Edit { append_notes: Some(text), ..Edit::default() }).unwrap();
    }
    assert_eq!(get(&store, &a).notes, "раз\nдва");
}

#[test]
fn a_refused_action_leaves_neither_the_change_nor_the_log() {
    let place = Place::new();
    let store = place.create();
    let epic = store.add(&New { id: Id::Named("epic"), ..task("Эпик") }).unwrap();
    let inside = store.add(&New { id: Id::In(&epic), ..task("Внутри") }).unwrap();
    let state =
        || format!("{:?}{:?}{:?}", store.list().unwrap(), store.log(&epic).unwrap(), store.log(&inside).unwrap());
    let before = state();
    // Название уже поменялось бы, а закрыть нельзя: внутри есть незакрытая.
    let edit = Edit { title: Some("Другое"), status: Some(Status::Closed), ..Edit::default() };
    let why = said(store.edit(&epic, &edit));
    assert!(why.contains(&inside), "{why}");
    said(store.add(&New { links: &[("blocks", "app-нет")], ..task("Сирота") }));
    said(store.add(&New { id: Id::Named("epic"), ..task("Занятый ID") }));
    said(store.add(&New { id: Id::Named("../x"), ..task("Плохое слово") }));
    said(store.add(&New { id: Id::In("app-нет"), ..task("Без эпика") }));
    said(store.add(&task(" ")));
    said(store.edit(&epic, &Edit { priority: Some(5), ..Edit::default() }));
    said(store.edit(&epic, &Edit { status: Some(Status::Other), ..Edit::default() }));
    said(store.edit(&epic, &Edit { add_labels: &[String::new()], ..Edit::default() }));
    said(store.comment(&epic, "\n"));
    said(store.comment("app-нет", "текст"));
    assert_eq!(state(), before);
}

#[test]
fn a_circle_of_blockers_is_refused_and_named() {
    let place = Place::new();
    let store = place.create();
    let ids = ["a", "b", "c"].map(|w| store.add(&New { id: Id::Named(w), ..task(w) }).unwrap());
    let [a, b, c] = &ids;
    let inside = store.add(&New { id: Id::In(c), ..task("внутри c") }).unwrap();
    store.block(a, b).unwrap();
    store.block(b, c).unwrap();
    let before = format!("{:?}{:?}", store.list().unwrap(), store.log(c).unwrap());
    let why = said(store.block(c, a));
    assert!(why.contains("app-c → app-a → app-b → app-c"), "{why}");
    // Через эпик: `c` не закончить без своей задачи, а задачу не начать, пока ждёт `c`.
    for (issue, on) in [(a, a), (&inside, a), (&inside, c), (c, &inside)] {
        said(store.block(issue, on));
    }
    said(store.link(c, "parent-child", &inside));
    assert_eq!(format!("{:?}{:?}", store.list().unwrap(), store.log(c).unwrap()), before);
    store.link(c, "related", a).unwrap();
}

#[test]
fn six_processes_write_at_once_and_nothing_is_lost() {
    let place = Place::new();
    let store = place.create();
    store.add(&New { id: Id::Named("epic"), ..task("Эпик") }).unwrap();
    let all: Vec<Child> = (0..6).map(|i| place.worker(&format!("p{i}"))).collect();
    for child in all {
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
    }
    let titles: HashSet<String> = (0..6).flat_map(|p| (0..15).map(move |i| format!("p{p}/{i}"))).collect();
    let issues = store.list().unwrap();
    let (inside, rest): (Vec<_>, Vec<_>) =
        issues.iter().filter(|x| x.id != "app-epic").partition(|x| x.parent == "app-epic");
    let numbers: HashSet<String> = inside.iter().map(|x| x.id.clone()).collect();
    assert_eq!(numbers, (1..=90).map(|n| format!("app-epic.{n}")).collect());
    for group in [&inside, &rest] {
        assert_eq!(group.len(), 90);
        assert_eq!(group.iter().map(|x| x.title.clone()).collect::<HashSet<_>>(), titles);
    }
    assert!(inside.iter().all(|x| x.closed()));
    let comments: HashSet<String> = store.comments("app-epic").unwrap().into_iter().map(|c| c.text).collect();
    assert_eq!(comments, titles);
    let epic = get(&store, "app-epic");
    assert_eq!(epic.notes.lines().map(str::to_owned).collect::<HashSet<_>>(), titles);
    for x in &inside {
        let log = store.log(&x.id).unwrap();
        assert!(log.iter().all(|c| x.title.starts_with(&c.who)), "{log:?}");
        assert_eq!(log.last().unwrap().now.as_deref(), Some("closed"));
    }
}

#[test]
fn a_writer_killed_in_the_middle_leaves_no_half() {
    let place = Place::new();
    drop(place.create());
    let wal = place.file().with_file_name("tasks.db-wal");
    let size = || fs::metadata(&wal).map_or(0, |m| m.len());
    let mut cut = 0;
    for _ in 0..4 {
        let mut child = place.worker("big");
        let mut out = BufReader::new(child.stdout.take().unwrap()).lines().map(Result::unwrap);
        assert!(out.any(|l| l == "start"));
        // Запись не помещается в память SQLite и идёт на диск ещё до конца: журнал вырос — она в пути.
        let (from, since) = (size(), Instant::now());
        while size() < from + 1_000_000 && since.elapsed() < Duration::from_secs(20) {
            thread::sleep(Duration::from_micros(200));
        }
        child.kill().unwrap();
        child.wait().unwrap();
        let whole = out.any(|l| l == "done");
        cut += usize::from(!whole);

        let store = place.open().unwrap();
        for x in store.list().unwrap() {
            assert_eq!((x.title.as_str(), x.labels.len()), ("Большая", LABELS));
            assert_eq!(store.log(&x.id).unwrap().iter().filter(|c| c.field == "label").count(), LABELS);
        }
        let db = Connection::open(place.file()).unwrap();
        let lost = "SELECT count(*) FROM log WHERE issue NOT IN (SELECT id FROM issue)";
        assert_eq!(db.query_row(lost, [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }
    assert!(cut > 0, "ни один процесс не остановлен посреди записи");
}

/// Отказ открыть, после которого файл байт в байт прежний.
fn refused(place: &Place) -> String {
    let before = fs::read(place.file()).unwrap();
    let why = said(place.open());
    assert!(fs::read(place.file()).unwrap() == before, "файл изменился: {why}");
    why
}

#[test]
fn an_unknown_version_and_a_broken_file_are_refused_untouched() {
    let place = Place::new();
    let store = place.create();
    store.add(&New { description: &"текст ".repeat(20_000), ..task("А") }).unwrap();
    let file = place.file();

    let db = Connection::open(&file).unwrap();
    db.pragma_update(None, "user_version", 7).unwrap();
    // Программа, открывшая хранилище раньше, тоже больше не пишет.
    let why = said(store.add(&task("Б")));
    assert!(why.contains("версии 7") && said(store.list()).contains("версии 7"), "{why}");
    drop(db);
    drop(store);
    let why = refused(&place);
    assert!(why.contains("версии 7") && why.contains("обновите bdvr"), "{why}");
    Connection::open(&file).unwrap().pragma_update(None, "user_version", 1).unwrap();
    place.open().unwrap();

    let good = fs::read(&file).unwrap();
    let mut middle = good.clone();
    middle[4096..12_288].fill(0xAA);
    for bad in [b"not a database at all, just text".repeat(200), middle, good[..good.len() / 2].to_vec(), Vec::new()] {
        fs::write(&file, &bad).unwrap();
        let why = refused(&place);
        assert!(why.contains("повреждён") && why.contains(file.to_str().unwrap()), "{why}");
    }
    fs::write(&file, &good).unwrap();
    assert_eq!(place.open().unwrap().list().unwrap().len(), 1);
}

/// Прерванная программа оставила журнал WAL: отказ не переносит его в файл.
#[test]
fn a_refusal_does_not_touch_the_file_even_with_a_journal_left() {
    let place = Place::new();
    drop(place.create());
    let file = place.file();
    let wal = file.with_file_name("tasks.db-wal");
    let db = Connection::open(&file).unwrap();
    db.pragma_update(None, "user_version", 7).unwrap();
    let (main, journal) = (fs::read(&file).unwrap(), fs::read(&wal).unwrap());
    drop(db);
    fs::write(&file, main).unwrap();
    fs::write(&wal, &journal).unwrap();
    assert!(refused(&place).contains("версии 7"));
    assert!(fs::read(&wal).unwrap() == journal);
}

#[test]
fn a_store_belongs_to_the_repository_and_not_to_its_path() {
    let place = Place::new();
    assert!(Store::place(&place.root(), &place.project()).unwrap().is_none());
    assert!(said(place.open()).contains("не заведено"));
    let id = place.create().add(&task("А")).unwrap();
    assert!(said(Store::create(&place.root(), &place.project(), "app", "Анна")).contains("уже есть"));
    let mode = fs::metadata(place.file().parent().unwrap()).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);

    git(&place.project(), &["commit", "-q", "--allow-empty", "-m", "a"]);
    let (copy, clone, moved) =
        (place.dir.path().join("copy"), place.dir.path().join("clone"), place.dir.path().join("moved"));
    git(&place.project(), &["worktree", "add", "-q", copy.to_str().unwrap()]);
    git(place.dir.path(), &["clone", "-q", "project", "clone"]);
    let seen = |project: &Path| Store::open(&place.root(), project, "Борис").unwrap().list().unwrap()[0].id.clone();
    assert_eq!(seen(&copy), id);
    assert!(Store::place(&place.root(), &clone).unwrap().is_none());
    fs::rename(place.project(), &moved).unwrap();
    assert_eq!(seen(&moved), id);

    let number = moved.join(".git/bdvr-project");
    let good = fs::read_to_string(&number).unwrap();
    fs::write(&number, "../../чужое").unwrap();
    said(Store::open(&place.root(), &moved, "Анна"));
    fs::write(&number, good).unwrap();
    // Файл пропал: пустое хранилище вместо него скрыло бы потерю.
    let file = Store::place(&place.root(), &moved).unwrap().unwrap();
    fs::remove_file(&file).unwrap();
    assert!(said(Store::open(&place.root(), &moved, "Анна")).contains("из копии"));
    assert!(!file.exists());
}

#[test]
fn many_creators_make_one_store() {
    let place = Place::new();
    let made: Vec<bool> = thread::scope(|s| {
        let all: Vec<_> =
            (0..6).map(|_| s.spawn(|| Store::create(&place.root(), &place.project(), "app", "Анна").is_ok())).collect();
        all.into_iter().map(|t| t.join().unwrap()).collect()
    });
    assert_eq!(made.iter().filter(|ok| **ok).count(), 1);
    let left: Vec<_> = fs::read_dir(place.file().parent().unwrap()).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(left, ["tasks.db"]);
}
