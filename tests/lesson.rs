//! Урок бага: кто внёс исправленные строки, по настоящему git.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;

use bdvr::lesson;
use bdvr::work::Work;
use tempfile::TempDir;

fn git(at: &Path, args: &[&str]) -> String {
    let out = Command::new("git").current_dir(at).args(args).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

fn commit(at: &Path, subject: &str, files: &[(&str, &str)]) -> String {
    for (name, body) in files {
        fs::write(at.join(name), body).unwrap();
    }
    git(at, &["add", "-A"]);
    git(at, &["commit", "-qm", subject]);
    git(at, &["rev-parse", "HEAD"])
}

/// `shop-1` пишет `a.rs`, `shop-2` — `цена.rs`, а коммит без ID — `c.rs`.
fn project(dir: &TempDir) -> (Work, String) {
    let at = dir.path().canonicalize().unwrap();
    git(&at, &["init", "-q", "-b", "main"]);
    git(&at, &["config", "user.name", "t"]);
    git(&at, &["config", "user.email", "t@t"]);
    commit(&at, "shop-1: вход", &[("a.rs", "fn total(a: u32) -> u32 {\n    let sum = a + 1;\n    sum\n}\n")]);
    commit(&at, "shop-2: цена (shop-2.1).", &[("цена.rs", "let price = base * 2;\nlet tax = price / 10;\n")]);
    let from = commit(&at, "черновик", &[("c.rs", "let lost = 1;\n")]);
    (Work { project: at, into: "main".into(), base: None, agreed: None, build: vec![] }, from)
}

fn found(work: &Work, from: &str, files: &[(&str, &str)]) -> lesson::Lesson {
    let to = commit(&work.project, "shop-3: починил", files);
    let ids = BTreeSet::from(["shop-1", "shop-2", "shop-2.1", "shop-3"]);
    lesson::find(work, &[(from.to_owned(), to)], "shop-3", &ids).unwrap()
}

#[test]
fn changed_and_removed_lines_name_the_tasks_that_wrote_them() {
    let dir = TempDir::new().unwrap();
    let (work, from) = project(&dir);
    let lesson = found(
        &work,
        &from,
        &[
            ("a.rs", "fn total(a: u32) -> u32 {\n    let sum = a;\n    sum\n}\n"),
            ("цена.rs", "let price = base * 2;\n"),
        ],
    );
    assert_eq!(lesson.tasks, ["shop-1", "shop-2", "shop-2.1"], "{lesson:?}");
    assert_eq!(lesson.commits.len(), 2, "{lesson:?}");
    assert_eq!(lesson.files, ["a.rs", "цена.rs"]);
}

#[test]
fn a_commit_without_a_task_id_leaves_the_author_unseen() {
    let dir = TempDir::new().unwrap();
    let (work, from) = project(&dir);
    let lesson = found(&work, &from, &[("c.rs", "let lost = 2;\n")]);
    assert_eq!((lesson.tasks.len(), lesson.commits.len()), (0, 1), "{lesson:?}");
}

#[test]
fn added_reformatted_and_moved_lines_blame_nobody() {
    let dir = TempDir::new().unwrap();
    let (work, from) = project(&dir);
    let lesson = found(
        &work,
        &from,
        &[
            // Только добавленная строка.
            ("c.rs", "let lost = 1;\nlet more = 2;\n"),
            // Переформатировано: отступы и разрыв строки.
            ("a.rs", "fn total(\n    a: u32,\n) -> u32 {\n  let sum = a + 1;\n  sum\n}\n"),
            // Перенесено в другой файл без изменений.
            ("цена.rs", "let price = base * 2;\n"),
            ("tax.rs", "    let tax = price / 10;\n"),
        ],
    );
    assert!(lesson.tasks.is_empty() && lesson.commits.is_empty(), "{lesson:?}");
}

#[test]
fn a_reformatting_commit_does_not_take_the_blame() {
    let dir = TempDir::new().unwrap();
    let (work, _) = project(&dir);
    let from =
        commit(&work.project, "shop-1: отступы", &[("цена.rs", "\tlet price = base * 2;\n\tlet tax = price / 10;\n")]);
    let lesson = found(&work, &from, &[("цена.rs", "\tlet price = base * 2;\n")]);
    assert_eq!(lesson.tasks, ["shop-2", "shop-2.1"], "{lesson:?}");
}

/// Команду `textconv` из настроек репозитория может вписать агент, а `blame` запускает её сам.
#[test]
fn the_search_runs_no_command_from_the_git_settings() {
    let dir = TempDir::new().unwrap();
    let (work, _) = project(&dir);
    let ran = work.project.join(".git/ran");
    git(&work.project, &["config", "diff.evil.textconv", &format!("touch '{}'; cat", ran.display())]);
    let from = commit(&work.project, "настройки", &[(".gitattributes", "*.rs diff=evil\n")]);
    let lesson = found(&work, &from, &[("c.rs", "let lost = 2;\n")]);
    assert_eq!(lesson.commits.len(), 1, "{lesson:?}");
    assert!(!ran.exists(), "выполнена чужая команда");
}
