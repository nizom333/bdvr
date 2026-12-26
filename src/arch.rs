//! Проверка архитектуры: уборка ищет лишние строки, а здесь смотрят на границы частей. Модель только
//! читает и называет пункты; эпиком пункт делает человек.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::board::Board;
use crate::model::Issue;
use crate::places::git;
use crate::study::is_test;
use crate::{tidy, words};

pub const MODEL: &str = "sonnet";
pub const EFFORT: &str = "medium";

/// Потолок цены в долларах, тот же, что у уборки. Замера настоящей моделью ещё нет.
pub const BUDGET: &str = "3";

/// Форма ответа.
pub const SCHEMA: &str = r#"{"type":"object","properties":{"items":{"type":"array","items":{"type":"object","properties":{"title":{"type":"string"},"hurts":{"type":"string"},"places":{"type":"array","items":{"type":"string"}},"gain":{"type":"string"},"strength":{"type":"string","enum":["strong","worth","guess"]},"why":{"type":"string"},"sketch":{"type":"string"},"removal":{"type":"string"}},"required":["title","hurts","places","gain","strength","why","sketch","removal"]}}},"required":["items"]}"#;

/// Больше пунктов за раз не предлагается.
const ITEMS: usize = 5;

/// Сколько горячих файлов показать модели и сколько их спутников у каждого.
const HOT_FILES: usize = 10;
const COMPANIONS: usize = 3;

/// Длиннее рисунок «было — стало» не бывает.
const SKETCH: usize = 12;

/// Строка описания эпика, по которой узнают уже взятый пункт.
const MARK: &str = "arch: ";

/// Запись доски: пункты последней проверки.
const FOUND: &str = "arch items";

/// Запись доски: через сколько спецификаций напоминать, и сколько уже прошло.
const EVERY: &str = "arch every";

/// Файл, который часто меняли за три месяца.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hot {
    pub path: String,
    pub commits: usize,
    /// Сколько из этих коммитов чинили баг.
    pub fixes: usize,
    /// С какими файлами менялся в одном коммите и сколько раз.
    pub with: Vec<(String, usize)>,
}

/// Коммит чинит баг, если так сказано в его заголовке или он назван задачей-багом.
fn fixes(subject: &str, bugs: &BTreeSet<&str>) -> bool {
    let lower = subject.to_lowercase();
    let said = lower.split(|c: char| !c.is_alphanumeric()).any(|w| {
        matches!(w, "fix" | "fixes" | "fixed" | "bug" | "bugfix" | "hotfix")
            || w.starts_with("исправ")
            || w.starts_with("почин")
    });
    said || subject.split(|c: char| c.is_whitespace() || ":,()[]".contains(c)).any(|w| bugs.contains(w))
}

/// Самые меняемые файлы кода за три месяца; тесты меняются вслед за кодом и заняли бы весь список.
pub fn hot(dir: &Path, issues: &[Issue]) -> Vec<Hot> {
    let quoted = ["-c", "core.quotePath=false"];
    let present: BTreeSet<String> =
        git(dir, &[&quoted[..], &["ls-files"]].concat()).into_iter().filter(|p| tidy::ours(p) && !is_test(p)).collect();
    let bugs: BTreeSet<&str> = issues.iter().filter(|i| i.issue_type == "bug").map(|i| i.id.as_str()).collect();
    // Знак \x01 отличает заголовок коммита от имени файла.
    let log = ["log", tidy::LATELY, "--relative", "--name-only", "--format=%x01%s"];
    let mut commits: Vec<(bool, Vec<String>)> = Vec::new();
    for line in git(dir, &[&quoted[..], &log[..]].concat()) {
        if let Some(subject) = line.strip_prefix('\u{1}') {
            commits.push((fixes(subject, &bugs), Vec::new()));
        } else if let Some((_, files)) = commits.last_mut().filter(|_| present.contains(&line)) {
            files.push(line);
        }
    }
    let mut count: HashMap<&str, (usize, usize)> = HashMap::new();
    for (fix, files) in &commits {
        for file in files {
            let seen = count.entry(file).or_default();
            seen.0 += 1;
            seen.1 += usize::from(*fix);
        }
    }
    // Один раз изменённый — не горячий.
    let mut top: Vec<_> = count.into_iter().filter(|(_, (n, _))| *n > 1).collect();
    top.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    top.truncate(HOT_FILES);
    top.into_iter()
        .map(|(path, (n, fixed))| {
            let mut near: BTreeMap<&str, usize> = BTreeMap::new();
            for (_, files) in commits.iter().filter(|(_, files)| files.iter().any(|f| f == path)) {
                for other in files.iter().filter(|f| *f != path) {
                    *near.entry(other).or_default() += 1;
                }
            }
            // Один общий коммит — совпадение.
            let mut with: Vec<(String, usize)> =
                near.into_iter().filter(|(_, n)| *n > 1).map(|(p, n)| (p.to_owned(), n)).collect();
            with.sort_by_key(|w| std::cmp::Reverse(w.1));
            with.truncate(COMPANIONS);
            Hot { path: path.to_owned(), commits: n, fixes: fixed, with }
        })
        .collect()
}

