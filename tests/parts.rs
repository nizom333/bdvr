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
    assert_eq!(parts(&["src/tree.rs", "tests/tree.rs", "tests/page.rs"]), "--lib --test=tree --test=page");
    // У bd.rs своей части нет: его проверяет только настоящая программа.
    assert_eq!(parts(&["src/bd.rs"]), "--lib --test=cli");
    assert_eq!(parts(&["src/main.rs"]), "--bins --test=cli");
    assert_eq!(parts(&["skills/bdvr-implement/SKILL.md"]), "--lib --test=setup --test=cli");
    assert_eq!(parts(&["README.md", "docs/RESEARCH.md"]), "none");
}

#[test]
fn an_unclear_or_shared_change_runs_everything() {
    let shared = ["Cargo.toml", "Cargo.lock", "src/lib.rs", "Makefile", ".bdv/check", "scripts/parts.sh"];
    for file in shared.iter().chain(&["src/gone.rs", "tests/gone.rs", "новое/что-то", "build.rs"]) {
        assert_eq!(parts(&["src/page.rs", file]), "all", "{file}");
    }
    assert_eq!(parts(&[]), "all", "изменений не видно");
}
