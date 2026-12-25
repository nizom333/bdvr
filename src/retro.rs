//! Уроки после очереди: где сессиям было трудно. Свидетельства собирает программа, модель только
//! читает их и предлагает, что поправить в окружении; задачей предложение делает человек.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use anyhow::{Context, Result};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::board::{Board, Run};
use crate::lesson::{self, Lesson};
use crate::model::Issue;
use crate::store::Comment;
use crate::study::Cause;
use crate::{summary, words};

pub const MODEL: &str = "sonnet";
pub const EFFORT: &str = "medium";

/// Потолок цены в долларах, тот же, что у уборки. Замера настоящей моделью ещё нет.
pub const BUDGET: &str = "3";

/// Форма ответа.
pub const SCHEMA: &str = r#"{"type":"object","properties":{"items":{"type":"array","items":{"type":"object","properties":{"title":{"type":"string"},"kind":{"enum":["check","rule","navigation","tool","access"]},"mechanical":{"type":"boolean"},"place":{"type":"string"},"change":{"type":"string"},"why_no_check":{"type":"string"},"witnesses":{"type":"array","items":{"type":"string"}},"strength":{"enum":["strong","medium","weak"]}},"required":["title","kind","mechanical","place","change","witnesses","strength"]}}},"required":["items"]}"#;

/// Больше предложений за раз не бывает.
const ITEMS: usize = 5;

/// Вывод длиннее стоит свидетельства: за него платит каждый следующий запрос сессии.
const LONG: usize = 10_000;

/// Каждое свидетельство и их число на вид обрезаются: всё это читает платная сессия.
const TEXT: usize = 400;
const EACH: usize = 30;

/// Строка описания задачи, по которой узнают уже взятое предложение.
const MARK: &str = "retro: ";

/// Записи доски: последние предложения, всё когда-либо предложенное, время прошлого разбора и
/// эпики, закрытые после него.
const FOUND: &str = "retro items";
const SHOWN: &str = "retro shown";
const LAST: &str = "retro last";
const EPICS: &str = "retro epics";

/// Что именно случилось; порядок — порядок разделов списка.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Sign {
    Problem,
    Returned,
    Check,
    Flaky,
    Reread,
    Long,
    Dear,
    Bug,
}

/// Одно свидетельство о трудности.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Evidence {
    pub sign: Sign,
    pub task: String,
    pub at: Timestamp,
    pub text: String,
}

/// За что разбирают.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    /// Задачи этих эпиков вместе с ними самими.
    Epics(Vec<String>),
    /// Случившееся с этого времени.
    Since(Timestamp),
}

