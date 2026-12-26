//! План задачи «По шагам»: его составляет дешёвая модель, а код начинают только после согласия человека.

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::Issue;

/// Самая дешёвая модель: план читает и правит человек.
pub const MODEL: &str = "haiku";
pub const EFFORT: &str = "low";

/// Сколько раз план можно вернуть с замечанием: дальше проще поправить саму задачу.
pub const REMARKS: u32 = 3;

/// Сколько в плане пунктов.
const STEPS: std::ops::RangeInclusive<usize> = 3..=7;

/// Форма ответа модели.
pub const SCHEMA: &str = r#"{"type":"object","properties":{"steps":{"type":"array","items":{"type":"string"},"minItems":3,"maxItems":7}},"required":["steps"]}"#;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    /// Пункты последнего плана.
    #[serde(default)]
    pub steps: Vec<String>,
    /// Что человек просил поменять, по порядку.
    #[serde(default)]
    pub remarks: Vec<String>,
    /// Человек велел писать код.
    #[serde(default)]
    pub agreed: bool,
}

impl Plan {
    /// Пункты, по которым пишут код; `None` — согласия ещё нет.
    pub fn agreed_steps(&self) -> Option<&[String]> {
        self.agreed.then_some(&*self.steps)
    }
}

/// Пункты с номерами, по строке на каждый.
pub fn numbered(steps: &[String]) -> String {
    let lines: Vec<_> = steps.iter().enumerate().map(|(i, s)| format!("{}. {s}", i + 1)).collect();
    lines.join("\n")
}

pub fn prompt(is: &Issue, before: &Plan) -> String {
    #[derive(Serialize)]
    struct Task<'a> {
        title: &'a str,
        description: &'a str,
        #[serde(skip_serializing_if = "str::is_empty")]
        acceptance: &'a str,
        #[serde(skip_serializing_if = "<[String]>::is_empty")]
        plan: &'a [String],
        #[serde(skip_serializing_if = "<[String]>::is_empty")]
        remarks: &'a [String],
    }
    let task = Task {
        title: &is.title,
        description: &is.description,
        acceptance: &is.acceptance_criteria,
        plan: &before.steps,
        remarks: &before.remarks,
    };
    format!(include_str!("plan.md"), task = serde_json::to_string(&task).unwrap_or_default())
}

/// Пункты из ответа модели.
pub fn parse(answer: Value) -> Result<Vec<String>> {
    #[derive(Deserialize)]
    struct Answer {
        steps: Vec<String>,
    }
    let answer: Answer = serde_json::from_value(answer).context("непонятный ответ модели")?;
    let one_line = |s: &String| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let steps: Vec<_> = answer.steps.iter().map(one_line).filter(|s| !s.is_empty()).collect();
    ensure!(STEPS.contains(&steps.len()), "в плане должно быть от 3 до 7 пунктов, а их {}", steps.len());
    Ok(steps)
}
