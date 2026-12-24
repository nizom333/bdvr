//! Повторное чтение неизменённых строк: хук заменяет ответ отметкой.

use std::fs;
use std::path::PathBuf;

use bdvr::seen;
use serde_json::{Value, json};

struct Case {
    dir: PathBuf,
}

impl Case {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("bdvr-seen-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let case = Self { dir };
        case.write(1);
        case
    }

    /// Файл из 40 строк; `n` — его редакция.
    fn write(&self, n: u32) {
        let text: String = (1..=40)
            .map(|i| {
                format!("строка {i} длинная настолько, чтобы отметка была короче, {}\n", if i == 40 { n } else { 0 })
            })
            .collect();
        fs::write(self.dir.join("a.rs"), text).unwrap();
    }

    fn lines(&self, from: usize, to: usize) -> String {
        let text = fs::read_to_string(self.dir.join("a.rs")).unwrap();
        text.lines().skip(from - 1).take(to - from + 1).collect::<Vec<_>>().join("\n")
    }

    fn say(&self, input: &Value) -> Option<Value> {
        let said = seen::hook(&self.dir.join("board"), &input.to_string())?;
        Some(serde_json::from_str::<Value>(&said).unwrap()["hookSpecificOutput"]["updatedToolOutput"].clone())
    }

    fn bash_as(&self, agent: Option<&str>, command: &str, stdout: &str) -> Option<String> {
        let mut input = json!({"session_id": "s-1", "cwd": self.dir, "hook_event_name": "PostToolUse", "tool_name": "Bash",
            "tool_input": {"command": command},
            "tool_response": {"stdout": stdout, "stderr": "", "interrupted": false, "isImage": false}});
        if let Some(agent) = agent {
            input["agent_id"] = agent.into();
        }
        self.say(&input).map(|out| {
            assert_eq!((&out["stderr"], &out["interrupted"]), (&json!(""), &json!(false)));
            out["stdout"].as_str().unwrap().to_owned()
        })
    }

    /// `sed -n` по строкам файла: что вернул бы хук.
    fn sed(&self, from: usize, to: usize) -> Option<String> {
        self.bash_as(None, &format!("sed -n '{from},{to}p' a.rs"), &self.lines(from, to))
    }

    fn read(&self, from: usize, to: usize) -> Option<Value> {
        let path = self.dir.join("a.rs");
        self.say(&json!({"session_id": "s-1", "cwd": self.dir, "hook_event_name": "PostToolUse", "tool_name": "Read",
            "tool_input": {"file_path": path},
            "tool_response": {"type": "text", "file": {"filePath": path, "content": self.lines(from, to),
                "numLines": to - from + 1, "startLine": from, "totalLines": 40}}}))
    }

    fn compact(&self) {
        let input = json!({"session_id": "s-1", "cwd": self.dir, "hook_event_name": "PreCompact", "trigger": "auto"});
        assert_eq!(seen::hook(&self.dir.join("board"), &input.to_string()), None);
    }
}

impl Drop for Case {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn a_repeat_of_unchanged_lines_becomes_a_note_with_path_and_numbers() {
    let case = Case::new("repeat");
    assert_eq!(case.sed(5, 20), None);
    let note = case.sed(8, 12).unwrap();
    assert!(note.contains("a.rs") && note.contains("8–12"), "{note}");
    // Часть строк ещё не видели: текст целиком.
    assert_eq!(case.sed(18, 25), None);
    assert!(case.sed(19, 24).is_some());
}

#[test]
fn an_explicit_second_request_gets_the_text() {
    let case = Case::new("explicit");
    assert_eq!(case.sed(5, 20), None);
    assert!(case.sed(5, 20).is_some());
    assert_eq!(case.sed(5, 20), None);
    assert!(case.sed(5, 20).is_some());
}

#[test]
fn a_changed_file_is_given_whole() {
    let case = Case::new("changed");
    assert_eq!(case.sed(5, 20), None);
    // Изменилась строка 40, читаются прежние.
    case.write(2);
    assert_eq!(case.sed(5, 20), None);
}

#[test]
fn a_compacted_context_forgets_and_a_helper_has_its_own() {
    let case = Case::new("compact");
    assert_eq!(case.sed(5, 20), None);
    assert_eq!(case.bash_as(Some("agent-1"), "sed -n '5,20p' a.rs", &case.lines(5, 20)), None);
    case.compact();
    assert_eq!(case.sed(5, 20), None);
}

#[test]
fn read_cat_and_head_share_what_was_seen() {
    let case = Case::new("tools");
    assert_eq!(case.read(1, 40), None);
    let note = case.read(3, 30).unwrap();
    assert_eq!(
        (&note["type"], &note["file"]["startLine"], &note["file"]["numLines"]),
        (&json!("text"), &json!(3), &json!(1))
    );
    assert!(note["file"]["content"].as_str().unwrap().contains("sed -n '3,30p'"), "{note}");
    // После отметки на `Read` текст достаётся названной в ней командой.
    assert_eq!(case.sed(3, 30), None);
    let cd = format!("cd '{}' && head -n 30 a.rs", case.dir.display());
    assert!(case.bash_as(None, &cd, &case.lines(1, 30)).is_some());
    assert!(case.bash_as(None, "cat a.rs", &(case.lines(1, 40) + "\n")).is_none(), "1–30 только что вычеркнуты");
    assert!(case.bash_as(None, "cat a.rs", &case.lines(1, 40)).is_some());
}

#[test]
fn what_cannot_be_checked_is_left_alone() {
    let case = Case::new("alone");
    let whole = case.lines(1, 40);
    for command in ["cat a.rs | grep 1", "cat a.rs a.rs", "cat $F", "sed -i s/a/b/ a.rs", "cat no.rs", "cat a.rs > b"] {
        assert_eq!(case.bash_as(None, command, &whole), None);
        assert_eq!(case.bash_as(None, command, &whole), None, "{command}");
    }
    // Ответ не совпал с файлом — значит, команда выводит не эти строки.
    assert_eq!(case.bash_as(None, "cat a.rs", "другое"), None);
    assert_eq!(case.bash_as(None, "cat a.rs", "другое"), None);
    // Отметка длиннее текста не нужна.
    assert_eq!(case.sed(1, 1), None);
    assert_eq!(case.sed(1, 1), None);
    for broken in ["", "не json", "{}", r#"{"session_id":"../x","hook_event_name":"PreCompact"}"#] {
        assert_eq!(seen::hook(&case.dir.join("board"), broken), None);
    }
    // Доску не создать: чтение идёт как обычно.
    fs::remove_dir_all(case.dir.join("board")).ok();
    fs::write(case.dir.join("board"), "файл").unwrap();
    assert_eq!(case.sed(5, 20), None);
    assert_eq!(case.sed(5, 20), None);
}
