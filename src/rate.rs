//! Сложность задач: по ней очередь выбирает модель. Уровень — это насколько ясен подход, а не
//! насколько важна тема: цену ошибки закрывают ревью и проверки перед слиянием.

use std::collections::BTreeMap;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::Issue;

const LABEL: &str = "complexity:";

/// Модель, которая оценивает: читает задачи и код, ничего не меняя.
pub const MODEL: &str = "sonnet";

/// Сколько задач оценивают за раз.
pub const BATCH: usize = 40;

/// Сколько знаков описания видит оценщик: остальное он решит и по началу.
const DESCRIPTION: usize = 3000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Simple,
    Medium,
    Hard,
}

impl Level {
    const ALL: [Self; 3] = [Self::Simple, Self::Medium, Self::Hard];

    /// Уровень из метки задачи.
    pub fn of(is: &Issue) -> Option<Self> {
        let name = is.labels.iter().find_map(|l| l.strip_prefix(LABEL))?;
        Self::ALL.into_iter().find(|l| l.name() == name)
    }

    fn name(self) -> &'static str {
        match self {
            Self::Simple => "simple",
            Self::Medium => "medium",
            Self::Hard => "hard",
        }
    }

    pub fn label(self) -> String {
        format!("{LABEL}{}", self.name())
    }

    pub fn model(self) -> &'static str {
        match self {
            Self::Simple => "haiku",
            Self::Medium => "sonnet",
            Self::Hard => "opus",
        }
    }
}

/// Форма ответа оценщика.
pub const SCHEMA: &str = r#"{"type":"object","properties":{"tasks":{"type":"array","items":{"type":"object","properties":{"id":{"type":"string"},"level":{"enum":["simple","medium","hard"]}},"required":["id","level"]}}},"required":["tasks"]}"#;

pub fn prompt(tasks: &[&Issue]) -> String {
    #[derive(Serialize)]
    struct Task<'a> {
        id: &'a str,
        title: &'a str,
        description: String,
    }
    let tasks: Vec<_> = tasks
        .iter()
        .map(|is| Task {
            id: &is.id,
            title: &is.title,
            description: is.description.chars().take(DESCRIPTION).collect(),
        })
        .collect();
    let tasks = serde_json::to_string(&tasks).unwrap_or_default();
    format!(include_str!("rate.md"), tasks = tasks)
}

/// Уровни из ответа — только для задач, о которых спрашивали.
pub fn parse(answer: Value, asked: &[&Issue]) -> Result<BTreeMap<String, Level>> {
    #[derive(Deserialize)]
    struct Answer {
        tasks: Vec<Rated>,
    }
    #[derive(Deserialize)]
    struct Rated {
        id: String,
        level: Level,
    }
    let answer: Answer = serde_json::from_value(answer).context("оценка сложности: непонятный ответ")?;
    Ok(answer.tasks.into_iter().filter(|t| asked.iter().any(|is| is.id == t.id)).map(|t| (t.id, t.level)).collect())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn rates_only_what_was_asked() {
        let is: Issue = serde_json::from_value(
            json!({"id": "a-1", "title": "Т", "description": "я".repeat(5000), "labels": ["x", "complexity:hard"]}),
        )
        .unwrap();
        assert_eq!(Level::of(&is), Some(Level::Hard));
        let text = prompt(&[&is]);
        assert!(text.contains(r#"[{"id":"a-1","title":"Т""#) && text.chars().count() < 5000, "{text}");
        let answer = json!({"tasks": [{"id": "a-1", "level": "simple"}, {"id": "z", "level": "hard"}]});
        assert_eq!(parse(answer, &[&is]).unwrap(), BTreeMap::from([("a-1".into(), Level::Simple)]));
        assert!(parse(json!({"tasks": [{"id": "a-1", "level": "huge"}]}), &[&is]).is_err());
        assert_eq!(Level::Simple.label(), "complexity:simple");
    }
}
