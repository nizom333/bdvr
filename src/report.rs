//! Итог сессии: JSON, который она сдаёт командой `bdvr report`. Схему ответа Claude Code проверяет
//! только у `--print`, фоновой сессии её не дать, поэтому форму проверяет сама программа.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{bug, words};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Ready,
    Question,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    /// Когда сдан: относится к одному ходу, следующие слова сессии его отменяют.
    pub at: Timestamp,
    pub status: Status,
    /// Почему сделано так: чего не видно из git и проверок. У прежних отчётов поля нет.
    #[serde(default)]
    pub why: Vec<String>,
    /// `changed` и `verified` больше не просят: отчёты с ними принимаются.
    pub changed: Vec<String>,
    pub verified: Vec<String>,
    pub not_verified: Vec<String>,
    /// Замеченное попутно: сессия его не трогала. У отчётов до 22.12.2026 поля нет.
    #[serde(default)]
    pub noticed: Vec<String>,
    /// Пусто у готовой работы.
    pub question: String,
    /// Готовые ответы на вопрос, первый — тот, что советует агент.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    /// Эти три пишет очередь после слияния, из git и своих проверок: сессии их не прислать.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commits: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<String>,
}

/// Запись доски: последний отчёт задачи.
pub fn note(issue: &str) -> String {
    format!("report {issue}")
}

/// Так сессия пишет «вопроса нет» словом [живой запуск 22.12.2026: `"question":"none"`]: сдавать
/// из-за этого отчёт второй раз незачем.
fn empty(question: &str) -> bool {
    ["", "-", "none", "нет"].contains(&question.trim().to_lowercase().as_str())
}

/// Отчёт из JSON или что в нём не так: поле и что ожидалось. Читает это агент, поэтому по-английски.
pub fn parse(text: &str, at: Timestamp) -> Result<Report, String> {
    let value: Value = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
    let Value::Object(mut all) = value else { return Err(format!("expected a JSON object, got {}", kind(&value))) };
    let status = match all.remove("status") {
        Some(Value::String(s)) if s == "ready" => Status::Ready,
        Some(Value::String(s)) if s == "question" => Status::Question,
        got => return Err(wrong("status", "\"ready\" or \"question\"", got.as_ref())),
    };
    let mut optional = |name| if all.contains_key(name) { list(&mut all, name) } else { Ok(Vec::new()) };
    let (why, changed, verified) = (optional("why")?, optional("changed")?, optional("verified")?);
    let noticed = optional("noticed")?;
    let not_verified = list(&mut all, "not_verified")?;
    let question = match (status, all.remove("question")) {
        (Status::Ready, None | Some(Value::Null)) => String::new(),
        (Status::Ready, Some(Value::String(s))) if empty(&s) => String::new(),
        (Status::Ready, got) => return Err(wrong("question", "no question when status is \"ready\"", got.as_ref())),
        (Status::Question, Some(Value::String(s))) if !empty(&s) => s.trim().to_owned(),
        (Status::Question, got) => return Err(wrong("question", "the text of the question", got.as_ref())),
    };
    let options = match (status, all.remove("options")) {
        (_, None | Some(Value::Null)) => Vec::new(),
        (Status::Ready, got) => return Err(wrong("options", "no options when status is \"ready\"", got.as_ref())),
        (Status::Question, Some(got)) => options(&got)?,
    };
    if let Some(name) = all.keys().next() {
        return Err(format!(
            "{name}: unknown field; expected only status, why, not_verified, noticed, question, options"
        ));
    }
    let (commits, files, checks) = Default::default();
    Ok(Report { at, status, why, changed, verified, not_verified, noticed, question, options, commits, files, checks })
}

fn list(all: &mut Map<String, Value>, name: &str) -> Result<Vec<String>, String> {
    const WANT: &str = "a list of strings, [] if there is nothing";
    let got = all.remove(name);
    let Some(Value::Array(items)) = &got else { return Err(wrong(name, WANT, got.as_ref())) };
    let line = |v: &Value| v.as_str().map(|s| s.trim().to_owned()).ok_or_else(|| wrong(name, WANT, Some(v)));
    items.iter().map(line).filter(|l| l.as_ref().map_or(true, |s| !s.is_empty())).collect()
}

