//! Урок исправленного бага: какая задача его внесла — по git, без модели — и почему его пропустили,
//! из отчёта сессии.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use anyhow::Result;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::work::{Range, Work};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lesson {
    pub at: Timestamp,
    /// Задачи из заголовков `commits`; пусто — по истории не видно.
    pub tasks: Vec<String>,
    /// Коммиты, писавшие исправленные строки.
    pub commits: Vec<String>,
    /// Что менял сам исправляющий.
    pub files: Vec<String>,
    /// `why` отчёта.
    pub why: Vec<String>,
}

/// Запись доски: урок бага.
pub fn note(issue: &str) -> String {
    format!("lesson {issue}")
}

/// Строка прежней версии, которую исправление убрало или изменило.
struct Gone {
    file: String,
    line: usize,
    bare: String,
}

/// Кто писал строки, убранные или изменённые работой `ranges` бага `bug`. Добавленное автора не
/// называет, переформатированное и перенесённое без изменений — тоже. `ids` — все задачи проекта.
pub fn find(work: &Work, ranges: &[Range], bug: &str, ids: &BTreeSet<&str>) -> Result<Lesson> {
    let mut tasks = BTreeSet::new();
    let mut commits = BTreeSet::new();
    let mut files = BTreeSet::new();
    for (from, to) in ranges {
        let (gone, touched) = gone(work, from, to)?;
        files.extend(touched);
        let mut by_file: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        gone.iter().for_each(|g| by_file.entry(&g.file).or_default().push(g.line));
        for (file, lines) in by_file {
            for (sha, subject) in blame(work, from, file, &lines)? {
                let words = subject.split(|c: char| c.is_whitespace() || ":,;()[]'\"«»".contains(c));
                let named = words.map(|w| w.trim_end_matches('.')).filter(|w| *w != bug && ids.contains(w));
                tasks.extend(named.map(str::to_owned));
                commits.insert(sha[..8.min(sha.len())].to_owned());
            }
        }
    }
    Ok(Lesson {
        tasks: tasks.into_iter().collect(),
        commits: commits.into_iter().collect(),
        files: files.into_iter().collect(),
        ..Lesson::default()
    })
}

/// Убранные и изменённые строки диапазона и все тронутые им файлы.
fn gone(work: &Work, from: &str, to: &str) -> Result<(Vec<Gone>, Vec<String>)> {
    let at = &work.project;
    let list = work.git(at, &["diff", "--name-status", "-M", "-z", from, to])?;
    let mut parts = list.split('\0').filter(|p| !p.is_empty());
    let mut gone = Vec::new();
    let mut files = Vec::new();
    // Сколько раз строка добавлена: столько таких же убранных — перенос, а не правка.
    let mut added: HashMap<String, usize> = HashMap::new();
    while let (Some(status), Some(old)) = (parts.next(), parts.next()) {
        let new = if status.starts_with(['R', 'C']) { parts.next().unwrap_or(old) } else { old };
        files.push(new.to_owned());
        let patch = work.git(
            at,
            &["diff", "-M", "--unified=0", "--no-color", "--no-ext-diff", "--no-textconv", from, to, "--", old, new],
        )?;
        for hunk in patch.split("\n@@ ").skip(1) {
            let mut lines = hunk.lines();
            // `-12,3 +14 @@ …`: номер первой убранной строки.
            let head = lines.next().unwrap_or_default();
            let first = head.strip_prefix('-').and_then(|h| h.split([',', ' ']).next());
            let Some(first) = first.and_then(|n| n.parse::<usize>().ok()) else { continue };
            let (mut minus, mut plus) = (Vec::new(), Vec::new());
            for line in lines.take_while(|l| !l.starts_with("diff --git ")) {
                if let Some(l) = line.strip_prefix('-') {
                    minus.push(bare(l));
                } else if let Some(l) = line.strip_prefix('+') {
                    plus.push(bare(l));
                }
            }
            if joined(&minus) == joined(&plus) {
                continue;
            }
            plus.into_iter().for_each(|l| *added.entry(l).or_default() += 1);
            let numbered = minus.into_iter().enumerate();
            gone.extend(numbered.map(|(i, bare)| Gone { file: old.to_owned(), line: first + i, bare }));
        }
    }
    gone.retain(|g| {
        if let Some(n) = added.get_mut(&g.bare).filter(|n| **n > 0) {
            *n -= 1;
            return false;
        }
        // Скобка или пустая строка автора бага не называет.
        g.bare.chars().any(char::is_alphanumeric)
    });
    Ok((gone, files))
}

/// Строка без пробелов: отступ и выравнивание — не правка.
fn bare(line: &str) -> String {
    line.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Кусок одной строкой — чтобы перенос на новые строки, с запятой в конце списка, не был правкой.
fn joined(lines: &[String]) -> String {
    lines.concat().replace(",)", ")").replace(",]", "]").replace(",}", "}")
}

/// Коммиты и их заголовки, писавшие строки `lines` файла на `commit`. `-w -M -C` — чтобы
/// переформатировавший или перенёсший коммит не принял вину на себя.
fn blame(work: &Work, commit: &str, file: &str, lines: &[usize]) -> Result<BTreeMap<String, String>> {
    // Подряд идущие — одним куском: у переписанного файла их тысячи, а командная строка не бесконечна.
    let runs = lines.chunk_by(|a, b| a + 1 == *b);
    let spans: Vec<String> = runs.map(|r| format!("-L{},{}", r[0], r[r.len() - 1])).collect();
    let mut args = vec!["blame", "--no-textconv", "--line-porcelain", "-w", "-M", "-C"];
    args.extend(spans.iter().map(String::as_str));
    args.extend([commit, "--", file]);
    let out = work.git(&work.project, &args)?;
    let mut all = BTreeMap::new();
    let mut sha = "";
    for line in out.lines().filter(|l| !l.starts_with('\t')) {
        let word = line.split(' ').next().unwrap_or_default();
        if word.len() >= 40 && word.bytes().all(|b| b.is_ascii_hexdigit()) {
            sha = word;
        } else if let Some(subject) = line.strip_prefix("summary ") {
            all.insert(sha.to_owned(), subject.to_owned());
        }
    }
    Ok(all)
}
