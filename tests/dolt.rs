//! Серверы Dolt рабочих копий: вместо них — bash с именем `dolt`, исполняющий файл `sql-server`.

use std::cell::RefCell;
use std::fs;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use bdvr::clean::Clean;
use bdvr::dolt::{self, Lost};
use bdvr::proc::alive;
use bdvr::work::Work;
use jiff::Timestamp;

/// Процесс с рабочей папкой `dir`; убивается в конце теста, кто бы ни упал.
struct Server(u32);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = Command::new("kill").args(["-KILL", &self.0.to_string()]).output();
    }
}

fn start(dir: &Path, name: &str, on_term: &str) -> Server {
    fs::create_dir_all(dir).unwrap();
    let ready = dir.join("ready");
    let _ = fs::remove_file(&ready);
    fs::write(dir.join("sql-server"), format!("trap {on_term} TERM\n: > ready\nwhile :; do sleep 0.1; done\n"))
        .unwrap();
    let mut child = Command::new("/bin/bash").arg0(name).arg("sql-server").current_dir(dir).spawn().unwrap();
    let server = Server(child.id());
    // Без этого убитый остался бы зомби и считался бы живым.
    thread::spawn(move || child.wait());
    let until = Instant::now() + Duration::from_secs(10);
    while !ready.exists() {
        assert!(Instant::now() < until, "подделка не запустилась");
        thread::sleep(Duration::from_millis(10));
    }
    server
}

/// Проект и его копия задачи; русские буквы в пути — `lsof` их без локали искажает.
fn places() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("проект");
    let copy = project.join(".claude/worktrees/t-1");
    fs::create_dir_all(copy.join(".beads")).unwrap();
    fs::create_dir_all(project.join(".beads")).unwrap();
    (dir, project, copy)
}

fn note(copy: &Path, server: &Server) {
    fs::write(copy.join(".beads/dolt-server.pid"), format!("{}\n", server.0)).unwrap();
}

fn stop(copy: &Path, project: &Path) -> Vec<String> {
    let said = RefCell::new(Vec::new());
    dolt::stop(copy, project, &|t| said.borrow_mut().push(t.to_owned()));
    said.into_inner()
}

#[test]
fn the_server_of_the_copy_is_stopped() {
    let (_dir, project, copy) = places();
    let server = start(&copy.join(".beads/dolt"), "dolt", "'exit 0'");
    note(&copy, &server);
    assert_eq!(stop(&copy, &project), Vec::<String>::new());
    assert!(!alive(server.0));
    // Повторно, с тем же номером умершего процесса, — молча.
    assert_eq!(stop(&copy, &project), Vec::<String>::new());
}

#[test]
fn foreign_servers_and_other_programs_are_left_alone() {
    let (dir, project, copy) = places();
    let main = start(&project.join(".beads/dolt"), "dolt", "'exit 0'");
    let other = start(&dir.path().join("другой/.beads/dolt"), "dolt", "'exit 0'");
    let twin = start(&project.join(".claude/worktrees/t-10/.beads/dolt"), "dolt", "'exit 0'");
    let not_dolt = start(&copy.join("app"), "server", "'exit 0'");
    for server in [&main, &other, &twin, &not_dolt] {
        note(&copy, server);
        assert_eq!(stop(&copy, &project), Vec::<String>::new());
        assert!(alive(server.0));
    }
    // Копией названа сама папка проекта или та, что его содержит: сервер основной базы цел.
    for at in [project.clone(), dir.path().to_owned()] {
        fs::create_dir_all(at.join(".beads")).unwrap();
        note(&at, &main);
        stop(&at, &project);
        assert!(alive(main.0), "{}", at.display());
    }
    for text in ["", "мусор", "0", "-1"] {
        fs::write(copy.join(".beads/dolt-server.pid"), text).unwrap();
        assert_eq!(stop(&copy, &project), Vec::<String>::new(), "{text}");
    }
}

#[test]
fn a_server_that_stays_is_one_line() {
    let (_dir, project, copy) = places();
    let server = start(&copy.join(".beads/dolt"), "dolt", "''");
    note(&copy, &server);
    let said = stop(&copy, &project);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("t-1") && said[0].contains(&server.0.to_string()), "{said:?}");
    assert!(alive(server.0), "силой не убиваем");
}

#[test]
fn removing_a_copy_stops_its_server() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().canonicalize().unwrap().join("p");
    fs::create_dir_all(&project).unwrap();
    let git = |args: &[&str]| {
        let id = ["-c", "user.name=t", "-c", "user.email=t@t"];
        assert!(Command::new("git").arg("-C").arg(&project).args(id).args(args).status().unwrap().success());
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["commit", "-q", "--allow-empty", "-m", "x"]);
    fs::write(project.join(".git/info/exclude"), "dolt/\nready\nsql-server\ndolt-server.pid\n.claude/\n").unwrap();
    let work = Work { project: project.clone(), into: "main".into(), base: None, agreed: None, build: vec![] };
    for lifted in [false, true] {
        let copy = if lifted { work.lay("t", "main", &|_| {}).unwrap() } else { work.dir("t-1") };
        if !lifted {
            work.start("t-1").unwrap();
        }
        let server = start(&copy.join(".beads/dolt"), "dolt", "'exit 0'");
        note(&copy, &server);
        if lifted {
            work.lift(&copy, &|_| {}).unwrap();
        } else {
            work.tidy("t-1", &|_| {}).unwrap();
        }
        assert!(!copy.exists() && !alive(server.0), "lifted: {lifted}");
    }
}

