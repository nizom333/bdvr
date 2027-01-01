//! Вторая часть `bdvr clean`: то, что решает человек («Решите сами»), и пути из документов проекта,
//! которых нет («Устарело»). Здесь только читают: ничего из этого `--yes` не трогает.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::Path;

use anyhow::Result;

use crate::clean::{Clean, precious, size};
use crate::forest::{self, GROUP_PREFIX};
use crate::model::Issue;
use crate::work::{BUILT, DEPS};
use crate::{rules, words};

#[derive(Debug, Default)]
pub struct Report {
    pub doubt: Vec<Doubt>,
    pub stale: Vec<Stale>,
}

/// О чём решать: по этому слову окно выбирает, что предложить.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    Untracked,
    Build,
    Log,
    Script,
    Document,
    Branch,
}

impl Sort {
    pub fn name(self) -> &'static str {
        match self {
            Self::Untracked => "untracked",
            Self::Build => "build",
            Self::Log => "log",
            Self::Script => "script",
            Self::Document => "document",
            Self::Branch => "branch",
        }
    }

    /// Причина для отчёта; у ветки она своя, по тому, влита ли.
    fn why(self) -> &'static str {
        match self {
            Self::Untracked => words::DOUBT_UNTRACKED,
            Self::Build => words::DOUBT_BUILD,
            Self::Log => words::DOUBT_LOG,
            Self::Script => words::DOUBT_SCRIPT,
            Self::Document => words::DOUBT_DOCUMENT,
            Self::Branch => words::DOUBT_BRANCH,
        }
    }
}

#[derive(Debug)]
pub struct Doubt {
    pub sort: Sort,
    /// Путь в проекте или «ветка …».
    pub what: String,
    pub why: &'static str,
    /// Место на диске; у ветки без копии его нет.
    pub size: Option<u64>,
}

/// Путь, названный в документе, который в проекте был, а теперь его нет.
#[derive(Debug)]
pub struct Stale {
    pub file: String,
    pub line: usize,
    pub path: String,
}

/// Документы, которые читают агенты и люди: пути из них сверяются с проектом.
const DOCUMENTS: [&str; 3] = ["CLAUDE.md", "AGENTS.md", "README.md"];

/// Служебное: копии задач, настройки агента, база задач.
const OWN: [&str; 3] = [".claude", ".beads", ".git"];

impl Clean {
    pub fn report(&self, tasks: &[Issue]) -> Result<Report> {
        let project = &self.work.project;
        let tracked = self.work.tracked()?;
        let untracked = self.work.untracked(project)?;
        let mut doubt = strays(project, &tracked, &untracked, &self.work.unignored()?);
        doubt.extend(self.unreferenced(&tracked)?);
        doubt.extend(self.foreign(tasks)?);
        // Истории может не быть вовсе: без неё терять было нечего.
        let gone = || self.work.dropped().unwrap_or_default();
        Ok(Report { doubt, stale: stale(project, &tracked, &untracked, gone) })
    }

    /// Скрипты и документы в git, имени которых нет ни в одном другом файле.
    fn unreferenced(&self, tracked: &[String]) -> Result<Vec<Doubt>> {
        let candidates: Vec<(&String, Sort)> =
            tracked.iter().filter(|f| !hidden(f)).filter_map(|f| Some((f, loose(f)?))).collect();
        let names: BTreeSet<&str> = candidates.iter().map(|(f, _)| file_name(f)).collect();
        let mentions = self.work.mentions(&names.into_iter().collect::<Vec<_>>())?;
        let alone = |file: &str| !mentions.iter().any(|(by, name)| by != file && name == file_name(file));
        let found = candidates.into_iter().filter(|(f, _)| alone(f));
        let doubt = |(f, sort): (&String, Sort)| Doubt {
            sort,
            what: f.clone(),
            why: sort.why(),
            size: Some(size(&self.work.project.join(f))),
        };
        Ok(found.map(doubt).collect())
    }

    /// Ветки, которых очередь не заводила.
    fn foreign(&self, tasks: &[Issue]) -> Result<Vec<Doubt>> {
        let groups = tasks.iter().flat_map(|t| t.labels.iter().filter_map(|l| l.strip_prefix(GROUP_PREFIX)));
        let owners: HashSet<String> =
            tasks.iter().map(|t| t.id.as_str()).chain(groups).map(rules::task_branch).collect();
        let trees = self.work.trees()?;
        // Первая копия в списке git — сам проект.
        let current = trees.first().and_then(|t| t.branch.as_deref());
        let mut out = Vec::new();
        for name in self.work.branches()? {
            let base = self.work.base.as_deref();
            let kept = [base, current].contains(&Some(name.as_str()))
                || ["develop", "main", "master"].contains(&name.as_str());
            let owner = name.strip_suffix("-integration").unwrap_or(&name);
            if kept || owners.contains(&name) || owners.contains(owner) {
                continue;
            }
            let why = match base {
                Some(base) if self.work.contains(base, &name)? => words::DOUBT_BRANCH_MERGED,
                Some(_) => words::DOUBT_BRANCH_AHEAD,
                None => Sort::Branch.why(),
            };
            let copy = trees.iter().find(|t| t.branch.as_deref() == Some(&name));
            let size = copy.map(|t| size(&t.path));
            out.push(Doubt { sort: Sort::Branch, what: words::doubt_branch(&name), why, size });
        }
        Ok(out)
    }
}

