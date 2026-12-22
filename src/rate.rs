//! Сложность и риск задач. Сложность — насколько ясен подход: по ней очередь выбирает модель.
//! Риск — насколько дорога ошибка: такой код перед слиянием спецификации читает человек.

use std::collections::BTreeMap;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::Issue;

const LABEL: &str = "complexity:";

/// Метка задачи, ошибка в которой дорого стоит: её код перед слиянием читает человек.
pub const RISK: &str = "risk:high";

/// Модель, которая оценивает: читает задачи и код, ничего не меняя.
pub const MODEL: &str = "sonnet";

/// Уровень оценки: обычный для ясной работы.
pub const EFFORT: &str = "medium";

/// Сколько задач оценивают за раз.
pub const BATCH: usize = 40;

/// Сколько знаков описания видит оценщик: остальное он решит и по началу.
const DESCRIPTION: usize = 3000;

/// Больше критериев — задача велика для одной сессии. Шесть — предел нарезки (`skills/bdvr-spec`).
/// Замер 21.12.2026: ai-getaway-311.3, 10 критериев — контекст до 165,5 тыс. и 11,4 млн токенов.
/// Но 311.4 с 9 критериями по готовому образцу стоила 1,4 млн, поэтому это сигнал, а не запрет.
pub const CRITERIA: usize = 6;

/// Сколько критериев у слишком большой задачи: строк `- [ ]` в описании. У эпика и закрытой
/// задачи не считаются: их уже не делать одной сессией.
pub fn oversized(is: &Issue) -> Option<usize> {
    if is.closed() || is.issue_type == "epic" {
        return None;
    }
    let count = criteria(is);
    (count > CRITERIA).then_some(count)
}

/// Не сказано, что значит «готово»: нет ни строки `- [ ]` в описании, ни текста в поле критериев.
/// Готовой такую объявляла бы сама сессия.
pub fn unspecified(is: &Issue) -> bool {
    !is.closed() && is.issue_type != "epic" && criteria(is) == 0 && is.acceptance_criteria.trim().is_empty()
}

fn criteria(is: &Issue) -> usize {
    is.description.lines().filter(|l| l.trim_start().starts_with("- [ ]")).count()
}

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

    /// Уровень усилия (code.claude.com/docs/en/model-config, 22.12.2026): `low` — мелкие правки,
    /// `medium` — обычная работа и начало для моделей 5.6. Sonnet 5.6 на обычных уровнях тратит на
    /// 10% больше, чем 5.5 (anthropic.com/claude-opus-5-6-and-sonnet-5-6), поэтому выше не ставим:
    /// краевые случаи ловит ревью на всю спецификацию.
    pub fn effort(self) -> &'static str {
        match self {
            Self::Simple => "low",
            Self::Medium | Self::Hard => "medium",
        }
    }

    pub fn model(self) -> &'static str {
        match self {
            Self::Simple => "haiku",
            Self::Medium => "sonnet",
            Self::Hard => "opus",
        }
    }
}

/// Запись доски: задачу запускали рискованной; метку агент мог потом снять.
pub fn risk_note(issue: &str) -> String {
    format!("risk {issue}")
}

/// Запись доски: с какой сложностью запустили задачу.
pub fn level_note(issue: &str) -> String {
    format!("level {issue}")
}

pub fn risky(is: &Issue) -> bool {
    is.labels.iter().any(|l| l == RISK)
}

/// Что оценщик сказал о задаче.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct Rated {
    pub level: Level,
    pub risky: bool,
}

/// Форма ответа оценщика.
pub const SCHEMA: &str = r#"{"type":"object","properties":{"tasks":{"type":"array","items":{"type":"object","properties":{"id":{"type":"string"},"level":{"enum":["simple","medium","hard"]},"risky":{"type":"boolean"}},"required":["id","level","risky"]}}},"required":["tasks"]}"#;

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

/// Оценки из ответа — только для задач, о которых спрашивали.
pub fn parse(answer: Value, asked: &[&Issue]) -> Result<BTreeMap<String, Rated>> {
    #[derive(Deserialize)]
    struct Answer {
        tasks: Vec<One>,
    }
    #[derive(Deserialize)]
    struct One {
        id: String,
        #[serde(flatten)]
        rated: Rated,
    }
    let answer: Answer = serde_json::from_value(answer).context("оценка сложности: непонятный ответ")?;
    Ok(answer.tasks.into_iter().filter(|t| asked.iter().any(|is| is.id == t.id)).map(|t| (t.id, t.rated)).collect())
}

