//! Уборка: что находит скрипт, что из этого видит модель и какие задачи выходят.

use std::fs;
use std::path::Path;
use std::process::Command;

use bdvr::board::Board;
use bdvr::forest;
use bdvr::model::{Issue, Status};
use bdvr::review::{self, Finding};
use bdvr::store::Store as Own;
use bdvr::tasks::{Door, Kind as Store};
use bdvr::tidy::{self, Kind, Spot};
use jiff::Timestamp;
use serde_json::json;
use tempfile::TempDir;

fn git(dir: &Path, args: &[&str]) {
    let name = ["-c", "user.name=t", "-c", "user.email=t@t"];
    assert!(Command::new("git").arg("-C").arg(dir).args(name).args(args).status().unwrap().success());
}

fn put(dir: &Path, file: &str, text: &str) {
    fs::create_dir_all(dir.join(file).parent().unwrap()).unwrap();
    fs::write(dir.join(file), text).unwrap();
}

/// Строки, которых больше нигде нет.
fn lines(tag: &str, n: usize) -> String {
    (0..n).map(|i| format!("    {tag}_call({i});\n")).collect()
}

fn keys(spots: &[Spot]) -> Vec<String> {
    spots.iter().map(Spot::key).collect()
}

fn spot(kind: Kind, paths: &[&str], name: &str) -> Spot {
    let paths: Vec<String> = paths.iter().map(ToString::to_string).collect();
    Spot { kind, lines: vec![1; paths.len()], paths, name: name.into(), size: 120, commits: 2 }
}

#[test]
fn the_script_finds_long_repeated_skipped_and_hot_code() {
    let dir = TempDir::new().unwrap();
    let at = dir.path();
    git(at, &["init", "-q"]);
    put(
        at,
        "src/cart.rs",
        &format!("pub fn total(\n    a: u32,\n) -> u32 {{\n{}}}\n\nfn small() {{}}\n", lines("cart", 120)),
    );
    put(at, "src/pay.py", &format!("def pay(x):\n{}\n\ndef other():\n    pass\n", lines("pay", 101)));
    put(at, "src/big.go", &(0..1001).map(|i| format!("var v{i} = {i}\n")).collect::<String>());
    let same = lines("same", 14);
    put(at, "src/a.ts", &format!("start_a();\n{same}end_a();\n"));
    put(at, "src/b.ts", &format!("start_b();\n{same}end_b();\n"));
    put(at, "tests/cart.test.ts", &format!("it.skip('sum', () => {{}});\n{same}"));
    put(at, "vendor/lib.rs", &format!("fn vendored() {{\n{}}}\n", lines("lib", 200)));
    put(at, "docs/long.md", &"строка\n".repeat(3000));
    put(at, "new.rs", &format!("fn untracked() {{\n{}}}\n", lines("new", 200)));
    git(at, &["add", "src", "tests", "vendor", "docs"]);
    git(at, &["commit", "-qm", "0"]);
    for i in 1..13 {
        put(at, "src/hot.sh", &format!("echo {i}\n"));
        git(at, &["add", "src"]);
        git(at, &["commit", "-qm", "x"]);
    }
    assert!(tidy::scan(at).iter().all(|s| s.kind != Kind::Hot), "двенадцать коммитов — ещё не часто");
    put(at, "src/hot.sh", "echo last\n");
    git(at, &["add", "src"]);
    git(at, &["commit", "-qm", "x"]);

    let spots = tidy::scan(at);
    assert_eq!(
        keys(&spots),
        [
            "function src/cart.rs total",
            "function src/pay.py pay",
            "repeat src/a.ts + src/b.ts",
            "skipped tests/cart.test.ts",
            "file src/big.go",
            "hot src/hot.sh",
        ]
    );
    assert_eq!((spots[0].lines[0], spots[0].size), (1, 124));
    assert_eq!((spots[2].lines.as_slice(), spots[2].size), (&[2, 2][..], 14));
}