/// Свидетельства по порядку разделов, внутри раздела — от старых к новым, только последние `EACH`.
pub fn collect(
    board: &Board,
    issues: &[Issue],
    comments: &HashMap<String, Vec<Comment>>,
    scope: &Scope,
) -> Result<Vec<Evidence>> {
    let parents: HashMap<&str, &str> = issues.iter().map(|i| (i.id.as_str(), i.parent.as_str())).collect();
    let wanted = |task: &str, at: Timestamp| match scope {
        Scope::Since(from) => at >= *from,
        Scope::Epics(epics) => {
            let mut id = task;
            // Число шагов ограничено: связи «родитель» человек может замкнуть.
            for _ in 0..=parents.len() {
                if epics.iter().any(|e| e == id) {
                    return true;
                }
                match parents.get(id) {
                    Some(up) if !up.is_empty() => id = up,
                    _ => break,
                }
            }
            false
        }
    };
    let mut all = Vec::new();
    let mut add = |sign, task: &str, at, text: String| {
        if !task.is_empty() && wanted(task, at) {
            let text = clip(&words::one_line(&text));
            all.push(Evidence { sign, task: task.to_owned(), at, text });
        }
    };

    for (task, said) in comments {
        for c in said.iter().filter(|c| c.text.starts_with("PROBLEM:")) {
            add(Sign::Problem, task, c.at, c.text.trim_start_matches("PROBLEM:").to_owned());
        }
    }
    for e in board.events(None, u32::MAX)? {
        let Some((task, reason)) = e.issue.as_deref().zip(words::returned_for(&e.text)) else { continue };
        let checks = [summary::Reason::Check, summary::Reason::Accept, summary::Reason::Busy];
        let sign = if checks.contains(&reason) { Sign::Check } else { Sign::Returned };
        add(sign, task, e.at, e.text);
    }
    for f in board.flaky()? {
        add(Sign::Flaky, &f.issue, f.at, f.tail);
    }
    let runs = board.runs(Timestamp::UNIX_EPOCH)?;
    for r in runs.iter().filter(|r| !r.side()) {
        for (sign, text) in session(r) {
            add(sign, &r.issue, r.ended.unwrap_or(r.started), text);
        }
    }
    for d in summary::dear(board)? {
        add(Sign::Dear, &d.issue, d.merged, words::retro_dear(&d));
    }

    for is in issues.iter().filter(|is| is.issue_type == "bug") {
        if let Some(l) = board.note::<Lesson>(&lesson::note(&is.id))? {
            add(Sign::Bug, &is.id, l.at, words::retro_bug(&l));
        }
    }

    all.sort_by(|a, b| (a.sign, a.at, &a.task, &a.text).cmp(&(b.sign, b.at, &b.task, &b.text)));
    all.dedup();
    let mut left: BTreeMap<Sign, usize> = BTreeMap::new();
    all.iter().for_each(|e| *left.entry(e.sign).or_default() += 1);
    all.retain(|e| {
        let n = left.entry(e.sign).or_default();
        *n -= 1;
        *n < EACH
    });
    Ok(all)
}

/// Что видно по разобранному журналу одной сессии.
fn session(run: &Run) -> Vec<(Sign, String)> {
    let study = &run.total.study;
    let mut all = Vec::new();
    if study.turns.iter().any(|t| t.cause == Cause::NoReady) {
        all.push((Sign::Returned, words::RETRO_NO_READY.to_owned()));
    }
    all.extend(study.rereads.iter().map(|(what, times)| (Sign::Reread, words::retro_reread(what, *times))));
    let long = study.biggest.iter().filter(|o| o.chars > LONG);
    all.extend(long.map(|o| (Sign::Long, words::retro_long(&o.what, o.chars))));
    all
}

fn clip(text: &str) -> String {
    match text.char_indices().nth(TEXT) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

/// Что поправить; порядок — от проверки, которая не даёт ошибиться, к остальному.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Check,
    Rule,
    Navigation,
    Tool,
    Access,
}

/// Порядок — от сильного к слабому.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Strength {
    Strong,
    Medium,
    Weak,
}

/// Предложение.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub title: String,
    pub kind: Kind,
    /// Нарушение можно поймать программой.
    #[serde(default)]
    pub mechanical: bool,
    pub place: String,
    pub change: String,
    /// Почему ошибку нельзя поймать программой: у правила из повторившегося бага.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub why_no_check: String,
    pub witnesses: Vec<String>,
    pub strength: Strength,
}

impl Item {
    /// По этому узнают уже предложенное: названия модель каждый раз пишет по-своему.
    fn key(&self) -> String {
        format!("{:?} {}", self.kind, self.place).to_lowercase()
    }

    /// Задача, которой предложение уже стало.
    pub fn taken<'a>(&self, issues: &'a [Issue]) -> Option<&'a str> {
        let key = self.key();
        let marked = |is: &&Issue| is.description.lines().any(|l| l.strip_prefix(MARK) == Some(key.as_str()));
        issues.iter().find(marked).map(|is| is.id.as_str())
    }

    /// Описание задачи.
    pub fn description(&self) -> String {
        format!("{}\n{MARK}{}", words::retro_task(self), self.key())
    }
}

