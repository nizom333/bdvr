//! Дверь к задачам: в какое хранилище она ведёт из рабочей копии и из клона.

use std::path::Path;
use std::process::Command;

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
