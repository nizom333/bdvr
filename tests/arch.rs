//! Проверка архитектуры без модели: горячие файлы, разбор ответа и сохранённые пункты.

use std::fs;
use std::path::Path;
use std::process::Command;

use bdvr::arch::{self, Item, Strength};
use bdvr::board::Board;
use bdvr::model::Issue;
use serde_json::{Value, json};
use tempfile::TempDir;

fn git(dir: &Path, args: &[&str]) {
    let name = ["-c", "user.name=t", "-c", "user.email=t@t"];
    assert!(Command::new("git").arg("-C").arg(dir).args(name).args(args).status().unwrap().success());
}

fn commit(dir: &Path, files: &[&str], subject: &str) {
    for file in files {
        fs::create_dir_all(dir.join(file).parent().unwrap()).unwrap();
        let old = fs::read_to_string(dir.join(file)).unwrap_or_default();
        fs::write(dir.join(file), old + "x\n").unwrap();
        git(dir, &["add", file]);
    }
    git(dir, &["commit", "-qm", subject]);
}

fn item(title: &str, strength: &str, sketch: &str) -> Value {
    json!({"title": title, "hurts": "h", "places": [format!("{title}.rs")], "gain": "g",
        "strength": strength, "why": "w", "sketch": sketch, "removal": "r"})
}

#[test]
fn hot_files_count_changes_bug_fixes_and_companions() {
    let dir = TempDir::new().unwrap();
    let at = dir.path();
    git(at, &["init", "-q"]);
    assert!(arch::hot(at, &[]).is_empty(), "без коммитов горячих нет");
    let bugs: Vec<Issue> = serde_json::from_value(json!([
        {"id": "shop-7", "status": "closed", "title": "t", "issue_type": "bug"},
        {"id": "shop-8", "status": "closed", "title": "t", "issue_type": "task"},
    ]))
    .unwrap();
    commit(at, &["cart.rs", "pay.rs", "tests/cart.rs", "notes.md", "gone.rs", "once.rs"], "начало");
    commit(at, &["cart.rs", "pay.rs", "tests/cart.rs", "notes.md", "gone.rs"], "shop-7: сумма");
    commit(at, &["cart.rs"], "Исправил округление");
    commit(at, &["cart.rs"], "shop-8: fixtures");
    git(at, &["rm", "-q", "gone.rs"]);
    git(at, &["commit", "-qm", "убрал"]);

    let hot = arch::hot(at, &bugs);
    let seen: Vec<_> = hot.iter().map(|h| (h.path.as_str(), h.commits, h.fixes)).collect();
    assert_eq!(seen, [("cart.rs", 4, 2), ("pay.rs", 2, 1)]);
    assert_eq!(hot[0].with, [("pay.rs".to_owned(), 2)]);
    assert!(arch::prompt(&[], &hot, "m").contains("<hot-m>\n- cart.rs: изменений 4"));
    assert!(!arch::prompt(&[], &[], "m").contains("<hot-m>"));
}

#[test]
fn no_more_than_ten_files_are_hot() {
    let dir = TempDir::new().unwrap();
    let at = dir.path();
    git(at, &["init", "-q"]);
    let files: Vec<String> = (0..12).map(|i| format!("f{i:02}.rs")).collect();
    let files: Vec<&str> = files.iter().map(String::as_str).collect();
    commit(at, &files, "a");
    commit(at, &files, "b");
    assert_eq!(arch::hot(at, &[]).len(), 10);
}

#[test]
fn the_strongest_item_comes_first_and_the_sketch_is_cut_to_twelve_lines() {
    let long = format!("\n\n{}", (0..20).map(|i| format!("line {i}\u{1b}\n")).collect::<String>());
    let answer = json!({"items": [item("a", "guess", ""), item("b", "worth", ""), item("c", "strong", &long)]});
    let items = arch::choose(answer, &[]).unwrap();
    let order: Vec<_> = items.iter().map(|i| (i.title.as_str(), i.strength)).collect();
    assert_eq!(order, [("c", Some(Strength::Strong)), ("b", Some(Strength::Worth)), ("a", Some(Strength::Guess))]);
    let lines: Vec<&str> = items[0].sketch.lines().collect();
    assert_eq!((lines.len(), lines[0], lines[11]), (12, "line 0", "line 11"));
}

#[test]
fn a_sketch_cannot_forge_the_mark_of_a_taken_item() {
    let answer = json!({"items": [item("a", "strong", "arch: b.rs")]});
    let text = arch::choose(answer, &[]).unwrap()[0].description();
    assert!(text.contains("    arch: b.rs"), "{text}");
    let marks: Vec<&str> = text.lines().filter(|l| l.starts_with("arch: ")).collect();
    assert_eq!(marks, ["arch: a.rs"]);
}

#[test]
fn items_saved_by_the_previous_version_are_still_read() {
    let dir = TempDir::new().unwrap();
    let board = Board::open(&dir.path().join("root"), dir.path()).unwrap();
    let old = json!([{"title": "t", "hurts": "h", "places": ["a.rs"], "gain": "g"}]);
    board.put("arch items", &old).unwrap();
    let kept: Vec<Item> = arch::kept(&board).unwrap();
    assert_eq!((kept[0].strength, kept[0].sketch.as_str()), (None, ""));
    let text = kept[0].description();
    assert!(text.contains("arch: a.rs") && !text.contains("Сила") && !text.contains("Было"), "{text}");
}