#[test]
fn a_place_becomes_a_task_or_is_hidden_and_is_not_shown_again() {
    let dir = TempDir::new().unwrap();
    let (home, at) = (dir.path().join("home"), dir.path().join("shop"));
    fs::create_dir_all(&at).unwrap();
    git(&at, &["init", "-q"]);
    put(&at, "src/cart.rs", &format!("fn total() {{\n{}}}\n", lines("cart", 120)));
    put(&at, "src/big.go", &(0..1001).map(|i| format!("var v{i} = {i}\n")).collect::<String>());
    git(&at, &["add", "src"]);
    git(&at, &["commit", "-qm", "0"]);
    let board = Board::open(&dir.path().join("boards"), &at).unwrap();
    Own::create(&home.join(".config/bdvr"), &at, "shop", "Анна").unwrap();
    let tasks = Door::named(Store::Own, &home, &at);
    let places = || tidy::places(&at, &tasks.list().unwrap(), &[], &tidy::hidden(&board).unwrap());

    let found = places();
    assert_eq!(keys(&found), ["function src/cart.rs total", "file src/big.go"]);
    let id = tidy::record(&tasks, &found[0]).unwrap();
    let task = tasks.list().unwrap().into_iter().find(|is| is.id == id).unwrap();
    assert_eq!(task.status, Status::Deferred, "за задачу берётся только человек");
    assert_eq!(task.title, "Разделить функцию total в cart.rs");
    assert!(task.labels.contains(&"group:tidy".to_owned()), "{:?}", task.labels);
    assert!(task.description.contains("- `src/cart.rs`"), "{}", task.description);
    tidy::hide(&board, &found[1]).unwrap();
    assert!(places().is_empty(), "{:?}", places());
}

#[test]
fn known_places_and_files_in_work_are_not_shown_again() {
    let all = || {
        let mut all = vec![spot(Kind::Function, &["src/a.rs"], "one"), spot(Kind::Function, &["src/a.rs"], "two")];
        all.extend((0..6).map(|i| spot(Kind::File, &[&format!("src/f{i}.rs")], "")));
        all
    };
    let issue =
        |id: &str, status, text: &str| Issue { id: id.into(), status, description: text.into(), ..Issue::default() };
    let look = |file: &str| format!("## Where to look\n- `{file}`");
    let issues = [
        issue("shop-1", Status::Closed, "Разобрать\n\ntidy: function src/a.rs one"),
        issue("shop-2", Status::InProgress, &look("src/f0.rs")),
        issue("shop-3", Status::Open, &look("src/f1.rs")),
        issue("shop-4", Status::Open, &look("src/f2.rs")),
    ];
    let left = tidy::fresh(all(), &issues, &["shop-3".into()]);
    assert_eq!(
        keys(&left),
        ["function src/a.rs two", "file src/f2.rs", "file src/f3.rs", "file src/f4.rs", "file src/f5.rs"],
        "заведённое, даже закрытое, второй раз не заводится; файлы идущих задач ждут; каждого вида — до четырёх"
    );
}

