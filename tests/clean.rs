//! `bdvr clean`: что убирается и что не трогается никогда.

use std::fs::{self, File};
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, SystemTime};

use bdvr::board::Board;
use bdvr::clean::{Clean, Found, Junk, Kind, Removed, vanished};
use bdvr::dolt::Lost;
use bdvr::found;
use bdvr::model::{Issue, Status};
use bdvr::store::{New, Store};
use bdvr::work::Work;
use jiff::Timestamp;
use tempfile::TempDir;

struct Project {
    _dir: TempDir,
    main: PathBuf,
    boards: PathBuf,
}

fn git(at: &Path, args: &[&str]) -> String {
    let out = Command::new("git").current_dir(at).args(args).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

fn put(path: &Path, body: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
}

fn task(id: &str, closed: bool) -> Issue {
    let status = if closed { Status::Closed } else { Status::InProgress };
    Issue { id: id.into(), status, ..Issue::default() }
}

impl Project {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        // В macOS папка временных файлов — ссылка, а git её раскрывает.
        let root = dir.path().canonicalize().unwrap();
        let (main, boards) = (root.join("shop"), root.join("boards"));
        fs::create_dir_all(&main).unwrap();
        fs::create_dir_all(&boards).unwrap();
        git(&main, &["init", "-q", "-b", "main"]);
        for (k, v) in [("user.name", "t"), ("user.email", "t@t")] {
            git(&main, &["config", k, v]);
        }
        let ignored = ".claude\n.env*\n*.pem\n.beads\nstorage\n*.sqlite\nnode_modules\ntarget\n";
        put(&main.join(".gitignore"), ignored);
        put(&main.join("a.txt"), "1\n");
        put(&main.join(".env"), "KEY=1\n");
        git(&main, &["add", "."]);
        git(&main, &["commit", "-qm", "start"]);
        Self { _dir: dir, main, boards }
    }

    fn clean(&self) -> Clean {
        let work = Work {
            project: self.main.clone(),
            into: String::new(),
            base: Some("main".into()),
            agreed: None,
            build: vec![],
        };
        Clean {
            work,
            root: self.boards.clone(),
            log_days: 30,
            keep_days: 30,
            now: Timestamp::now(),
            servers: Vec::new(),
            held: false,
        }
    }

    fn copy(&self, id: &str) -> PathBuf {
        self.main.join(".claude/worktrees").join(id)
    }

    /// Копия задачи с одним коммитом; `merged` — влит в main.
    fn work(&self, id: &str, merged: bool) -> PathBuf {
        let at = self.copy(id);
        git(&self.main, &["worktree", "add", "-q", "-b", id, &at.display().to_string()]);
        put(&at.join(format!("{id}.txt")), "x\n");
        git(&at, &["add", "."]);
        git(&at, &["commit", "-qm", id]);
        if merged {
            git(&self.main, &["merge", "-q", "--no-ff", "--no-edit", id]);
        }
        at
    }

    fn branches(&self) -> Vec<String> {
        git(&self.main, &["for-each-ref", "--format=%(refname:short)", "refs/heads"]).lines().map(Into::into).collect()
    }

    fn run(&self, tasks: &[Issue]) -> (Found, Removed) {
        let clean = self.clean();
        let found = clean.scan(tasks).unwrap();
        let removed = clean.remove(&found.items, tasks, &|_| {}).unwrap();
        (found, removed)
    }
}

fn names(found: &Found) -> Vec<String> {
    let name = |junk: &Junk| match junk {
        Junk::Branch { name, .. } => name.clone(),
        Junk::Board { dir, .. } => format!("доска {}", dir.file_name().unwrap().to_string_lossy()),
        Junk::Blank(dirs) => format!("пустых досок {}", dirs.len()),
        Junk::Log(file) => file.file_name().unwrap().to_string_lossy().into_owned(),
        Junk::Shot(file) => file.file_name().unwrap().to_string_lossy().into_owned(),
        Junk::Server(server) => format!("сервер {}", server.pid),
    };
    found.items.iter().map(|i| name(&i.junk)).collect()
}