/// Папки сборки, журналы и неотслеживаемое. Игнорируемое, кроме сборки и журналов, спрятано
/// нарочно и мусором не считается.
fn strays(project: &Path, tracked: &[String], untracked: &[String], unignored: &[String]) -> Vec<Doubt> {
    let known: HashSet<&str> = tracked.iter().flat_map(|f| folders(f)).collect();
    let unignored: HashSet<&str> = unignored.iter().map(String::as_str).collect();
    // Путь → о чём речь и размер.
    let mut found: BTreeMap<String, (Sort, u64)> = BTreeMap::new();
    for file in untracked {
        let path = file.trim_end_matches('/');
        let parts: Vec<&str> = path.split('/').collect();
        // Имя с косой чертой — вложенный репозиторий: он сам тоже папка.
        let inside = if file.ends_with('/') { parts.len() } else { parts.len() - 1 };
        if parts[..inside].iter().any(|p| OWN.contains(p)) {
            continue;
        }
        let deps = parts[..inside].iter().position(|p| DEPS.contains(p));
        let dirs: Vec<&str> = folders(path).chain(file.ends_with('/').then_some(path)).collect();
        let built =
            dirs[..deps.unwrap_or(dirs.len())].iter().find(|d| BUILT.contains(&file_name(d)) && !known.contains(**d));
        let (what, sort) = if let Some(dir) = built {
            (format!("{dir}/"), Sort::Build)
        } else if deps.is_some() || hidden(path) {
            continue;
        } else if let Some(dir) = dirs.iter().find(|d| ["log", "logs"].contains(&file_name(d)) && !known.contains(**d))
        {
            (format!("{dir}/"), Sort::Log)
        } else if path.ends_with(".log") {
            (path.to_owned(), Sort::Log)
        } else if unignored.contains(file.as_str()) {
            // Новая папка называется целиком.
            let new = dirs.iter().find(|d| !known.contains(**d));
            (new.map_or_else(|| path.to_owned(), |d| format!("{d}/")), Sort::Untracked)
        } else {
            continue;
        };
        found.entry(what).or_insert((sort, 0)).1 += size(&project.join(path));
    }
    found.into_iter().map(|(what, (sort, size))| Doubt { sort, what, why: sort.why(), size: Some(size) }).collect()
}

/// Папки пути, от верхней.
fn folders(path: &str) -> impl Iterator<Item = &str> {
    path.match_indices('/').map(|(i, _)| &path[..i])
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Настройки, ключи, базы и данные приложения: таких в отчёте нет и по имени.
fn hidden(path: &str) -> bool {
    let name = file_name(path).to_lowercase();
    precious(path)
        || path.split('/').any(|p| p.starts_with(".env") || ["pgdata", "dbdata", "storage", "secrets"].contains(&p))
        || name.starts_with("secret")
        || [".npmrc", ".netrc", ".pgpass", ".htpasswd"].contains(&name.as_str())
        || [".p8", ".gpg", ".asc", ".dump", ".sql", ".sql.gz", "-wal", "-shm", "-journal", ".rdb", ".mdb"]
            .iter()
            .any(|end| name.ends_with(end))
}

/// Скрипт или документ, на который кто-то должен ссылаться, — какой из двух. Тесты, точки
/// входа и то, что находят по имени или папке, не в счёт.
fn loose(file: &str) -> Option<Sort> {
    let parts: Vec<&str> = file.split('/').collect();
    let (name, dirs) = parts.split_last()?;
    let (stem, extension) = name.rsplit_once('.')?;
    let by_folder = [
        "test",
        "tests",
        "__tests__",
        "spec",
        "specs",
        "bin",
        "cmd",
        "hooks",
        "migrations",
        ".github",
        ".husky",
        ".claude",
        ".cursor",
        ".beads",
    ];
    let test = stem.starts_with("test_") || ["_test", ".test", ".spec", "_spec"].iter().any(|e| stem.ends_with(e));
    let entry = ["main", "__main__", "__init__", "index", "conftest", "build", "setup", "manage"].contains(&stem);
    let convention =
        ["README", "CHANGELOG", "LICENSE", "CONTRIBUTING", "CLAUDE", "AGENTS", "SKILL", "SECURITY", "CODE_OF_CONDUCT"]
            .iter()
            .any(|c| stem.to_uppercase().starts_with(c))
            || ["CMakeLists.txt", "robots.txt"].contains(name)
            || name.starts_with("requirements");
    let built = dirs.iter().any(|d| DEPS.contains(d) || BUILT.contains(d));
    if test || entry || convention || built || dirs.iter().any(|d| by_folder.contains(d)) {
        return None;
    }
    let script = ["sh", "bash", "zsh", "fish", "ps1", "bat", "cmd"].contains(&extension)
        || (["py", "rb", "pl", "js", "mjs", "ts", "php"].contains(&extension)
            && dirs.iter().any(|d| ["script", "scripts", "tools"].contains(d)));
    let document = ["md", "markdown", "txt", "rst", "adoc", "pdf", "docx"].contains(&extension);
    if script { Some(Sort::Script) } else { document.then_some(Sort::Document) }
}

/// Есть ли `path` среди `files`: `engine.rs` и `app/queue.rs` называют и без начала пути.
fn named<'a>(path: &str, mut files: impl Iterator<Item = &'a String>) -> bool {
    let tail = format!("/{path}");
    files.any(|f| match path.ends_with('/') {
        true => f.starts_with(path) || f.contains(&tail),
        false => f == path || f.ends_with(&tail),
    })
}

