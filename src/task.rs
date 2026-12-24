//! Чтение задач своего хранилища для `bdvr task show`, `list` и `find`: чистые функции от задач,
//! комментариев и журнала. Текст задачи пишут люди и агенты, поэтому каждое поле перед выводом чистится
//! от управляющих знаков.

use std::cmp::Reverse;
use std::collections::HashMap;

use anyhow::{Result, ensure};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

use crate::bug::clean;
use crate::forest::Forest;
use crate::model::{Dep, Issue, Status};
use crate::store::{Change, Comment};
use crate::words;

/// Сколько последних комментариев видно без `--comments`.
const LAST: usize = 3;
/// Сколько строк у `list` и `find`: из критериев bdvr-4c3.2.
pub const LISTED: usize = 50;
pub const FOUND: usize = 8;

/// Полный ID по названному: «12» — это «shop-12». Нет такой задачи — отказ с похожими.
pub fn resolve<'a>(forest: &'a Forest, id: &str) -> Result<&'a str> {
    let found = forest.resolve(id);
    ensure!(found.is_some(), words::task_unknown(&one(id), &similar(forest, id)));
    Ok(found.unwrap_or_default())
}

/// До пяти ID, отличающихся от названного не больше чем на два знака или содержащих его.
fn similar(forest: &Forest, id: &str) -> Vec<String> {
    let id = id.to_lowercase();
    let mut near: Vec<(usize, &str)> = forest
        .issues()
        .filter_map(|x| {
            let have = x.id.to_lowercase();
            let tail = have.split_once('-').map_or(have.as_str(), |(_, tail)| tail);
            let apart = distance(&id, &have).min(distance(&id, tail));
            let inside = id.chars().count() >= 3 && have.contains(&id);
            // У короткого ID два знака — это весь он.
            (inside || apart <= 2 && apart < id.chars().count()).then_some((apart, x.id.as_str()))
        })
        .collect();
    near.sort_unstable();
    near.into_iter().take(5).map(|(_, id)| one(id)).collect()
}

fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut left = row[0];
        row[0] = i + 1;
        for (j, &y) in b.iter().enumerate() {
            let replaced = left + usize::from(x != y);
            left = row[j + 1];
            row[j + 1] = replaced.min(left + 1).min(row[j] + 1);
        }
    }
    row[b.len()]
}

/// Одна строка: перевод строки в названии подделал бы соседние.
fn one(text: &str) -> String {
    clean(text).split_whitespace().collect::<Vec<_>>().join(" ")
}

fn when(at: Timestamp) -> String {
    at.to_zoned_datetime(TimeZone::system()).strftime("%Y-%m-%d %H:%M").to_string()
}

/// Связи задачи: `(вид, с кем, она ли сама начало связи)`; сначала свои.
fn links<'a>(forest: &'a Forest, is: &'a Issue) -> Vec<(&'a str, &'a str, bool)> {
    let own = is.dependencies.iter().map(|d| (d.kind.as_str(), d.depends_on_id.as_str(), true));
    let to = |d: &&Dep| d.depends_on_id == is.id;
    let theirs = forest.issues().flat_map(|x| x.dependencies.iter().filter(to));
    own.chain(theirs.map(|d| (d.kind.as_str(), d.issue_id.as_str(), false))).collect()
}