#[test]
fn merged_work_of_closed_tasks_goes_once() {
    let p = Project::new();
    let at = p.work("t-1", true);
    put(&at.join(".env"), "KEY=1\n");
    put(&at.join("node_modules/x/test.pem"), "чужой тестовый ключ");
    put(&at.join("target/debug/out.sqlite"), "сборка");
    git(&p.main, &["branch", "t-2"]);
    git(&p.main, &["branch", "t-epic-integration"]);
    git(&p.main, &["branch", "night-integration"]);
    let mut grouped = task("t-3", true);
    grouped.labels = vec!["group:night".into()];
    let tasks = [task("t-1", true), task("t-2", true), task("t-epic", true), grouped];

    let (found, removed) = p.run(&tasks);
    assert_eq!(names(&found), ["night-integration", "t-1", "t-2", "t-epic-integration"]);
    assert!(found.items[1].size > 0, "у копии есть размер");
    assert_eq!((removed.count, removed.kept.len()), (4, 0), "{:?}", removed.kept);
    assert!(removed.freed > 0);
    assert!(!at.exists());
    assert_eq!(p.branches(), ["main"]);
    assert_eq!(fs::read_to_string(p.main.join(".env")).unwrap(), "KEY=1\n");

    let (again, _) = p.run(&tasks);
    assert!(again.items.is_empty() && again.kept.is_empty(), "{:?} {:?}", names(&again), again.kept);
}

#[test]
fn unfinished_and_foreign_branches_stay() {
    let p = Project::new();
    p.work("t-run", true);
    p.work("t-open", false);
    let dirty = p.work("t-dirty", true);
    put(&dirty.join("new.txt"), "не закоммичено");
    p.work("t-unmerged", false);
    // Только что созданная ветка идущей задачи тоже «влита».
    git(&p.main, &["branch", "t-new"]);
    git(&p.main, &["branch", "mine"]);
    git(&p.main, &["branch", "mine-integration"]);
    git(&p.main, &["branch", "t-epic-integration"]);
    let mut child = task("t-child", false);
    child.parent = "t-epic".into();
    let tasks = [
        task("t-run", false),
        task("t-open", false),
        task("t-new", false),
        task("t-dirty", true),
        task("t-unmerged", true),
        task("t-epic", true),
        child,
    ];
    let before = p.branches();

    let (found, removed) = p.run(&tasks);
    assert!(found.items.is_empty(), "{:?}", names(&found));
    assert_eq!(removed.count, 0);
    let kept: Vec<_> = found.kept.iter().map(|k| (k.kind, k.why.as_str())).collect();
    let dirty_why = "ветка t-dirty: в рабочей копии есть незакоммиченное";
    let unmerged = "ветка t-unmerged: задача закрыта, но не всё из ветки есть в main";
    assert_eq!(kept, [(Some(Kind::Copies), dirty_why), (Some(Kind::Copies), unmerged)]);
    assert_eq!(p.branches(), before);
    assert!(p.copy("t-run").exists() && dirty.join("new.txt").exists());
}

#[test]
fn copy_with_what_cannot_be_restored_stays() {
    let precious = [
        ".env",
        ".env.local",
        "certs/server.pem",
        ".beads/dolt/noms/manifest",
        ".beads/embeddeddolt/x",
        "storage/app/upload.bin",
        "data.sqlite",
    ];
    for file in precious {
        let p = Project::new();
        let at = p.work("t-1", true);
        put(&at.join(file), "только здесь");
        let (found, _) = p.run(&[task("t-1", true)]);
        assert!(found.items.is_empty(), "{file}");
        assert!(found.kept[0].why.contains(file), "{file}: {:?}", found.kept);
        assert!(at.join(file).exists(), "{file}");
    }
}

#[test]
fn copy_outside_the_queue_folder_stays() {
    let p = Project::new();
    let own = p.main.parent().unwrap().join("mine");
    git(&p.main, &["worktree", "add", "-q", "-b", "t-1", &own.display().to_string()]);
    // Ссылка на месте копии не уводит за пределы проекта.
    let at = p.work("t-2", true);
    let far = p.main.parent().unwrap().join("far");
    fs::rename(&at, &far).unwrap();
    symlink(&far, &at).unwrap();
    let (found, _) = p.run(&[task("t-1", true), task("t-2", true)]);
    assert!(found.items.is_empty(), "{:?}", names(&found));
    assert_eq!(found.kept.len(), 2);
    assert!(own.join("a.txt").exists() && far.join("a.txt").exists());
}

