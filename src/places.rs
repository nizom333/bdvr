//! Файлы, с которых начать задачу, если в ней не сказано, где смотреть. Без модели: имена из текста
//! задачи ищет git, иначе каждая сессия тратит на тот же поиск свои токены.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::forest;
use crate::model::Issue;
use crate::work::INERT;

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

/// Сколько байт файлов прикладывать к первому сообщению: 30 КиБ, решение в bdvr-9st. Они остаются в
/// контексте на всю сессию, а окупаются тем, что файл не открывают отдельным запросом.
const ATTACHED: u64 = 30 * 1024;

/// Файлы из «Where to look», которые уходят с первым сообщением.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Attached {
    /// Путь в проекте и размер в байтах.
    pub files: Vec<(String, u64)>,
    /// Не поместились: их сессия откроет сама.
    pub rest: Vec<String>,
}

/// Что приложить из рабочей копии `dir`. `closed` — папки и файлы, закрытые сессиям.
pub fn attach(dir: &Path, is: &Issue, closed: &[PathBuf]) -> Attached {
    let mut out = Attached::default();
    let named = forest::named(&is.description);
    let Ok(root) = dir.canonicalize() else { return out };
    if named.is_empty() {
        return out;
    }
    let tracked = git(dir, &["-c", "core.quotePath=false", "ls-files"]);
    let mut left = ATTACHED;
    for path in named {
        if out.rest.contains(&path) || out.files.iter().any(|(f, _)| *f == path) || !tracked.contains(&path) {
            continue;
        }
        let Some(size) = plain(&root, &path, closed) else { continue };
        if size <= left {
            left -= size;
            out.files.push((path, size));
        } else {
            out.rest.push(path);
        }
    }
    out
}

/// Размер файла, если это обычный текст внутри `root`, а не ссылка наружу и не закрытое.
fn plain(root: &Path, path: &str, closed: &[PathBuf]) -> Option<u64> {
    let at = root.join(path);
    let real = at.canonicalize().ok()?;
    let shut = |c: &PathBuf| real.starts_with(c.canonicalize().as_ref().unwrap_or(c));
    if !real.starts_with(root) || !fs::symlink_metadata(&at).ok()?.is_file() || closed.iter().any(shut) {
        return None;
    }
    let size = real.metadata().ok()?.len();
    // Большой не приложим в любом случае: читать его незачем.
    let text = size > ATTACHED || fs::read(&real).is_ok_and(|b| !b.contains(&0) && String::from_utf8(b).is_ok());
    (size > 0 && text).then_some(size)
}

impl Attached {
    /// Строки для первого сообщения. Содержимое вкладывает сам Claude Code по `@пути`: тогда файл
    /// считается прочитанным и его можно сразу править, а команда или `@имя` внутри него остаются
    /// текстом [проба 22.12.2026]. Содержимое в самом сообщении прошло бы через подстановки скилла.
    pub fn message(&self, dir: &Path) -> Option<String> {
        if self.files.is_empty() {
            return None;
        }
        let paths: Vec<String> = self.files.iter().map(|(f, _)| format!("@\"{}\"", dir.join(f).display())).collect();
        let mut said = format!(
            "Files from `Where to look`, attached in full from your worktree, no need to open them: {}",
            paths.join(" ")
        );
        if !self.rest.is_empty() {
            said += &format!("\nToo big to attach, open them yourself: {}", self.rest.join(", "));
        }
        Some(said)
    }
}

/// Имена из кода: слова между обратными кавычками, без повторов.
fn names(text: &str) -> BTreeSet<&str> {
    let quoted = text.split('`').skip(1).step_by(2);
    let clean = quoted.map(|q| q.trim().trim_end_matches("()")).map(|q| q.rsplit("::").next().unwrap_or(q));
    clean.filter(|q| q.len() >= SHORT && !q.contains(char::is_whitespace)).take(NAMES).collect()
}

/// Строки ответа git; не ответил — пусто: подсказка не стоит остановки задачи.
pub fn git(dir: &Path, args: &[&str]) -> Vec<String> {
    let out = Command::new("git").args(INERT).arg("-C").arg(dir).args(args).stdin(Stdio::null()).output();
    out.map(|o| String::from_utf8_lossy(&o.stdout).lines().map(str::to_owned).collect()).unwrap_or_default()
}
