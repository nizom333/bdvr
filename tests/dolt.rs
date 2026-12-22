//! Серверы Dolt рабочих копий: вместо них — bash с именем `dolt`, исполняющий файл `sql-server`.

use std::cell::RefCell;
use std::fs;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use bdvr::dolt;
use bdvr::proc::alive;
use bdvr::work::Work;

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
    let work = Work { project: project.clone(), into: "main".into(), base: None, agreed: None };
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