#[test]
fn every_item_is_checked_again_before_removal() {
    let p = Project::new();
    let at = p.work("t-1", true);
    p.work("t-2", true);
    let tasks = [task("t-1", true), task("t-2", true)];
    let clean = p.clean();
    let found = clean.scan(&tasks).unwrap();
    assert_eq!(names(&found), ["t-1", "t-2"]);
    put(&at.join("late.txt"), "появилось после списка");
    let removed = clean.remove(&found.items, &[tasks[0].clone(), task("t-2", false)], &|_| {}).unwrap();
    assert_eq!(removed.count, 0);
    assert!(at.exists() && p.copy("t-2").exists());
}

#[test]
fn running_queue_keeps_its_copies_and_logs() {
    let p = Project::new();
    let at = p.work("t-1", true);
    let board = Board::open(&p.boards, &p.main).unwrap();
    old(&board.log());
    let tasks = [task("t-1", true)];
    let clean = p.clean();
    let before = clean.scan(&tasks).unwrap();
    assert_eq!(names(&before), ["t-1", "run.log"]);

    let lock = board.lock().unwrap();
    let (found, _) = p.run(&tasks);
    assert!(found.items.is_empty(), "{:?}", names(&found));
    assert_eq!(found.kept.len(), 1);
    // Очередь началась между списком и удалением.
    let removed = clean.remove(&before.items, &tasks, &|_| {}).unwrap();
    assert_eq!(removed.count, 0);
    assert!(at.exists() && board.log().exists());
    drop(lock);
}

fn old(file: &Path) {
    if !file.exists() {
        put(file, "x\n");
    }
    let then = SystemTime::now() - Duration::from_secs(31 * 24 * 60 * 60);
    File::options().write(true).open(file).unwrap().set_modified(then).unwrap();
}

#[test]
fn only_old_logs_of_the_queue_go() {
    let p = Project::new();
    let board = Board::open(&p.boards, &p.main).unwrap();
    let checks = board.checks("t-1");
    for name in ["check.log", "review.json", "settings.json", "touched"] {
        old(&checks.join(name));
    }
    put(&checks.join("final.log"), "свежий");
    // Ссылка не ведёт за пределы доски — ни на файл, ни на папку.
    let outside = p.main.parent().unwrap().join("outside");
    old(&outside.join("app.log"));
    symlink(outside.join("app.log"), checks.join("link.log")).unwrap();
    symlink(&outside, board.dir().join("checks/t-2")).unwrap();

    let (found, removed) = p.run(&[]);
    assert_eq!(names(&found), ["check.log"]);
    assert_eq!(removed.count, 1);
    for name in ["final.log", "review.json", "settings.json", "touched"] {
        assert!(checks.join(name).exists(), "{name}");
    }
    assert!(outside.join("app.log").exists());
}

#[test]
fn boards_without_a_single_record_go_together() {
    let p = Project::new();
    let base = p.main.parent().unwrap();
    let sql = |board: &Board, text: &str| {
        rusqlite::Connection::open(board.dir().join("board.db")).unwrap().execute_batch(text).unwrap();
    };
    // Такими их оставляли прежние версии: доска есть, а чья она, не записано.
    let board = |name: &str| {
        let board = Board::open(&p.boards, &base.join(name)).unwrap();
        sql(&board, "delete from note");
        board
    };
    let empty = [board("a"), board("b")].map(|b| b.dir().to_owned());
    let (told, with_file, newer) = (board("c"), board("d"), board("e"));
    told.tell(Timestamp::now(), None, "очередь шла").unwrap();
    put(&with_file.dir().join("checks/shop-1/check.log"), "x");
    // Таблица, которой эта версия не знает.
    sql(&newer, "create table later (x); insert into later values (1)");
    let (busy, woke) = (board("f"), board("g"));

    let clean = p.clean();
    let found = clean.scan(&[]).unwrap();
    assert_eq!(names(&found), ["пустых досок 4"]);
    // Пока человек читал список, на одной доске началась очередь, на другой появилась запись.
    let lock = busy.lock().unwrap();
    woke.tell(Timestamp::now(), None, "очередь началась").unwrap();
    let removed = clean.remove(&found.items, &[], &|_| {}).unwrap();
    assert_eq!(removed.count, 2);
    assert!(removed.freed > 0 && empty.iter().all(|dir| !dir.exists()));
    let kept = [&told, &with_file, &newer, &busy, &woke];
    assert!(kept.iter().all(|board| board.dir().join("board.db").exists()));
    assert_eq!(names(&clean.scan(&[]).unwrap()), [""; 0], "занятую не предлагаем");
    drop(lock);
}