/// `gone` — что когда-то было под git. Спрашивают, только когда есть о чём: история бывает длинной.
fn stale(project: &Path, tracked: &[String], untracked: &[String], gone: impl FnOnce() -> Vec<String>) -> Vec<Stale> {
    let exists = |path: &str| project.join(path).exists() || named(path, tracked.iter().chain(untracked));
    let mut out: Vec<Stale> = Vec::new();
    for file in DOCUMENTS {
        let Ok(text) = fs::read_to_string(project.join(file)) else { continue };
        let mut fenced = false;
        for (i, line) in text.lines().enumerate() {
            if line.trim_start().starts_with("```") {
                fenced = !fenced;
                continue;
            }
            if fenced {
                continue;
            }
            for path in paths(line).into_iter().filter(|p| !exists(p)) {
                out.push(Stale { file: file.into(), line: i + 1, path });
            }
        }
    }
    // Имя, которого в git не было никогда, — пример или файл чужого проекта, а не потеря: из 25 строк
    // отчёта на самом bdvr такими были 23 [24.12.2026].
    if !out.is_empty() {
        let gone = gone();
        out.retain(|s| named(&s.path, gone.iter()));
    }
    out
}

/// Пути проекта в строке документа: в обратных кавычках и в ссылках. Того, что появляется при
/// работе (сборка, зависимости, журналы) или не называется вовсе, здесь нет.
fn paths(line: &str) -> Vec<String> {
    let quoted = line.split('`').skip(1).step_by(2).filter_map(|text| {
        let path = text.split(':').next().unwrap_or_default();
        let folder = path.len() > 1 && path.ends_with('/');
        // Без папки путь узнаётся только по знакомому расширению: `Queue.step` — не файл.
        let known = [
            "rs", "md", "toml", "json", "yaml", "yml", "sh", "py", "js", "ts", "tsx", "jsx", "go", "rb", "php", "java",
            "kt", "swift", "c", "h", "cpp", "html", "css", "scss", "vue", "svelte", "txt", "lock", "mk", "ex", "exs",
        ];
        let file =
            forest::file(path).filter(|p| p.contains('/') || p.rsplit('.').next().is_some_and(|e| known.contains(&e)));
        file.or_else(|| folder.then(|| path.strip_prefix("./").unwrap_or(path).to_owned()))
    });
    let linked = line.split("](").skip(1).filter_map(|rest| {
        let target = rest.split([')', '#']).next()?;
        (!target.is_empty() && !target.contains(':')).then(|| target.strip_prefix("./").unwrap_or(target).to_owned())
    });
    let plain = |p: &String| {
        !p.starts_with(['~', '/', '$', '-'])
            && !p.contains(|c: char| c.is_whitespace() || "*?<>{}[]|$=…\\".contains(c))
            && !p.contains("..")
            && !p.ends_with(".log")
            && !p.split('/').any(|part| DEPS.contains(&part) || BUILT.contains(&part) || OWN.contains(&part))
            && !hidden(p.trim_end_matches('/'))
    };
    quoted.chain(linked).filter(plain).collect()
}