/// Задание модели. `mark` — случайное слово в метках чужого текста: закрыть их он не сможет.
pub fn prompt(evidence: &[Evidence], shown: &[Item], mark: &str) -> String {
    let mut out = include_str!("retro.md").trim().to_owned();
    if evidence.iter().any(|e| e.sign == Sign::Bug) {
        out += &format!("\n{}", include_str!("retro-bugs.md").trim());
    }
    if !shown.is_empty() {
        let shown: Vec<String> = shown.iter().map(|i| format!("- {}: {}", i.title, i.key())).collect();
        out += &format!("\n\n<proposed-{mark}>\n{}\n</proposed-{mark}>", shown.join("\n"));
    }
    out + &format!("\n\n<tasks-{mark}>\n{}\n</tasks-{mark}>", words::retro_list(evidence))
}

/// Предложения из ответа модели: без тех, у которых нет задачи-свидетеля, и без уже предложенных.
pub fn choose(answer: Value, evidence: &[Evidence], shown: &[Item]) -> Result<Vec<Item>> {
    #[derive(Deserialize)]
    struct Answer {
        items: Vec<Item>,
    }
    let answer: Answer = serde_json::from_value(answer).context("уроки: непонятный ответ")?;
    let known: BTreeSet<&str> = evidence.iter().map(|e| e.task.as_str()).collect();
    let mut seen: BTreeSet<String> = shown.iter().map(Item::key).collect();
    let bugs: BTreeSet<&str> = evidence.iter().filter(|e| e.sign == Sign::Bug).map(|e| e.task.as_str()).collect();
    let mut items: Vec<Item> = answer
        .items
        .into_iter()
        .map(|mut i| {
            i.title = words::title(&i.title);
            i.place = words::one_line(&i.place);
            i.change = words::one_line(&i.change);
            let mut once = BTreeSet::new();
            i.witnesses.retain(|w| known.contains(w.as_str()) && once.insert(w.clone()));
            i.why_no_check = words::one_line(&i.why_no_check);
            let repeated = i.witnesses.iter().filter(|w| bugs.contains(w.as_str())).count() > 1;
            if i.kind == Kind::Rule && (i.mechanical || repeated && i.why_no_check.is_empty()) {
                i.kind = Kind::Check;
            }
            i
        })
        .filter(|i| !i.witnesses.is_empty())
        .collect();
    items.sort_by_key(|i| i.strength);
    items.retain(|i| seen.insert(i.key()));
    items.truncate(ITEMS);
    Ok(items)
}

/// Всё, что уже предлагали.
pub fn shown(board: &Board) -> Result<Vec<Item>> {
    Ok(board.note(SHOWN)?.unwrap_or_default())
}

/// Запоминает разбор: его предложения и время, с которого начнётся следующий.
pub fn keep(board: &Board, items: &[Item], at: Timestamp) -> Result<()> {
    let mut found = kept(board)?;
    found.extend_from_slice(items);
    let mut all = shown(board)?;
    all.extend_from_slice(items);
    board.put(SHOWN, &all)?;
    board.put(FOUND, &found)?;
    board.put(LAST, &at)
}

/// Все предложения по порядку; номер для человека — с единицы и не меняется: список только растёт.
pub fn kept(board: &Board) -> Result<Vec<Item>> {
    let mut found: Vec<Item> = board.note(FOUND)?.unwrap_or_default();
    // Прежние версии оставляли здесь только последний разбор: остальное берётся из показанного.
    let mut seen: BTreeSet<String> = found.iter().map(Item::key).collect();
    found.extend(shown(board)?.into_iter().filter(|i| seen.insert(i.key())));
    Ok(found)
}

/// Когда был прошлый разбор; без него — с начала.
pub fn last(board: &Board) -> Result<Timestamp> {
    Ok(board.note(LAST)?.unwrap_or(Timestamp::UNIX_EPOCH))
}

/// Ещё один эпик закрыт. На каждом `n`-м — эпики, которые пора разобрать; ноль — никогда.
pub fn due(board: &Board, epic: &str, n: u32) -> Result<Option<Vec<String>>> {
    if n == 0 {
        return Ok(None);
    }
    let mut epics: Vec<String> = board.note(EPICS)?.unwrap_or_default();
    epics.push(epic.to_owned());
    let now = epics.len() >= n as usize;
    board.put(EPICS, &if now { &[][..] } else { epics.as_slice() })?;
    Ok(now.then_some(epics))
}