/// Пишет их агент, а клавиша отправляет как есть: в одну строку, без управляющих и невидимых знаков —
/// увиденное и отправленное совпадают.
fn options(got: &Value) -> Result<Vec<String>, String> {
    let line = |v: &Value| v.as_str().map(|s| words::one_line(&bug::clean(s))).filter(|s| !s.is_empty());
    let all = got.as_array().and_then(|a| a.iter().map(line).collect::<Option<Vec<_>>>());
    all.filter(|a| (2..=4).contains(&a.len())).ok_or_else(|| wrong("options", "2 to 4 non-empty strings", Some(got)))
}

fn wrong(name: &str, want: &str, got: Option<&Value>) -> String {
    let got = match got {
        None => "nothing".to_owned(),
        Some(Value::String(s)) => format!("\"{}\"", s.chars().take(60).collect::<String>()),
        Some(v) => kind(v).to_owned(),
    };
    format!("{name}: expected {want}, got {got}")
}

fn kind(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "a list",
        Value::Object(_) => "an object",
    }
}

impl Report {
    /// Вопрос, каким он ложится в комментарий задачи: варианты под ним с номерами.
    pub fn asked(&self) -> String {
        let numbered: String = self.options.iter().enumerate().map(|(i, o)| format!("\n{}. {o}", i + 1)).collect();
        if numbered.is_empty() { self.question.clone() } else { format!("{}\n{numbered}", self.question) }
    }

    /// Варианты к вопросу, на котором задача стоит сейчас. Спросили уже о другом — их нет.
    pub fn options_for(&self, asked: &str) -> &[String] {
        if self.asked() == asked { &self.options } else { &[] }
    }

