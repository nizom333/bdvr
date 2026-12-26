//! Проверка проекта по нажатию человека: что лежит в `.bdvr/check` и как его запускают.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::Duration;

use bdvr::checkfile::{self, Committed};

/// Дом и в нём проект-репозиторий на ветке `develop`.
fn stand() -> (tempfile::TempDir, PathBuf) {
    let home = tempfile::tempdir().unwrap();
    let project = home.path().join("shop");
    fs::create_dir_all(project.join(".bdvr")).unwrap();
    git(&project, &["init", "-q", "-b", "develop"]);
    (home, project)
}

fn git(project: &Path, args: &[&str]) {
    let done = Command::new("git")
        .arg("-C")
        .arg(project)
        .args(["-c", "user.name=a", "-c", "user.email=a@b", "-c", "commit.gpgsign=false"])
        .args(args)
        .status()
        .unwrap();
    assert!(done.success(), "{args:?}");
}

fn script(project: &Path, text: &str) {
    fs::write(project.join(".bdvr/check"), text).unwrap();
}

fn run(home: &Path, project: &Path) -> anyhow::Result<Option<checkfile::Outcome>> {
    let shown = fs::read_to_string(project.join(".bdvr/check")).unwrap_or_default();
    checkfile::run(home, project, &shown)
}

fn committed(project: &Path) -> Committed {
    checkfile::read(project).unwrap().unwrap().committed
}

#[test]
fn the_file_is_read_and_it_is_said_whether_it_is_committed() {
    let (_home, project) = stand();
    assert_eq!(checkfile::read(&project).unwrap(), None);
    script(&project, "echo one\n");
    assert_eq!(committed(&project), Committed::No);
    git(&project, &["add", ".bdvr/check"]);
    git(&project, &["commit", "-qm", "check"]);
    let shown = checkfile::read(&project).unwrap().unwrap();
    assert_eq!(
        (shown.name.as_str(), shown.text.as_str(), shown.committed),
        (".bdvr/check", "echo one\n", Committed::Yes)
    );
    script(&project, "echo two\n");
    assert_eq!(committed(&project), Committed::Changed);
}

#[cfg(unix)]
#[test]
fn a_link_is_neither_shown_nor_run() {
    let (home, project) = stand();
    let secret = home.path().join("secret");
    fs::write(&secret, "echo KEY > leaked\n").unwrap();
    std::os::unix::fs::symlink(&secret, project.join(".bdvr/check")).unwrap();
    assert!(checkfile::read(&project).is_err());
    assert!(run(home.path(), &project).is_err());
    assert!(!project.join("leaked").exists());
}

#[test]
fn it_runs_in_the_project_folder_as_the_queue_runs_it() {
    let (home, project) = stand();
    script(&project, "pwd -P\necho into=$BDV_INTO task=$BDV_TASK\necho bad >&2\nexit 3\n");
    let done = run(home.path(), &project).unwrap().unwrap();
    assert_eq!((done.code, done.minutes), (Some(3), 20));
    let folder = fs::canonicalize(&project).unwrap();
    assert_eq!(done.tail, format!("{}\ninto=develop task=develop\nbad", folder.display()));
    assert!(!project.join(".bdvr/check.log").exists(), "в проекте ничего не оставлено");
}

#[test]
fn a_second_run_over_a_going_one_does_not_start() {
    let (home, project) = stand();
    script(&project, "echo x >> runs\nwhile [ ! -e go ]; do sleep 0.05; done\n");
    let (at, of) = (home.path().to_owned(), project.clone());
    let first = thread::spawn(move || run(&at, &of).unwrap());
    while !project.join("runs").exists() {
        thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(run(home.path(), &project).unwrap(), None);
    fs::write(project.join("go"), "").unwrap();
    assert_eq!(first.join().unwrap().unwrap().code, Some(0));
    assert_eq!(fs::read_to_string(project.join("runs")).unwrap(), "x\n");
}

#[test]
fn a_file_changed_since_it_was_shown_is_not_run() {
    let (home, project) = stand();
    script(&project, "echo x > runs\n");
    assert!(checkfile::run(home.path(), &project, "exit 0\n").is_err());
    assert!(!project.join("runs").exists());
}