/// Сила рекомендации; порядок — от сильной к слабой.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Strength {
    Strong,
    Worth,
    Guess,
}

/// Пункт проверки.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub title: String,
    pub hurts: String,
    /// `путь` или `путь:строка`.
    pub places: Vec<String>,
    pub gain: String,
    // Ниже — чего нет у пунктов, сохранённых прежней версией.
    #[serde(default)]
    pub strength: Option<Strength>,
    /// Почему начать стоит с этого пункта.
    #[serde(default)]
    pub why: String,
    /// «Было — стало» обычным текстом.
    #[serde(default)]
    pub sketch: String,
    /// Уберут модуль — сложность исчезнет или расползётся.
    #[serde(default)]
    pub removal: String,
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
pub fn prompt(issues: &[Issue], hot: &[Hot], mark: &str) -> String {
    let taken: Vec<String> = issues
        .iter()
        .filter_map(|is| {
            let places = is.description.lines().find_map(|l| l.strip_prefix(MARK))?;
            Some(format!("- {}: {places}", words::one_line(&is.title)))
        })
        .collect();
    let mut out = include_str!("arch.md").trim().to_owned();
    if !hot.is_empty() {
        let hot: Vec<String> = hot.iter().map(words::arch_hot).collect();
        out += &format!("\n\n<hot-{mark}>\n{}\n</hot-{mark}>", hot.join("\n"));
    }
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
        strength: i.strength,
        why: words::one_line(&i.why),
        sketch: sketch(&i.sketch),
        removal: words::one_line(&i.removal),
    });
    let new = clean.filter(|i| !i.places.is_empty() && i.taken(issues).is_none() && seen.insert(i.key()));
    let mut items: Vec<Item> = new.collect();
    // Первым идёт тот, с которого начать: при равной силе — порядок модели.
    items.sort_by_key(|i| i.strength.unwrap_or(Strength::Guess));
    items.truncate(ITEMS);
    Ok(items)
}

/// Рисунок без управляющих знаков и пустых краёв, не длиннее `SKETCH` строк.
fn sketch(text: &str) -> String {
    let clean = |l: &str| l.replace('\t', "    ").replace(char::is_control, "").trim_end().to_owned();
    let lines: Vec<String> = text.lines().map(clean).skip_while(String::is_empty).take(SKETCH).collect();
    lines.join("\n").trim_end().to_owned()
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

/// Через сколько спецификаций напоминание; ноль — выключено.
pub fn scheduled(board: &Board) -> Result<u32> {
    tidy::step_of(board, EVERY)
}

/// Ещё одна спецификация влита. Пора ли напомнить? По умолчанию — никогда.
pub fn due(board: &Board) -> Result<bool> {
    tidy::count(board, EVERY)
}
