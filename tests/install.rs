//! `make install`: в рабочей копии задачи (связанное дерево git) ничего не ставит, из корня ставит как раньше.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// Папка проекта с копией Makefile и поддельным `cargo`, который пишет свои аргументы в `cargo.log`.
/// Возвращает папку, где стоит Makefile, и корень теста (там же префикс установки).
fn project(name: &str) -> (PathBuf, PathBuf) {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("bin")).unwrap();
    let cargo = root.join("bin/cargo");
    let log = root.join("cargo.log");
    fs::write(&cargo, format!("#!/bin/sh\necho \"$@\" >> '{}'\n", log.display())).unwrap();
    make_executable(&cargo);
    (root.join("project"), root)
}

fn make_executable(path: &Path) {
    assert!(Command::new("chmod").arg("+x").arg(path).status().unwrap().success());
}

fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .current_dir(dir)
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?}");
}

fn install(at: &Path, root: &Path) -> Output {
    let path = format!("{}:{}", root.join("bin").display(), std::env::var("PATH").unwrap());
    Command::new("make")
        .arg("install")
        .arg(format!("PREFIX={}", root.join("prefix").display()))
        .current_dir(at)
        .env("PATH", path)
        .output()
        .unwrap()
}

fn text(out: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr))
}

#[test]
fn make_install_in_a_queue_worktree_installs_nothing() {
    let (project, root) = project("install-worktree");
    fs::create_dir_all(&project).unwrap();
    git(&project, &["init", "-q"]);
    git(&project, &["commit", "-q", "--allow-empty", "-m", "a"]);
    let at = project.join(".claude/worktrees/bdvr-9vk.19");
    git(&project, &["worktree", "add", "-q", "-b", "task", at.to_str().unwrap()]);
    fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/Makefile"), at.join("Makefile")).unwrap();

    let out = install(&at, &root);
    let shown = text(&out);
    assert!(!out.status.success(), "{shown}");
    assert!(shown.contains("cargo build"), "{shown}");
    assert!(!root.join("cargo.log").exists(), "cargo не должен был ставить программу");
    assert!(!root.join("prefix").exists(), "в префикс ничего не попало");
}

#[test]
fn make_install_from_the_project_root_still_installs() {
    let (project, root) = project("install-root");
    fs::create_dir_all(&project).unwrap();
    // Свой репозиторий: иначе git нашёл бы объемлющий (эта папка лежит внутри рабочей копии).
    git(&project, &["init", "-q"]);
    fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/Makefile"), project.join("Makefile")).unwrap();
    let bin = root.join("prefix/bin");
    fs::create_dir_all(&bin).unwrap();
    fs::write(bin.join("bdvr"), "#!/bin/sh\necho bdvr 0.0.0\n").unwrap();
    make_executable(&bin.join("bdvr"));

    let out = install(&project, &root);
    assert!(out.status.success(), "{}", text(&out));
    let log = fs::read_to_string(root.join("cargo.log")).unwrap();
    assert!(log.starts_with("install --path ."), "{log}");
}