/// Задача со связями и последними комментариями; `all` — со всей перепиской, `log` — с журналом.
pub fn show(forest: &Forest, is: &Issue, comments: &[Comment], all: bool, log: Option<&[Change]>) -> String {
    let id = one(&is.id);
    let mut about = vec![one(&is.issue_type), format!("P{}", is.priority), is.status.name().to_owned()];
    about.extend(is.labels.iter().map(|l| one(l)));
    let mut head = format!("{id}: {}\n{}", one(&is.title), about.join(", "));

    let mut by_name: Vec<(String, Vec<String>)> = Vec::new();
    for (kind, other, own) in links(forest, is) {
        let name = words::task_link(&one(kind), own);
        let title = forest.get(other).map(|x| (one(&x.title), x.status.name()));
        let (title, status) = title.unwrap_or_default();
        let said = format!("{} «{title}» ({status})", one(other));
        match by_name.iter_mut().find(|(n, _)| *n == name) {
            Some((_, others)) => others.push(said),
            None => by_name.push((name, vec![said])),
        }
    }
    for (name, others) in by_name {
        match others.as_slice() {
            [only] => head.push_str(&format!("\n{name}: {only}")),
            _ => head.push_str(&format!("\n{name}:\n- {}", others.join("\n- "))),
        }
    }

    let mut parts = vec![head];
    let texts = [
        ("", &is.description),
        (words::TASK_DESIGN, &is.design),
        (words::TASK_ACCEPTANCE, &is.acceptance_criteria),
        (words::TASK_NOTES, &is.notes),
    ];
    for (title, text) in texts {
        let text = clean(text);
        if !text.trim().is_empty() {
            let title = if title.is_empty() { String::new() } else { format!("## {title}\n") };
            parts.push(format!("{title}{}", text.trim()));
        }
    }
    if !comments.is_empty() {
        let skip = if all { 0 } else { comments.len().saturating_sub(LAST) };
        parts.push(format!("## {}", words::task_comments(skip, &id)));
        for c in &comments[skip..] {
            parts.push(format!("— {}, {}\n{}", one(&c.who), when(c.at), clean(&c.text).trim()));
        }
    }
    if let Some(log) = log {
        let lines = log.iter().map(|c| {
            let change = match (&c.was, &c.now) {
                (Some(was), Some(now)) => format!("{} → {}", short(was), short(now)),
                (None, Some(now)) => format!("+ {}", short(now)),
                (Some(was), None) => format!("− {}", short(was)),
                (None, None) => String::new(),
            };
            format!("{} {}, {}: {change}", when(c.at), one(&c.who), one(&c.field))
        });
        parts.push(format!("## {}\n{}", words::TASK_LOG, lines.collect::<Vec<_>>().join("\n")));
    }
    parts.join("\n\n")
}

/// Значение в журнале — начало одной строкой: целиком его отдаёт `--json`.
fn short(value: &str) -> String {
    const LONGEST: usize = 80;
    let all = one(value);
    if all.chars().count() <= LONGEST {
        return all;
    }
    all.chars().take(LONGEST).chain(['…']).collect()
}

pub fn show_json(forest: &Forest, is: &Issue, comments: &[Comment], log: Option<&[Change]>) -> Value {
    let mut out = row_json(is);
    let links = links(forest, is).into_iter().map(|(kind, other, own)| {
        let x = forest.get(other);
        json!({"kind": kind, "id": other, "outgoing": own,
               "title": x.map(|x| &x.title), "status": x.map(|x| x.status.name())})
    });
    let said = comments.iter().map(|c| json!({"at": c.at, "who": c.who, "text": c.text}));
    out["description"] = json!(is.description);
    out["design"] = json!(is.design);
    out["acceptance_criteria"] = json!(is.acceptance_criteria);
    out["notes"] = json!(is.notes);
    out["links"] = links.collect();
    out["comments"] = said.collect();
    if let Some(log) = log {
        let log = log.iter().map(|c| json!({"at": c.at, "who": c.who, "field": c.field, "was": c.was, "now": c.now}));
        out["log"] = log.collect();
    }
    out
}

/// Коротко о задаче: то же, что в строке списка.
pub fn row_json(is: &Issue) -> Value {
    json!({"id": is.id, "title": is.title, "type": is.issue_type, "priority": is.priority,
           "status": is.status.name(), "labels": is.labels, "parent": is.parent,
           "created_at": is.created_at, "closed_at": is.closed_at})
}

/// JSON для вывода: DEL и управляющие знаки выше него serde оставляет как есть, а терминал их читает.
pub fn printed(value: &Value) -> String {
    let mut out = String::new();
    for c in format!("{value:#}").chars() {
        if c.is_control() && c != '\n' {
            out.push_str(&format!("\\u{:04x}", u32::from(c)));
        } else {
            out.push(c);
        }
    }
    out
}

/// Строка на задачу, не больше `limit`; дальше — сколько ещё.
pub fn lines(found: &[&Issue], limit: usize) -> String {
    let row = |x: &&Issue| {
        let labels: Vec<String> = x.labels.iter().map(|l| one(l)).collect();
        let labels = if labels.is_empty() { String::new() } else { format!("  [{}]", labels.join(", ")) };
        format!("{}  P{}  {}  {}{labels}", one(&x.id), x.priority, x.status.name(), one(&x.title))
    };
    let mut out: Vec<String> = found.iter().take(limit).map(row).collect();
    if found.len() > limit {
        out.push(words::task_more(found.len() - limit));
    }
    out.join("\n")
}

/// Что отобрать в `list`; без статуса — все незакрытые.
#[derive(Debug, Default)]
pub struct Filter<'a> {
    pub epic: Option<&'a str>,
    pub label: Option<&'a str>,
    pub status: Option<Status>,
    /// Только те, что можно брать сейчас.
    pub ready: bool,
}

