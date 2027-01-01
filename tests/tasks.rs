//! Дверь к задачам: в какое хранилище она ведёт из рабочей копии и из клона.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

use bdvr::board::Board;
use bdvr::forest::Forest;
use bdvr::model::Status;
use bdvr::store::{New, Store};
use bdvr::tasks::{Door, Kind};

fn git(dir: &Path, args: &[&str]) {
    let who = ["-c", "user.name=t", "-c", "user.email=t@t"];
    let out = Command::new("git").arg("-C").arg(dir).args(who).args(args).output().unwrap();
    assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn a_worktree_reaches_the_real_store_and_a_clone_does_not() {
    let root = tempfile::tempdir().unwrap();
    let (home, project) = (root.path().join("home"), root.path().join("project"));
    std::fs::create_dir(&project).unwrap();
    git(&project, &["init", "-q"]);
    git(&project, &["commit", "-q", "--allow-empty", "-m", "x"]);
    git(&project, &["worktree", "add", "-q", "../copy"]);
    git(root.path(), &["clone", "-q", "project", "clone"]);
    let store = Store::create(&home.join(".config/bdvr"), &project, "shop", "Анна").unwrap();
    let id = store.add(&New { title: "Схема", ..New::default() }).unwrap();

    let door = Door::named(Kind::Own, &home, &project);
    door.at(&root.path().join("copy")).comment(&id, "из рабочей копии").unwrap();
    assert_eq!(door.comments(&id).unwrap().len(), 1);
    let clone = door.at(&root.path().join("clone"));
    assert!(clone.list().is_err() && clone.close(&id).is_err());
    assert!(!door.list().unwrap()[0].closed());
}

#[test]
fn a_task_closed_since_its_session_is_found_even_when_open_again() {
    let root = tempfile::tempdir().unwrap();
    let (home, project) = (root.path().join("home"), root.path().join("project"));
    std::fs::create_dir(&project).unwrap();
    git(&project, &["init", "-q"]);
    git(&project, &["commit", "-q", "--allow-empty", "-m", "x"]);
    let store = Store::create(&home.join(".config/bdvr"), &project, "shop", "Анна").unwrap();
    let id = store.add(&New { title: "Схема", ..New::default() }).unwrap();
    let door = Door::named(Kind::Own, &home, &project);
    let board = Board::open(&home.join(".config/bdvr"), &project).unwrap();
    let mark = |session: Option<&str>| {
        door.mark_closures(&board, &BTreeMap::from([(id.clone(), session.map(str::to_owned))])).unwrap();
    };
    let gone = || !door.reclosed(&board, [&id]).unwrap().is_empty();

    // Закрывали ещё до сессии: это не в счёт.
    store.close(&id).unwrap();
    store.reopen(&id).unwrap();
    assert!(!gone(), "задачу без отметки помнят");
    mark(Some("a"));
    assert!(!gone());
    store.close(&id).unwrap();
    store.reopen(&id).unwrap();
    // Очередь пишет доску и после этого: отметку той же сессии и задачи без сессии не переписывают.
    mark(Some("a"));
    mark(None);
    assert!(gone());
    // Новую сессию считают заново.
    mark(Some("b"));
    assert!(!gone());
}

/// Мелкое замечание ревью: повтор после сбоя узнаёт свою задачу по отметке, даже закрытую.
#[test]
fn a_marked_task_is_made_once_and_waits_outside_the_epic() {
    let root = tempfile::tempdir().unwrap();
    let (home, project) = (root.path().join("home"), root.path().join("project"));
    std::fs::create_dir(&project).unwrap();
    git(&project, &["init", "-q"]);
    git(&project, &["commit", "-q", "--allow-empty", "-m", "x"]);
    let store = Store::create(&home.join(".config/bdvr"), &project, "shop", "Анна").unwrap();
    let epic = store.add(&New { title: "Оплата", issue_type: "epic", ..New::default() }).unwrap();
    let door = Door::named(Kind::Own, &home, &project);
    let add = |mark: &str| door.found_once(Some(&epic), "Опечатка", &format!("{mark}\n\nтекст"), mark).unwrap();
    let id = add("Отметка: 1.");
    assert_eq!(add("Отметка: 1."), id);
    let forest = Forest::new(door.list().unwrap());
    assert_eq!(forest.get(&id).unwrap().status, Status::Deferred);
    assert!(forest.open_in(&epic).is_empty(), "эпик её не ждёт");
    // Человек взялся за неё сам: обратно её не откладывают.
    door.undefer(&id).unwrap();
    assert_eq!(add("Отметка: 1."), id);
    assert_eq!(door.list().unwrap().iter().find(|is| is.id == id).unwrap().status, Status::Open);
    door.close(&id).unwrap();
    assert_eq!(add("Отметка: 1."), id);
    assert_ne!(add("Отметка: 2."), id);
}
