use std::fs;
use std::path::Path;

use bdvr::output;
use serde_json::{Value, json};

const LIMIT: usize = 5000;

fn call(dir: &Path, command: &str, response: Value) -> Option<Value> {
    let input = json!({
        "tool_name": "Bash",
        "tool_use_id": "toolu_1",
        "transcript_path": dir.join("s.jsonl"),
        "tool_input": {"command": command},
        "tool_response": response,
    });
    let reply = output::hook(&input.to_string(), LIMIT)?;
    let reply: Value = serde_json::from_str(&reply).unwrap();
    assert_eq!(reply["hookSpecificOutput"]["hookEventName"], "PostToolUse");
    Some(reply["hookSpecificOutput"]["updatedToolOutput"].clone())
}

fn said(stdout: &str) -> Value {
    json!({"stdout": stdout, "stderr": "", "interrupted": false, "isImage": false})
}

fn lines(n: usize) -> Vec<String> {
    (1..=n).map(|i| format!("строка номер {i} обычного вывода")).collect()
}

fn saved(dir: &Path) -> std::path::PathBuf {
    dir.join("s/tool-results/bdvr-toolu_1.txt")
}

#[test]
fn a_long_answer_is_saved_whole_and_shown_by_its_ends_and_errors() {
    let dir = tempfile::tempdir().unwrap();
    let mut all = lines(2000);
    all[700] = "test cart::adds ... FAILED".into();
    all[900] = "thread 'x' panicked at src/a.rs:5:".into();
    all[901] = "assertion `left == right` failed".into();
    all[902] = "  left: 1".into();
    all[903] = " right: 2".into();
    all[1100] = "error[E0425]: cannot find value `q`".into();
    let full = all.join("\n");

    let got = call(dir.path(), "cargo test 2>&1", said(&full)).unwrap();

    let text = got["stdout"].as_str().unwrap();
    assert!(text.chars().count() < full.chars().count() / 4, "{}", text.len());
    assert_eq!(fs::read_to_string(saved(dir.path())).unwrap(), full);
    for part in [
        saved(dir.path()).to_str().unwrap(),
        "строка номер 1 обычного",
        "строка номер 2000 обычного",
        "test cart::adds ... FAILED",
        "panicked at src/a.rs:5:",
        " right: 2",
        "error[E0425]",
    ] {
        assert!(text.contains(part), "нет «{part}» в\n{text}");
    }
    assert!(!text.contains("строка номер 1500 "));
    assert_eq!((got["stderr"].as_str(), got["interrupted"].as_bool()), (Some(""), Some(false)));
}

#[test]
fn what_claude_code_already_saved_is_read_from_its_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut all = lines(3000);
    // Дальше того куска, что Claude Code отдаёт хуку.
    all[2000] = "FAIL: the only failure".into();
    let file = dir.path().join("native.txt");
    fs::write(&file, all.join("\n")).unwrap();
    let mut response = said(&all[..900].join("\n"));
    response["persistedOutputPath"] = json!(file);
    response["persistedOutputSize"] = json!(100_000);

    let got = call(dir.path(), "make check", response).unwrap();

    let text = got["stdout"].as_str().unwrap();
    assert!(text.contains("FAIL: the only failure") && text.contains(file.to_str().unwrap()), "{text}");
    assert!(got.get("persistedOutputPath").is_none() && got.get("persistedOutputSize").is_none());
    assert!(!saved(dir.path()).exists());
}

#[test]
fn errors_that_do_not_fit_leave_the_answer_alone() {
    let dir = tempfile::tempdir().unwrap();
    let all: Vec<String> = (1..=600).map(|i| format!("error: сбой номер {i} в разборе")).collect();
    assert_eq!(call(dir.path(), "make", said(&all.join("\n"))), None);
}

#[test]
fn errors_past_what_claude_code_shows_are_counted() {
    let dir = tempfile::tempdir().unwrap();
    let all: Vec<String> = (1..=3000).map(|i| format!("error: сбой номер {i} в разборе")).collect();
    let file = dir.path().join("native.txt");
    fs::write(&file, all.join("\n")).unwrap();
    let mut response = said("начало");
    response["persistedOutputPath"] = json!(file);

    let got = call(dir.path(), "make", response).unwrap();

    let text = got["stdout"].as_str().unwrap();
    assert!(text.len() <= 30_000, "{}", text.len());
    assert!(text.contains("не поместились") && text.contains("сбой номер 3000 "), "{text}");
}

#[test]
fn one_huge_line_keeps_the_error_in_its_middle() {
    let dir = tempfile::tempdir().unwrap();
    let full = format!("{}\"error\":\"boom\"{}", "x".repeat(20_000), "y".repeat(20_000));
    let file = dir.path().join("native.txt");
    fs::write(&file, &full).unwrap();
    let mut response = said("x");
    response["persistedOutputPath"] = json!(file);

    let got = call(dir.path(), "curl u", response).unwrap();

    assert!(got["stdout"].as_str().unwrap().contains("\"error\":\"boom\""));
}

#[test]
fn reading_a_file_is_never_cut() {
    let dir = tempfile::tempdir().unwrap();
    let full = lines(2000).join("\n");
    for command in [
        "cat src/a.rs",
        "cd /p && sed -n '1,900p' a.rs",
        "nl -ba a.rs",
        "head -n 900 a.rs",
        "echo === ; tail -n +1 a.rs",
        "awk 'NR>0' a.rs",
        "for f in a b; do cat $f; done",
        "find src -name '*.rs' | xargs cat",
        "find src -exec cat {} +",
    ] {
        assert_eq!(call(dir.path(), command, said(&full)), None, "{command}");
    }
    assert!(!saved(dir.path()).exists());
}

#[test]
fn a_short_answer_and_what_is_not_an_answer_stay() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(call(dir.path(), "ls", said("a\nb")), None);
    assert_eq!(call(dir.path(), "ls", said("")), None);
    assert_eq!(call(dir.path(), "shot", json!({"stdout": "z".repeat(9000), "stderr": "", "isImage": true})), None);
    assert_eq!(output::hook("не json", LIMIT), None);
    // Упавшая вставка в файл не должна прятать ответ.
    let gone = json!({"stdout": "z\n".repeat(9000), "stderr": "", "persistedOutputPath": dir.path().join("нет")});
    assert_eq!(call(dir.path(), "ls", gone), None);
}

#[test]
fn stderr_is_saved_and_searched_too() {
    let dir = tempfile::tempdir().unwrap();
    let mut response = said(&lines(2000).join("\n"));
    response["stderr"] = json!("warning: a\nerror: in stderr");

    let got = call(dir.path(), "make", response).unwrap();

    assert!(got["stdout"].as_str().unwrap().contains("error: in stderr"));
    assert!(fs::read_to_string(saved(dir.path())).unwrap().ends_with("error: in stderr"));
}