#[test]
fn only_boards_of_vanished_projects_go() {
    let p = Project::new();
    let base = p.main.parent().unwrap();
    let open = |project: &Path| Board::open(&p.boards, project).unwrap();
    let board = |project: &Path| open(project).dir().to_owned();
    let gone = board(&base.join("gone"));
    // Доска прежней версии пути проекта не знает.
    let old = open(&base.join("unknown"));
    old.put("projects", &Vec::<PathBuf>::new()).unwrap();
    fs::create_dir(base.join("alive")).unwrap();
    let kept = [board(&base.join("alive")), old.dir().to_owned(), board(&base.join("disk/proj"))];
    let busy = open(&base.join("busy"));
    let lock = busy.lock().unwrap();
    // Одно старое имя папки на два проекта: жив хотя бы один — доска нужна.
    let shared = open(&base.join("shared"));
    shared.put("projects", &[base.join("gone-too"), p.main.clone()]).unwrap();
    put(&p.boards.join("config.json"), "{}");
    let outside = base.join("elsewhere");
    fs::rename(board(&base.join("linked")), &outside).unwrap();
    symlink(&outside, p.boards.join("linked")).unwrap();

    let (found, removed) = p.run(&[]);
    assert_eq!(names(&found), [format!("доска {}", gone.file_name().unwrap().to_string_lossy())]);
    assert_eq!(removed.count, 1);
    assert!(!gone.exists());
    assert!(kept.iter().all(|dir| dir.join("board.db").exists()));
    assert!(busy.dir().exists() && shared.dir().exists() && outside.join("board.db").exists());
    assert!(p.boards.join("config.json").exists());
    drop(lock);
    let (next, _) = p.run(&[]);
    assert_eq!(next.items.len(), 1, "очередь кончилась — её доску исчезнувшего проекта можно убрать");
}

#[test]
fn a_board_that_keeps_transcripts_stays_when_its_project_vanished() {
    let p = Project::new();
    let base = p.main.parent().unwrap();
    let open = |name: &str| Board::open(&p.boards, &base.join(name)).unwrap();
    let kept = open("moved");
    put(&kept.journals().join("abc.jsonl"), "{}");
    let bare = open("empty");
    fs::create_dir(bare.journals()).unwrap();

    let (found, removed) = p.run(&[]);
    assert_eq!(names(&found), [format!("доска {}", bare.dir().file_name().unwrap().to_string_lossy())]);
    assert_eq!(removed.count, 1);
    assert!(kept.journals().join("abc.jsonl").exists() && !bare.dir().exists());
}

#[test]
fn a_folder_is_vanished_only_if_the_one_above_is_there() {
    let dir = TempDir::new().unwrap();
    let project = dir.path().join("диск/проект");
    assert!(!vanished(&project), "нет и папки над проектом: может быть, отключён диск");
    fs::create_dir_all(&project).unwrap();
    assert!(!vanished(&project));
    fs::remove_dir(&project).unwrap();
    assert!(vanished(&project));
    assert!(!vanished(Path::new("/Volumes/нет-такого-диска")));
}

#[test]
fn an_orphaned_server_is_listed_with_its_memory_and_checked_again() {
    let p = Project::new();
    // Процесса с таким номером нет: пока список читали, сервер остановили.
    let server = Lost { pid: 99_999_999, project: "/work/удалённый".into(), memory: 22_000_000 };
    let clean = Clean { servers: vec![server], ..p.clean() };
    let found = clean.scan(&[]).unwrap();
    let line = "сервер базы, процесс 99999999 (проекта /work/удалённый нет) — 22,0 МБ памяти";
    assert_eq!(found.items.iter().map(|i| (i.line(), i.size)).collect::<Vec<_>>(), [(line.to_owned(), 0)]);
    let done = clean.remove(&found.items, &[], &|said| panic!("останавливать нечего: {said}")).unwrap();
    assert_eq!((done.count, done.kept), (0, vec![]));
}

#[test]
fn without_a_base_branches_stay() {
    let p = Project::new();
    p.work("t-1", true);
    let mut clean = p.clean();
    clean.work.base = None;
    assert!(clean.scan(&[task("t-1", true)]).unwrap().items.is_empty());
}

#[test]
fn the_task_store_and_its_copies_stay() {
    let p = Project::new();
    let store = Store::create(&p.boards, &p.main, "shop", "Анна").unwrap();
    store.add(&New { title: "Первая", ..New::default() }).unwrap();
    let file = store.path().to_owned();
    let copies = Store::backups(&p.boards, &p.main).unwrap().len();
    let (found, removed) = p.run(&[]);
    assert_eq!((names(&found), removed.count), (Vec::new(), 0));
    assert!(file.exists());
    assert_eq!(Store::backups(&p.boards, &p.main).unwrap().len(), copies);
}

