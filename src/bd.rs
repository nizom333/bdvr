//! Задачи через `bd`. Код и комментарии пишут сами сессии; очередь — ответы человека, метки
//! сложности и закрытие задачи, чья работа влита.

use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result};
use serde::Deserialize;

use crate::model::Issue;
use crate::proc::{self, Cmd};

/// Метки комментариев: вопрос сессии и ответ на него.
const QUESTION: &str = "QUESTION:";
const ANSWER: &str = "ANSWER:";

/// Все задачи проекта, закрытые тоже. Без `--flat` bd не слушает `--json`.
pub fn list(project: &Path) -> Result<Vec<Issue>> {
    let out = bd(project, &["--readonly", "list", "--flat", "--json", "--all", "-n", "0"])?;
    serde_json::from_str(&out).context("bd list: непонятный ответ")
}

/// Последний вопрос задачи, если на него ещё не ответили.
pub fn question(project: &Path, issue: &str) -> Result<Option<String>> {
    Ok(unanswered(comments(project, issue)?.iter().map(String::as_str)))
}

/// Комментарии задачи от старых к новым.
pub fn comments(project: &Path, issue: &str) -> Result<Vec<String>> {
    #[derive(Deserialize)]
    struct Comment {
        text: String,
    }
    let out = bd(project, &["--readonly", "comments", issue, "--json"])?;
    let all: Option<Vec<Comment>> = serde_json::from_str(&out).context("bd comments: непонятный ответ")?;
    Ok(all.into_iter().flatten().map(|c| c.text).collect())
}

fn unanswered<'a>(texts: impl Iterator<Item = &'a str>) -> Option<String> {
    texts.fold(None, |open, text| match text.trim() {
        t if t.starts_with(QUESTION) => Some(t[QUESTION.len()..].trim().to_owned()),
        t if t.starts_with(ANSWER) => None,
        _ => open,
    })
}

/// Записывает ответ человека к задаче.
pub fn answer(project: &Path, issue: &str, text: &str) -> Result<()> {
    bd(project, &["comments", "add", issue, &format!("{ANSWER} {text}")]).map(drop)
}

pub fn close(project: &Path, issue: &str) -> Result<()> {
    bd(project, &["close", issue]).map(drop)
}

pub fn reopen(project: &Path, issue: &str) -> Result<()> {
    bd(project, &["reopen", issue]).map(drop)
}

/// Заводит задачу о дефекте, который нашли рядом с `from`, и откладывает её: браться ли за неё,
/// решает человек. Возвращает её ID.
pub fn found(project: &Path, from: &str, title: &str, text: &str) -> Result<String> {
    let (title, text) = (format!("--title={title}"), format!("--description={text}"));
    let link = format!("--deps=discovered-from:{from}");
    let out = bd(project, &["create", &title, &text, &link, "--type=bug", "--silent"])?;
    let id = proc::first_line(&out).context("bd create не назвал задачу")?.to_owned();
    bd(project, &["defer", &id])?;
    Ok(id)
}

/// Заводит в эпике задачу и возвращает её ID.
pub fn add(project: &Path, epic: &str, title: &str, text: &str) -> Result<String> {
    let (title, text, parent) =
        (format!("--title={title}"), format!("--description={text}"), format!("--parent={epic}"));
    let out = bd(project, &["create", &title, &text, &parent, "--type=bug", "--silent"])?;
    Ok(proc::first_line(&out).context("bd create не назвал задачу")?.to_owned())
}

pub fn label(project: &Path, issue: &str, label: &str) -> Result<()> {
    bd(project, &["label", "add", issue, label]).map(drop)
}

fn bd(project: &Path, args: &[&str]) -> Result<String> {
    proc::run(&Cmd {
        program: "bd".into(),
        args: args.iter().map(ToString::to_string).collect(),
        env: Vec::new(),
        dir: project.to_owned(),
        timeout: Duration::from_secs(60),
    })
}

#[cfg(test)]
mod tests {
    use super::unanswered;

    #[test]
    fn last_question_without_an_answer() {
        let open = |texts: &[&str]| unanswered(texts.iter().copied());
        assert_eq!(open(&["DECISION: так"]), None);
        assert_eq!(open(&["QUESTION: синий?", "PROBLEM: нет сети"]).as_deref(), Some("синий?"));
        assert_eq!(open(&["QUESTION: синий?", "ANSWER: да"]), None);
        assert_eq!(open(&["QUESTION: а?", "ANSWER: да", " QUESTION: б?\nподробно"]).as_deref(), Some("б?\nподробно"));
    }
}