#[test]
fn the_program_writes_paths_marks_and_the_behaviour_check() {
    let spots = [spot(Kind::Repeat, &["src/a.rs", "src/b.rs"], ""), spot(Kind::Function, &["src/a.rs"], "total")];
    let task = |spots: &[usize]| json!({"title": "Общий\nразбор", "spots": spots, "what": "Две копии.\n\n## Чужой раздел", "check": "Копия одна"});
    let answer = json!({"tasks": [task(&[0, 1, 9]), task(&[1]), task(&[7])], "rules": []});
    let chores = tidy::choose(answer, &spots, &[]).unwrap();
    assert_eq!(chores.len(), 1, "место занято первой задачей, а седьмого нет");
    let text = &chores[0].text;
    assert_eq!(chores[0].title, "Общий разбор");
    assert!(text.contains("- [ ] Копия одна\n- [ ] Поведение прежнее"), "{text}");
    assert!(!text.contains("\n## Чужой"), "{text}");
    assert_eq!(forest::named(text), ["src/a.rs", "src/b.rs"], "по ним очередь не пустит рядом задачу с тем же файлом");

    let made = Issue { description: text.clone(), ..Issue::default() };
    assert!(tidy::fresh(spots.to_vec(), &[made], &[]).is_empty(), "{text}");

    let many: Vec<Spot> = (0..7).map(|i| spot(Kind::File, &[&format!("f{i}.rs")], "")).collect();
    let answer = json!({"tasks": (0..7).map(|i| task(&[i])).collect::<Vec<_>>(), "rules": []});
    assert_eq!(tidy::choose(answer, &many, &[]).unwrap().len(), 5);
    assert!(tidy::choose(json!({"tasks": 1}), &many, &[]).is_err());
}

#[test]
fn an_error_of_two_reviews_becomes_a_lint_rule_once() {
    let dir = TempDir::new().unwrap();
    let board = Board::open(dir.path(), Path::new("/p/shop")).unwrap();
    let found = |place: &str| Finding {
        place: place.into(),
        what: "деньги\nв f64".into(),
        example: "0.1+0.2".into(),
        ours: true,
        kind: Default::default(),
        weight: Default::default(),
        rule: String::new(),
    };
    let now = Timestamp::now();
    let scope = Finding { kind: review::Kind::Scope, ..found("c.rs:1") };
    tidy::remember(&board, "shop-0", &[scope], now).unwrap();
    tidy::remember(&board, "shop-1", &[found("a.rs:1"), found("a.rs:2")], now).unwrap();
    assert!(tidy::defects(&board).unwrap().is_empty(), "одно ревью сравнивать не с чем");
    tidy::remember(&board, "shop-2", &[found("b.rs:1")], now).unwrap();
    let defects = tidy::defects(&board).unwrap();
    assert_eq!(defects.len(), 3);
    assert!(tidy::prompt(&[], &defects, "m").contains("2. review of shop-2: b.rs:1: деньги в f64 0.1+0.2"));

    let rule = |defects: &[usize]| json!({"tasks": [], "rules": [{"title": "f64", "defects": defects, "message": "деньги — в копейках: возьмите Money"}]});
    assert!(tidy::choose(rule(&[0, 1]), &[], &defects).unwrap().is_empty(), "оба из одного ревью");
    let chores = tidy::choose(rule(&[0, 2]), &[], &defects).unwrap();
    assert_eq!(chores[0].title, "Правило линтера: f64");
    assert!(chores[0].text.contains("как исправить: «деньги — в копейках: возьмите Money»"), "{}", chores[0].text);
    tidy::ruled(&board, &[&defects[0], &defects[2]]).unwrap();
    assert!(tidy::defects(&board).unwrap().is_empty(), "о них правило уже есть, а одно ревью — не два");
}

#[test]
fn it_runs_by_itself_only_when_a_person_turned_it_on() {
    let dir = TempDir::new().unwrap();
    let board = Board::open(dir.path(), Path::new("/p/shop")).unwrap();
    let due = || tidy::due(&board).unwrap();
    assert!(!due() && !due());
    tidy::every(&board, 2).unwrap();
    assert_eq!([due(), due(), due(), due()], [false, true, false, true]);
    tidy::every(&board, 0).unwrap();
    assert!(!due());
}

#[test]
fn a_file_made_of_function_words_is_scanned_quickly() {
    let dir = TempDir::new().unwrap();
    git(dir.path(), &["init", "-q"]);
    put(dir.path(), "a.rs", &"{ fn x\n".repeat(140_000));
    git(dir.path(), &["add", "."]);
    let since = std::time::Instant::now();
    tidy::scan(dir.path());
    assert!(since.elapsed().as_secs() < 20, "{:?}", since.elapsed());
}
