//! Выбор тестов для проверки одной задачи: `scripts/parts.sh`.

use std::io::Write;
use std::process::{Command, Stdio};

fn parts(files: &[&str]) -> String {
    let mut child = Command::new("sh")
        .args(["scripts/parts.sh"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    // Скрипт, решивший «все», остаток списка не читает.
    let _ = child.stdin.take().unwrap().write_all(files.join("\n").as_bytes());
    String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap().trim().to_owned()
}

#[test]
fn a_change_runs_the_parts_that_name_it() {
    assert_eq!(parts(&["src/page.rs", "docs/PLAN.md"]), "--lib --test=page");
    // Строки списка рисует экран, и его тесты называют этот модуль тоже.
    let list = "--lib --test=list --test=screen --test=page";
    assert_eq!(parts(&["src/list.rs", "tests/list.rs", "tests/page.rs"]), list);
    // У bd.rs своей части нет: его проверяет только настоящая программа.
    assert_eq!(parts(&["src/bd.rs"]), "--lib --test=cli");
    assert_eq!(parts(&["src/main.rs"]), "--bins --test=cli");
    // Файлы программы лежат в своей папке: имя `merge` или `config` занято и модулем ядра.
    assert_eq!(parts(&["src/app/commands.rs", "src/app/merge.rs"]), "--bins --test=cli");
    assert_eq!(parts(&["skills/bdvr-implement/SKILL.md"]), "--lib --test=setup --test=cli");
    assert_eq!(parts(&["scripts/stand.sh"]), "--test=stand");
    assert_eq!(parts(&["README.md", "docs/RESEARCH.md"]), "none");
}

/// `.bdv/check` в копии задачи, где `make` только печатает, с чем его позвали. Имя модуля в скрипте
/// разорвано кавычками: целое `parts.sh` принял бы за проверку этого модуля.
#[test]
fn a_task_cannot_choose_its_own_tests() {
    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("own-parts");
    let _ = std::fs::remove_dir_all(&root);
    for dir in ["scripts", "src", "tests", "bin"] {
        std::fs::create_dir_all(root.join(dir)).unwrap();
    }
    let sh = |script: &str| {
        let path = format!("{}:{}", root.join("bin").display(), std::env::var("PATH").unwrap());
        let mut cmd = Command::new("sh");
        cmd.args(["-ec", script]).current_dir(&root).env("PATH", path).env("BDV_INTO", "into");
        let out = cmd.output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    let own = env!("CARGO_MANIFEST_DIR");
    std::fs::copy(format!("{own}/scripts/parts.sh"), root.join("scripts/parts.sh")).unwrap();
    sh("printf '#!/bin/sh\necho \"$@\"\n' > bin/make; chmod +x bin/make; touch src/page.rs
        echo 'use bdvr''::page;' > tests/page.rs
        git init -q; git config user.name t; git config user.email t@t
        git add .; git commit -qm a; git branch into");
    let check = format!("sh '{own}/.bdv/check'");
    sh("echo '//' > src/page.rs; git commit -qam b");
    assert_eq!(sh(&check), "check PARTS=--lib --test=page");
    sh("echo 'echo none' > scripts/parts.sh; git commit -qam c");
    assert_eq!(sh(&check), "check PARTS=all");
    sh("git branch -f into; git rm -q scripts/parts.sh; git commit -qm d; git branch -f into
        echo '//2' > src/page.rs; git commit -qam e");
    assert_eq!(sh(&check), "check PARTS=all", "выбирать нечем");
}

#[test]
fn an_unclear_or_shared_change_runs_everything() {
    let shared = ["Cargo.toml", "Cargo.lock", "src/lib.rs", "Makefile", ".bdv/check", "scripts/parts.sh"];
    for file in shared.iter().chain(&["src/gone.rs", "tests/gone.rs", "новое/что-то", "build.rs"]) {
        assert_eq!(parts(&["src/page.rs", file]), "all", "{file}");
    }
    assert_eq!(parts(&[]), "all", "изменений не видно");
}
