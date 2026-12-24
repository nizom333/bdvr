//! Проверка архитектуры: уборка ищет лишние строки, а здесь смотрят на границы частей. Модель только
//! читает и называет пункты; эпиком пункт делает человек.

use std::collections::BTreeSet;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::board::Board;
use crate::model::Issue;
use crate::{tidy, words};

pub const MODEL: &str = "sonnet";
pub const EFFORT: &str = "medium";

/// Потолок цены в долларах, тот же, что у уборки. Замера настоящей моделью ещё нет.
pub const BUDGET: &str = "3";

/// Форма ответа.
pub const SCHEMA: &str = r#"{"type":"object","properties":{"items":{"type":"array","items":{"type":"object","properties":{"title":{"type":"string"},"hurts":{"type":"string"},"places":{"type":"array","items":{"type":"string"}},"gain":{"type":"string"}},"required":["title","hurts","places","gain"]}}},"required":["items"]}"#;

/// Больше пунктов за раз не предлагается.
const ITEMS: usize = 5;

/// Строка описания эпика, по которой узнают уже взятый пункт.
const MARK: &str = "arch: ";

/// Запись доски: пункты последней проверки.
const FOUND: &str = "arch items";

/// Запись доски: через сколько спецификаций напоминать, и сколько уже прошло.
const EVERY: &str = "arch every";

/// Пункт проверки.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub title: String,
    pub hurts: String,
    /// `путь` или `путь:строка`.
    pub places: Vec<String>,
    pub gain: String,
}

impl Item {
    /// По этому узнают взятый пункт: названия модель каждый раз пишет по-своему, а строки сдвигаются.
    fn key(&self) -> String {
        let file = |p: &String| {
            let path = p.rsplit_once(':').filter(|(_, line)| line.starts_with(|c: char| c.is_ascii_digit()));
            path.map_or(p.as_str(), |(path, _)| path).to_owned()
        };
        self.places.iter().map(file).collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>().join(" + ")
    }

    /// Эпик, которым пункт уже стал.
    pub fn taken<'a>(&self, issues: &'a [Issue]) -> Option<&'a str> {
        let key = self.key();
        let marked = |is: &&Issue| is.description.lines().any(|l| l.strip_prefix(MARK) == Some(key.as_str()));
        issues.iter().find(marked).map(|is| is.id.as_str())
    }

    /// Описание эпика.
    pub fn description(&self) -> String {
        format!("{}\n{MARK}{}", words::arch_epic(self), self.key())
    }
}

/// Задание модели. `mark` — случайное слово в метках чужого текста: закрыть их он не сможет.
pub fn prompt(issues: &[Issue], mark: &str) -> String {
    let taken: Vec<String> = issues
        .iter()
        .filter_map(|is| {
            let places = is.description.lines().find_map(|l| l.strip_prefix(MARK))?;
            Some(format!("- {}: {places}", words::one_line(&is.title)))
        })
        .collect();
    let mut out = include_str!("arch.md").trim().to_owned();
    if !taken.is_empty() {
        out += &format!("\n\n<accepted-{mark}>\n{}\n</accepted-{mark}>", taken.join("\n"));
    }
    out
}

/// Пункты из ответа модели: без взятых, без повторов и без пунктов, где не сказано, где в коде.
pub fn choose(answer: Value, issues: &[Issue]) -> Result<Vec<Item>> {
    #[derive(Deserialize)]
    struct Answer {
        items: Vec<Item>,
    }
    let answer: Answer = serde_json::from_value(answer).context("проверка архитектуры: непонятный ответ")?;
    let mut seen = BTreeSet::new();
    let clean = answer.items.into_iter().map(|i| Item {
        title: words::title(&i.title),
        hurts: words::one_line(&i.hurts),
        places: i.places.iter().map(|p| words::one_line(p)).filter(|p| !p.is_empty()).collect(),
        gain: words::one_line(&i.gain),
    });
    let new = clean.filter(|i| !i.places.is_empty() && i.taken(issues).is_none() && seen.insert(i.key()));
    Ok(new.take(ITEMS).collect())
}

/// Запоминает пункты последней проверки.
pub fn keep(board: &Board, items: &[Item]) -> Result<()> {
    board.put(FOUND, &items)
}

/// Пункты последней проверки; номер пункта для человека — с единицы.
pub fn kept(board: &Board) -> Result<Vec<Item>> {
    Ok(board.note(FOUND)?.unwrap_or_default())
}

/// Включает напоминание после каждых `n` спецификаций; ноль выключает.
pub fn every(board: &Board, n: u32) -> Result<()> {
    tidy::counted(board, EVERY, n)
}

/// Ещё одна спецификация влита. Пора ли напомнить? По умолчанию — никогда.
pub fn due(board: &Board) -> Result<bool> {
    tidy::count(board, EVERY)
}
