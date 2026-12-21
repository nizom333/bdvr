//! Файлы, с которых начать задачу, если в ней не сказано, где смотреть. Без модели: имена из текста
//! задачи ищет git, иначе каждая сессия тратит на тот же поиск свои токены.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::{Command, Stdio};

use crate::model::Issue;

/// Сколько файлов назвать: длинный список — снова поиск.
const FILES: usize = 5;
/// Имя, которое есть в большем числе файлов, ни на что не указывает.
const COMMON: usize = 5;
/// Сколько имён искать: каждое — запуск git.
const NAMES: usize = 12;
/// Короче — обычно слово языка, а не имя из кода.
const SHORT: usize = 4;

/// Файлы проекта `dir`, где встречаются имена из задачи; пусто — задача называет файлы сама или искать нечего.
pub fn find(dir: &Path, is: &Issue) -> Vec<String> {
    let text = [&is.description, &is.acceptance_criteria, &is.notes].map(String::as_str).join("\n");
    let tracked = git(dir, &["ls-files"]);
    if text.contains("Where to look") || tracked.iter().any(|f| f.contains('/') && text.contains(f.as_str())) {
        return Vec::new();
    }
    let mut hits: BTreeMap<String, usize> = BTreeMap::new();
    for name in names(&text) {
        let named: Vec<String> = tracked.iter().filter(|f| f.rsplit('/').next() == Some(name)).cloned().collect();
        let found = if named.is_empty() { git(dir, &["grep", "-lwIF", "-e", name]) } else { named };
        if found.len() <= COMMON {
            found.into_iter().for_each(|f| *hits.entry(f).or_default() += 1);
        }
    }
    let mut files: Vec<(String, usize)> = hits.into_iter().collect();
    // Сортировка устойчивая: при равном числе имён порядок остаётся по алфавиту.
    files.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    files.into_iter().take(FILES).map(|(f, _)| f).collect()
}

/// Строка о найденных файлах для первого сообщения сессии.
pub fn hint(files: &[String]) -> Option<String> {
    (!files.is_empty())
        .then(|| format!("Files with names from the task, found by a script, maybe not all: {}", files.join(", ")))
}

/// Имена из кода: слова между обратными кавычками, без повторов.
fn names(text: &str) -> BTreeSet<&str> {
    let quoted = text.split('`').skip(1).step_by(2);
    let clean = quoted.map(|q| q.trim().trim_end_matches("()")).map(|q| q.rsplit("::").next().unwrap_or(q));
    clean.filter(|q| q.len() >= SHORT && !q.contains(char::is_whitespace)).take(NAMES).collect()
}

/// Строки ответа git; не ответил — пусто: подсказка не стоит остановки задачи.
fn git(dir: &Path, args: &[&str]) -> Vec<String> {
    let out = Command::new("git").arg("-C").arg(dir).args(args).stdin(Stdio::null()).output();
    out.map(|o| String::from_utf8_lossy(&o.stdout).lines().map(str::to_owned).collect()).unwrap_or_default()
}