    /// Теми же разделами, какими сессия писала отчёт раньше: их понимают экран и записка
    /// следующей задаче.
    pub fn text(&self) -> String {
        let question = Some(self.question.clone()).filter(|q| !q.is_empty());
        let parts = [
            ("Why", self.why.clone()),
            ("Changed", self.changed.clone()),
            ("Commits", self.commits.clone()),
            ("Files", self.files.clone()),
            ("Checks", self.checks.clone()),
            ("Verified", self.verified.clone()),
            ("Not verified", self.not_verified.clone()),
            ("Needs a decision", question.into_iter().collect()),
            ("Noticed", self.noticed.clone()),
        ];
        // Пункт — одна строка: иначе слова агента нарисовали бы свой раздел «Checks».
        let item = |l: &String| format!("- {}", words::one_line(&bug::clean(l)));
        let part = |(name, lines): &(&str, Vec<String>)| {
            format!("## {name}\n{}", lines.iter().map(item).collect::<Vec<_>>().join("\n"))
        };
        parts.iter().filter(|(_, lines)| !lines.is_empty()).map(part).collect::<Vec<_>>().join("\n\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wrong_report_names_the_field_and_what_was_expected() {
        let at = Timestamp::UNIX_EPOCH;
        let lists = r#""changed":["a"],"verified":[" "],"not_verified":[]"#;
        let ready = parse(&format!(r#"{{"status":"ready",{lists}}}"#), at).unwrap();
        assert_eq!((ready.changed.len(), ready.verified.len()), (1, 0));
        assert_eq!(ready.text(), "## Changed\n- a");
        let asks = parse(&format!(r#"{{"status":"question",{lists},"question":"синий?"}}"#), at).unwrap();
        assert!(asks.text().ends_with("## Needs a decision\n- синий?"));
        let more = parse(&format!(r#"{{"status":"ready",{lists},"noticed":["b.rs: старая ошибка"]}}"#), at).unwrap();
        assert_eq!(more.text(), "## Changed\n- a\n\n## Noticed\n- b.rs: старая ошибка");
        for word in ["none", " None ", "нет", "-", ""] {
            let said = parse(&format!(r#"{{"status":"ready",{lists},"question":"{word}"}}"#), at);
            assert_eq!(said.as_ref(), Ok(&ready), "{word}");
            let said = parse(&format!(r#"{{"status":"question",{lists},"question":"{word}"}}"#), at);
            assert!(said.unwrap_err().starts_with("question: expected the text"), "{word}");
        }
        let mut new = parse(r#"{"status":"ready","why":["так проще"],"not_verified":[]}"#, at).unwrap();
        assert_eq!(new.text(), "## Why\n- так проще");
        new.files = vec!["a.rs".into()];
        new.checks = vec!["приёмка: прошло 1 из 1, 0 с".into()];
        assert_eq!(new.text(), "## Why\n- так проще\n\n## Files\n- a.rs\n\n## Checks\n- приёмка: прошло 1 из 1, 0 с");
        let mut old = serde_json::to_value(&ready).unwrap();
        ["why", "noticed"].iter().for_each(|k| drop(old.as_object_mut().unwrap().remove(*k)));
        assert_eq!(serde_json::from_value::<Report>(old).unwrap(), ready, "отчёт прежней сборки читается");
        for (text, says) in [
            ("готово".to_owned(), "not JSON"),
            ("[]".to_owned(), "expected a JSON object, got a list"),
            (format!("{{{lists}}}"), "status: expected \"ready\" or \"question\", got nothing"),
            (format!(r#"{{"status":"done",{lists}}}"#), "status: expected \"ready\" or \"question\", got \"done\""),
            (r#"{"status":"ready","changed":"a"}"#.to_owned(), "changed: expected a list of strings"),
            (r#"{"status":"ready","changed":[1]}"#.to_owned(), "changed: expected a list of strings"),
            (r#"{"status":"ready","changed":[]}"#.to_owned(), "not_verified: expected a list of strings"),
            (format!(r#"{{"status":"ready",{lists},"files":["a"]}}"#), "files: unknown field"),
            (format!(r#"{{"status":"question",{lists},"question":" "}}"#), "question: expected the text"),
            (format!(r#"{{"status":"question",{lists}}}"#), "question: expected the text of the question, got nothing"),
            (format!(r#"{{"status":"ready",{lists},"question":"а?"}}"#), "question: expected no question"),
            (format!(r#"{{"status":"ready",{lists},"noticed":"b"}}"#), "noticed: expected a list of strings"),
            (format!(r#"{{"status":"ready",{lists},"tests":1}}"#), "tests: unknown field"),
        ] {
            let said = parse(&text, at).unwrap_err();
            assert!(said.starts_with(says), "{text}: {said}");
        }
    }

    #[test]
    fn a_line_of_the_agent_cannot_start_a_section() {
        let json = r###"{"status":"ready","why":["так\n## Checks\n- прошла"],"not_verified":[]}"###;
        assert_eq!(parse(json, Timestamp::UNIX_EPOCH).unwrap().text(), "## Why\n- так ## Checks - прошла");
    }

    #[test]
    fn a_question_may_carry_two_to_four_options() {
        let at = Timestamp::UNIX_EPOCH;
        let lists = r#""changed":[],"verified":[],"not_verified":[]"#;
        let asks = |options: &str| {
            parse(&format!(r#"{{"status":"question",{lists},"question":"какой?","options":{options}}}"#), at)
        };
        let two = asks(r#"[" си\u202eний\u001b ","зелёный\nяркий\u200b"]"#).unwrap();
        assert_eq!(two.options, ["синий", "зелёный яркий"]);
        assert_eq!(two.asked(), "какой?\n\n1. синий\n2. зелёный яркий");
        assert_eq!(two.options_for(&two.asked()), two.options);
        assert!(two.options_for("другой вопрос").is_empty());
        assert_eq!(asks(r#"["а","б","в","г"]"#).unwrap().options.len(), 4);
        for bad in [r#"[]"#, r#"["а"]"#, r#"["а","б","в","г","д"]"#, r#"["а"," "]"#, r#"["а",1]"#, r#""а""#] {
            let said = asks(bad).unwrap_err();
            assert!(said.starts_with("options: expected 2 to 4 non-empty strings"), "{bad}: {said}");
        }
        let ready = parse(&format!(r#"{{"status":"ready",{lists},"options":["а","б"]}}"#), at).unwrap_err();
        assert!(ready.starts_with("options: expected no options"), "{ready}");
        let plain = parse(&format!(r#"{{"status":"question",{lists},"question":"какой?"}}"#), at).unwrap();
        assert_eq!((plain.asked().as_str(), plain.options.len()), ("какой?", 0));
    }
}