/// Задачи по приоритету, среди равных — в порядке заведения.
pub fn list<'a>(forest: &'a Forest, filter: &Filter) -> Result<Vec<&'a Issue>> {
    let epic = filter.epic.map(|id| resolve(forest, id)).transpose()?;
    let mut found: Vec<&Issue> = forest
        .issues()
        .filter(|x| filter.status.map_or(!x.closed(), |s| x.status == s))
        .filter(|x| epic.is_none_or(|e| x.id != e && forest.within(&x.id, e)))
        .filter(|x| filter.label.is_none_or(|name| x.labels.iter().any(|l| l == name)))
        .filter(|x| !filter.ready || forest.hold(&x.id).is_none())
        .collect();
    found.sort_by_key(|x| x.priority);
    Ok(found)
}

/// Задачи, у которых в названии, тексте и комментариях есть все слова. Сначала найденные по названию,
/// потом по тексту; среди равных — незакрытые и свежие.
pub fn find<'a>(forest: &'a Forest, comments: &HashMap<String, Vec<Comment>>, query: &str) -> Result<Vec<&'a Issue>> {
    let query: Vec<(String, String)> = split(query).map(|w| (stem(&w), w)).collect();
    ensure!(!query.is_empty(), words::TASK_NO_WORDS);
    // Падежи сводит отрезанное окончание: ни `trigram`, ни поиск по началу слова FTS5 этого не делают
    // [sqlite.org/fts5.html, 4.3 и 3.3].
    let has = |text: &[(String, String)], (key, word): &(String, String)| {
        text.iter().any(|(k, w)| w.starts_with(word.as_str()) || k.starts_with(key.as_str()))
    };
    let stems = |text: &str| split(text).map(|w| (stem(&w), w)).collect::<Vec<_>>();
    let mut found: Vec<(u8, &Issue)> = forest
        .issues()
        .filter_map(|x| {
            let mut text = stems(&x.title);
            let in_title = query.iter().all(|q| has(&text, q));
            for part in [&x.description, &x.design, &x.acceptance_criteria, &x.notes] {
                text.extend(stems(part));
            }
            let in_text = query.iter().all(|q| has(&text, q));
            for c in comments.get(&x.id).into_iter().flatten() {
                text.extend(stems(&c.text));
            }
            let rank = if in_title { 0 } else { u8::from(!in_text) + 1 };
            query.iter().all(|q| has(&text, q)).then_some((rank, x))
        })
        .collect();
    found.sort_by_key(|&(rank, x)| (rank, x.closed(), Reverse(x.created_at)));
    Ok(found.into_iter().map(|(_, x)| x).collect())
}

/// Слова строчными, «ё» — как «е».
fn split(text: &str) -> impl Iterator<Item = String> {
    let text = text.to_lowercase().replace('ё', "е");
    let words: Vec<String> =
        text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect();
    words.into_iter()
}

/// Окончания русских слов, длинные раньше коротких.
const ENDINGS: [&str; 55] = [
    "иями", "ями", "ами", "ией", "иям", "ием", "иях", "ого", "его", "ому", "ему", "ыми", "ими", "ая", "яя", "ое", "ее",
    "ые", "ие", "ый", "ий", "ой", "ей", "ом", "ем", "ам", "ям", "ах", "ях", "ов", "ев", "ых", "их", "ую", "юю", "ию",
    "ия", "ии", "ью", "ья", "ьи", "ть", "а", "я", "о", "е", "ы", "и", "у", "ю", "ь", "й", "ым", "им", "ешь",
];

/// Основа русского слова: без окончания и беглой гласной («ошибок» и «ошибка» — «ошибк»). Правила
/// грубые и годятся только для сравнения двух основ. Прочие слова — как есть.
fn stem(word: &str) -> String {
    let long = |s: &&str| s.chars().count() >= 3;
    if !word.chars().all(|c| ('а'..='я').contains(&c)) {
        return word.to_owned();
    }
    let base = ["ся", "сь"].iter().find_map(|e| word.strip_suffix(e)).filter(long).unwrap_or(word);
    let base = ENDINGS.iter().find_map(|e| base.strip_suffix(e).filter(long)).unwrap_or(base);
    let mut letters: Vec<char> = base.chars().collect();
    if letters.len() >= 5 && ["ок", "ек", "ец"].iter().any(|e| base.ends_with(e)) {
        letters.remove(letters.len() - 2);
    }
    letters.into_iter().collect()
}
