//! Дверь к задачам: в какое хранилище она ведёт из рабочей копии и из клона.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

use bdvr::board::Board;
use bdvr::engine::Raise;
use bdvr::rate::Level;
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
fn a_task_closed_since_the_raise_is_found_even_when_open_again() {
    let root = tempfile::tempdir().unwrap();
    let (home, project) = (root.path().join("home"), root.path().join("project"));
    std::fs::create_dir(&project).unwrap();
    git(&project, &["init", "-q"]);
    git(&project, &["commit", "-q", "--allow-empty", "-m", "x"]);
    let store = Store::create(&home.join(".config/bdvr"), &project, "shop", "Анна").unwrap();
    let id = store.add(&New { title: "Схема", ..New::default() }).unwrap();
    let door = Door::named(Kind::Own, &home, &project);
    let board = Board::open(&home.join(".config/bdvr"), &project).unwrap();
    let raise = |from: &str| {
        BTreeMap::from([(id.clone(), Raise { level: Level::Medium, from: from.into(), tried: Vec::new() })])
    };
    let gone = |raised| !door.reclosed(&board, &raised).unwrap().is_empty();

    // Закрывали ещё до подъёма: это не в счёт.
    store.close(&id).unwrap();
    store.reopen(&id).unwrap();
    assert!(!gone(raise("a")), "подъём без отметки помнят");
    door.mark_raises(&board, &raise("a")).unwrap();
    assert!(!gone(raise("a")));
    store.close(&id).unwrap();
    store.reopen(&id).unwrap();
    // Очередь пишет доску и после этого: отметку того же подъёма она не переписывает.
    door.mark_raises(&board, &raise("a")).unwrap();
    assert!(gone(raise("a")));
    // Новый подъём считают заново.
    assert!(!gone(raise("b")));
    door.mark_raises(&board, &raise("b")).unwrap();
    assert!(!gone(raise("b")));
}