#[test]
fn shots_of_dropped_findings_go_at_once_and_of_closed_tasks_after_the_term() {
    let p = Project::new();
    let board = Board::open(&p.boards, &p.main).unwrap();
    let add = |seed: u8| {
        let shot = found::image(vec![0xff, 0xd8, 0xff, seed]).unwrap();
        let no_sips = Path::new("no-such-sips");
        let id = found::add(&board, &p.main, "x", &[shot], no_sips, Timestamp::now()).unwrap().unwrap();
        (id, board.found().unwrap().pop().unwrap().shots.remove(0).path)
    };
    let (_, waiting) = add(1);
    let [dropped, open, fresh, old] = [2, 3, 4, 5].map(|seed| {
        let (id, file) = add(seed);
        board.drop_found(id).unwrap();
        file
    });
    let named = |id: &str, file: &Path, closed_days: Option<i64>| {
        let mut issue = task(id, closed_days.is_some());
        issue.notes = format!("до: {}", file.display());
        issue.closed_at =
            closed_days.map(|d| Timestamp::from_second(Timestamp::now().as_second() - d * 86400).unwrap());
        issue
    };
    let tasks = [named("t-1", &open, None), named("t-2", &fresh, Some(29)), named("t-3", &old, Some(31))];

    let (found, removed) = p.run(&tasks);
    let mut gone = [&dropped, &old].map(|f| f.file_name().unwrap().to_string_lossy().into_owned());
    gone.sort();
    assert_eq!(names(&found), gone);
    assert_eq!(removed.count, 2);
    assert!(!dropped.exists() && !old.exists());
    assert!(waiting.exists() && open.exists() && fresh.exists());
}

#[test]
fn a_queue_that_holds_its_own_lock_removes_only_what_it_was_given() {
    let p = Project::new();
    let at = p.work("t-1", true);
    git(&p.main, &["branch", "t-2"]);
    let board = Board::open(&p.boards, &p.main).unwrap();
    old(&board.log());
    let _lock = board.lock().unwrap();
    let tasks = [task("t-1", true), task("t-2", true)];
    let clean = Clean { held: true, ..p.clean() };
    let mut found = clean.scan(&tasks).unwrap();
    let kinds: Vec<Kind> = found.items.iter().map(|i| i.kind()).collect();
    assert_eq!(kinds, [Kind::Copies, Kind::Branches, Kind::Logs]);
    found.items.retain(|i| i.kind() == Kind::Logs);
    assert_eq!(clean.remove(&found.items, &tasks, &|_| {}).unwrap().count, 1);
    assert!(!board.log().exists() && at.exists());
    assert_eq!(p.branches(), ["main", "t-1", "t-2"]);
}

/// Включены ветки без копий, а копия у ветки появилась после списка: её никто убирать не разрешал.
#[test]
fn a_branch_that_got_a_copy_meanwhile_stays() {
    let p = Project::new();
    git(&p.main, &["branch", "t-1"]);
    let tasks = [task("t-1", true)];
    let clean = p.clean();
    let found = clean.scan(&tasks).unwrap();
    assert_eq!(found.items[0].kind(), Kind::Branches);
    git(&p.main, &["worktree", "add", "-q", &p.copy("t-1").display().to_string(), "t-1"]);
    assert_eq!(clean.remove(&found.items, &tasks, &|_| {}).unwrap().count, 0);
    assert!(p.copy("t-1").exists());
}

/// Здесь, а не в `tests/board.rs`: там чужие запуски сбивают проверки `running`, а он спрашивает один раз.
#[test]
#[allow(clippy::disallowed_methods)]
fn a_released_lock_is_taken_again_while_other_threads_start_programs() {
    let dir = TempDir::new().unwrap();
    let board = Board::open(dir.path(), Path::new("/p/shop")).unwrap();
    let stop = AtomicBool::new(false);
    let refused = thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                while !stop.load(Ordering::Relaxed) {
                    Command::new("true").status().unwrap();
                }
            });
        }
        let refused = (0..2000).filter(|_| Board::hold_waiting(board.dir()).is_none()).count();
        stop.store(true, Ordering::Relaxed);
        refused
    });
    assert_eq!(refused, 0);
}