/// Советник сессии по `run --advisor`: `off`, `auto` или имя модели. `auto` — только средней
/// задаче: простая и без него справится, а сложную и так ведёт opus. Своя же модель не советник.
pub fn advisor<'a>(asked: Option<&'a str>, level: Option<Level>, model: Option<&str>) -> Option<&'a str> {
    let advisor = match asked? {
        "off" => return None,
        "auto" => (level? == Level::Medium).then_some("opus")?,
        name => name,
    };
    // Имя семейства («opus») и полное («claude-opus-5-5») — одна модель, с какой бы стороны ни
    // стояло короткое.
    let covers = |short: &str, full: &str| full == short || full.starts_with(&format!("claude-{short}-"));
    (!model.is_some_and(|own| covers(advisor, own) || covers(own, advisor))).then_some(advisor)
}

/// Советник задачи без метки сложности: уровень ей даст оценка при запуске. `model` — из
/// `run --model`, без него модель тоже выберет уровень. `None` — зависит от оценки.
pub fn advisor_unrated<'a>(asked: Option<&'a str>, model: Option<&str>) -> Option<Option<&'a str>> {
    let [first, rest @ ..] = Level::ALL.map(|l| advisor(asked, Some(l), Some(model.unwrap_or(l.model()))));
    rest.iter().all(|a| *a == first).then_some(first)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_model_is_not_advised_by_itself_under_either_name() {
        let hard = Some(Level::Hard);
        for (asked, own) in [("claude-opus-5-5", "opus"), ("opus", "claude-opus-5-5"), ("opus", "opus")] {
            assert_eq!(advisor(Some(asked), hard, Some(own)), None, "{asked} для {own}");
        }
        assert_eq!(advisor(Some("claude-opus-5-5"), hard, Some("claude-opus-5-5")), None);
        // Два полных имени разных версий — разные модели.
        for (asked, own) in [("claude-opus-5-5", "claude-opus-4-8"), ("claude-opus-5-5", "sonnet")] {
            assert_eq!(advisor(Some(asked), hard, Some(own)), Some(asked), "{asked} для {own}");
        }
    }

    #[test]
    fn more_than_six_criteria_are_too_many_for_one_session() {
        let task = |n: usize, status: &str, kind: &str| -> Issue {
            let lines = "- [ ] критерий\n".repeat(n);
            serde_json::from_value(
                json!({"id": "a", "status": status, "issue_type": kind, "created_at": "2026-12-21T00:00:00Z",
                "description": format!("## Acceptance criteria\n\n{lines}- пункт\nв тексте - [ ] не строка")}),
            )
            .unwrap()
        };
        assert_eq!(oversized(&task(6, "open", "task")), None);
        assert_eq!(oversized(&task(7, "open", "task")), Some(7));
        assert_eq!(oversized(&task(10, "closed", "task")), None);
        assert_eq!(oversized(&task(10, "open", "epic")), None);
    }

    #[test]
    fn a_task_says_what_done_means_in_either_place() {
        let bare = |description: &str, field: &str, kind: &str| {
            let at = "2026-12-22T00:00:00Z";
            unspecified(
                &serde_json::from_value(json!({"id": "a", "status": "open", "issue_type": kind, "created_at": at,
                "description": description, "acceptance_criteria": field}))
                .unwrap(),
            )
        };
        assert!(bare("Почини вход", " \n", "task"));
        assert!(!bare("## Acceptance criteria\n  - [ ] вход работает", "", "bug"));
        assert!(!bare("Почини вход", "вход работает", "task"));
        assert!(!bare("Оплата", "", "epic"), "у эпика критерии — в задачах");
    }

    #[test]
    fn rates_only_what_was_asked() {
        let is: Issue = serde_json::from_value(
            json!({"id": "a-1", "title": "Т", "description": "я".repeat(5000), "labels": ["x", "complexity:hard"]}),
        )
        .unwrap();
        assert_eq!(Level::of(&is), Some(Level::Hard));
        let text = prompt(&[&is]);
        assert!(text.contains(r#"[{"id":"a-1","title":"Т""#) && text.chars().count() < 5000, "{text}");
        let answer = json!({"tasks": [{"id": "a-1", "level": "simple", "risky": true}, {"id": "z", "level": "hard", "risky": false}]});
        assert_eq!(
            parse(answer, &[&is]).unwrap(),
            BTreeMap::from([("a-1".into(), Rated { level: Level::Simple, risky: true })])
        );
        for bad in [json!({"id": "a-1", "level": "huge", "risky": true}), json!({"id": "a-1", "level": "hard"})] {
            assert!(parse(json!({"tasks": [bad]}), &[&is]).is_err());
        }
        assert_eq!(Level::Simple.label(), "complexity:simple");
    }
}