/// Осиротевшие серверы этого теста: на компьютере бывают и чужие.
fn lost(dir: &tempfile::TempDir) -> Vec<Lost> {
    let root = dir.path().canonicalize().unwrap();
    let mut all: Vec<Lost> = dolt::lost().into_iter().filter(|l| l.project.starts_with(&root)).collect();
    all.sort_by(|a, b| a.project.cmp(&b.project));
    all
}

#[test]
fn servers_of_vanished_projects_are_found_and_stopped() {
    let (dir, project, copy) = places();
    let live = start(&project.join(".beads/dolt"), "dolt", "'exit 0'");
    let orphan = start(&copy.join(".beads/dolt"), "dolt", "'exit 0'");
    assert_eq!(lost(&dir), [], "обе папки на месте");
    fs::remove_dir_all(&copy).unwrap();
    let found = lost(&dir);
    assert_eq!(found.iter().map(|l| l.pid).collect::<Vec<_>>(), [orphan.0], "{found:?}");
    assert_eq!(found[0].project, project.canonicalize().unwrap().join(".claude/worktrees/t-1"));
    assert!(found[0].memory > 100_000, "память — в байтах: {found:?}");
    assert_eq!(dolt::stop_lost(&found[0]), Some(true));
    assert!(!alive(orphan.0) && alive(live.0));
    assert_eq!(dolt::stop_lost(&found[0]), None, "уже остановлен");
}

#[test]
fn a_server_is_not_lost_while_anything_is_unclear() {
    let (dir, project, copy) = places();
    // Базу удалили, а проект жив; диск проекта отключён: нет и папки над ним; программа не bd или не dolt.
    let emptied = start(&project.join(".beads/dolt"), "dolt", "'exit 0'");
    let unplugged = start(&dir.path().join("диск/проекты/п/.beads/dolt"), "dolt", "'exit 0'");
    let own = start(&dir.path().join("своя/папка/база"), "dolt", "'exit 0'");
    let other = start(&copy.join(".beads/dolt"), "server", "'exit 0'");
    for gone in [project.join(".beads"), dir.path().join("диск"), dir.path().join("своя"), copy.clone()] {
        fs::remove_dir_all(gone).unwrap();
    }
    assert_eq!(lost(&dir), []);
    // Папка вернулась, пока список читали: сервер снова чей-то.
    let back = Lost { pid: emptied.0, project: project.clone(), memory: 0 };
    assert_eq!(dolt::stop_lost(&back), None);
    for server in [&emptied, &unplugged, &own, &other] {
        assert!(alive(server.0));
    }
}

/// Редкие знаки `lsof` пишет не как есть: такой папки не нашлось бы, хотя проект жив.
#[test]
fn a_live_project_with_a_rare_name_keeps_its_server() {
    let (dir, ..) = places();
    let names = ["семья\u{1f468}\u{200d}\u{1f469}", "обратная\\черта", "мягкий\u{ad}перенос"];
    let servers = names.map(|name| start(&dir.path().join(name).join(".beads/dolt"), "dolt", "'exit 0'"));
    assert_eq!(lost(&dir), []);
    drop(servers);
}

#[test]
fn clean_stops_what_is_lost_and_names_what_stays() {
    let (dir, project, copy) = places();
    let other = project.join(".claude/worktrees/t-2");
    let easy = start(&copy.join(".beads/dolt"), "dolt", "'exit 0'");
    let stubborn = start(&other.join(".beads/dolt"), "dolt", "''");
    for gone in [&copy, &other] {
        fs::remove_dir_all(gone).unwrap();
    }
    let work = Work { project: project.clone(), into: String::new(), base: None, agreed: None, build: vec![] };
    let root = dir.path().join("доски");
    let clean =
        Clean { work, root, log_days: 30, keep_days: 30, now: Timestamp::now(), servers: lost(&dir), held: false };
    let found = clean.scan(&[]).unwrap();
    let said = RefCell::new(Vec::new());
    let done = clean.remove(&found.items, &[], &|t| said.borrow_mut().push(t.to_owned())).unwrap();
    let named = |line: &str, server: &Server| line.contains(&format!("процесс {} ", server.0));
    assert!(done.count == 1 && named(&said.borrow()[0], &easy) && !alive(easy.0), "{done:?} {said:?}");
    assert!(done.kept.len() == 1 && named(&done.kept[0], &stubborn) && alive(stubborn.0), "{done:?}");
}
