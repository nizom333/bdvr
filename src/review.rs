//! Взгляд со стороны: одна новая сессия только читает готовую работу и ищет то, что пропустили
//! проверки. Чинит найденное тот, кто писал: у него уже есть контекст.
//!
//! Две сложные задачи ai-getaway прошли все проверки, а ручное ревью нашло в них пять и четыре
//! дефекта. О простых и средних данных нет, поэтому их не смотрят.

use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::Issue;

pub const MODEL: &str = "opus";

/// Сколько раз смотрят одну работу: новое найдётся всегда, а каждый взгляд и правка стоят денег.
pub const ROUNDS: u32 = 2;

/// Потолок цены одного взгляда в долларах. Ручные ревью тратили 140–180 тысяч токенов.
pub const BUDGET: &str = "5";

/// Форма ответа.
pub const SCHEMA: &str = r#"{"type":"object","properties":{"findings":{"type":"array","items":{"type":"object","properties":{"place":{"type":"string"},"what":{"type":"string"},"example":{"type":"string"},"ours":{"type":"boolean"}},"required":["place","what","example","ours"]}}},"required":["findings"]}"#;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub place: String,
    pub what: String,
    /// На чём видно: вход или состояние и неверный итог.
    pub example: String,
    /// Дефект этой работы; иначе он был и до неё.
    pub ours: bool,
}

impl Finding {
    pub fn text(&self) -> String {
        format!("{}: {}\n  {}", self.place, self.what, self.example)
    }
}

/// Что уже смотрели в этой работе. Живёт, пока она не влита.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Past {
    pub rounds: u32,
    /// Последний раз своих дефектов не нашли: больше не смотреть.
    pub clean: bool,
    /// Коммит, который смотрели.
    pub commit: Option<String>,
    pub findings: Vec<Finding>,
}

impl Past {
    pub fn over(&self) -> bool {
        self.clean || self.rounds >= ROUNDS
    }
}

/// Что посмотреть.
#[derive(Debug)]
pub struct Look<'a> {
    /// Рабочая копия с этой работой.
    pub copy: &'a Path,
    /// Изменения: все или, если работу уже смотрели, только новые.
    pub diff: String,
    pub past: &'a Past,
}

/// Что нашли и во что это обошлось в долларах.
#[derive(Debug, Clone, Default)]
pub struct Seen {
    pub findings: Vec<Finding>,
    pub cost: f64,
}

/// Задание проверяющему. `said` — комментарии задачи: в них решения автора и ответы человека.
pub fn prompt(is: &Issue, said: &[String], look: &Look) -> String {
    let mut task = vec![is.title.as_str(), &is.description, &is.acceptance_criteria, &is.notes];
    task.extend(said.iter().map(String::as_str));
    task.retain(|t| !t.trim().is_empty());
    let past = if look.past.findings.is_empty() {
        String::new()
    } else {
        let found: Vec<_> = look.past.findings.iter().map(|f| format!("- {}", f.text())).collect();
        format!(
            "This is the second look. The diff shows only what changed since the first one, which found the defects below. Report the ones that are still there, unless a `DECISION:` in the task gives a sound reason, and the defects the fixes brought in; do not search the rest again, and do not repeat a defect that is not of this change.\n{}\n",
            found.join("\n")
        )
    };
    // Вставки идут последними: в них могут встретиться и сами метки.
    let [head, rest] = split(include_str!("review.md"), "{past}");
    let [middle, rest] = split(rest, "{task}");
    let [end, tail] = split(rest, "{diff}");
    [head, &past, middle, &task.join("\n\n"), end, &look.diff, tail].concat()
}

fn split<'a>(text: &'a str, mark: &str) -> [&'a str; 2] {
    text.split_once(mark).map_or([text, ""], |(a, b)| [a, b])
}

pub fn parse(answer: Value) -> Result<Vec<Finding>> {
    #[derive(Deserialize)]
    struct Answer {
        findings: Vec<Finding>,
    }
    let answer: Answer = serde_json::from_value(answer).context("взгляд со стороны: непонятный ответ")?;
    Ok(answer.findings)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn prompt_holds_the_task_the_diff_and_the_first_look() {
        let is = json!({"id": "a-1", "title": "Скидка", "description": "про {diff}", "acceptance_criteria": "5%"});
        let is: Issue = serde_json::from_value(is).unwrap();
        let mut past = Past::default();
        let ask = |past: &Past| {
            let look = Look { copy: Path::new("/c"), diff: "+x".into(), past };
            prompt(&is, &["DECISION: так".into()], &look)
        };
        let first = ask(&past);
        assert!(first.contains("<task>\nСкидка\n\nпро {diff}\n\n5%\n\nDECISION: так\n</task>"), "{first}");
        assert!(first.contains("<diff>\n+x\n</diff>") && !first.contains("second look"), "{first}");
        let answer = json!({"findings": [{"place": "a:1", "what": "минус", "example": "−1 → 0", "ours": true}]});
        past.findings = parse(answer).unwrap();
        assert!(ask(&past).contains("- a:1: минус\n  −1 → 0\n"));
        assert!(parse(json!({"findings": [{"what": "x"}]})).is_err());
    }
}
