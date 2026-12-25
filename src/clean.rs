//! `bdvr clean`: мусор проекта, который можно убрать без модели. Удаляется только то, про что
//! известно, что оно не нужно; всё сомнительное остаётся. Что считается мусором, решают
//! `branch`, `gone`, `old` и `dolt::lost`: по ним строится список, и по ним же каждая запись
//! проверяется ещё раз перед удалением.

use std::fs::{self, File};
use std::io::ErrorKind;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};
use jiff::Timestamp;

use crate::board::Board;
use crate::dolt::{self, Lost};
use crate::forest::GROUP_PREFIX;
use crate::model::Issue;
use crate::work::{BUILT, DEPS, Work};
use crate::{found, rules, words};

/// Проект и то, что в нём считать мусором.
pub struct Clean {
    /// `work.base` — основная ветка; без неё копии и ветки не трогаются.
    pub work: Work,
    /// Где лежат доски.
    pub root: PathBuf,
    pub log_days: u32,
    /// Сколько дней после закрытия задачи живут её снимки.
    pub keep_days: u32,
    pub now: Timestamp,
    /// Осиротевшие серверы базы: `dolt::lost`.
    pub servers: Vec<Lost>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Junk {
    /// Влитая ветка очереди и её рабочая копия, если есть.
    Branch {
        name: String,
        copy: Option<PathBuf>,
    },
    /// Доска проекта, папки которого больше нет.
    Board {
        dir: PathBuf,
        project: PathBuf,
    },
    /// Доски, на которых нет ни одной записи.
    Blank(Vec<PathBuf>),
    Log(PathBuf),
    /// Снимок, который не нужен ни находке, ни задаче.
    Shot(PathBuf),
    Server(Lost),
}

#[derive(Debug, Clone)]
pub struct Item {
    pub junk: Junk,
    /// Место на диске; у процесса — ноль.
    pub size: u64,
}

impl Item {
    pub fn line(&self) -> String {
        match &self.junk {
            Junk::Branch { name, copy } => words::clean_branch(name, copy.as_deref(), self.size),
            Junk::Board { dir, project } => words::clean_board(dir, project, self.size),
            Junk::Blank(dirs) => words::clean_blank(dirs.len(), self.size),
            Junk::Log(file) => words::clean_log(file, self.size),
            Junk::Shot(file) => words::clean_shot(file, self.size),
            Junk::Server(server) => words::clean_server(server),
        }
    }
}

#[derive(Debug, Default)]
pub struct Found {
    pub items: Vec<Item>,
    /// Что похоже на мусор, но оставлено, и почему.
    pub kept: Vec<String>,
}

#[derive(Debug, Default)]
pub struct Removed {
    pub count: usize,
    pub freed: u64,
    pub kept: Vec<String>,
}

enum Verdict {
    Junk(Item),
    Kept(String),
    /// Не мусор: говорить не о чем.
    Live,
}

impl Clean {
    pub fn scan(&self, tasks: &[Issue]) -> Result<Found> {
        let mut found = Found::default();
        let own = Board::place(&self.root, &self.work.project);
        if own.is_dir() && Board::hold(&own).is_none() {
            found.kept.push(words::CLEAN_RUNNING.into());
        } else {
            if self.work.base.is_some() {
                for name in self.work.branches()? {
                    match self.branch(&name, tasks)? {
                        Verdict::Junk(item) => found.items.push(item),
                        Verdict::Kept(why) => found.kept.push(why),
                        Verdict::Live => {}
                    }
                }
            }
            found.items.extend(logs(&own).iter().filter_map(|file| self.old(file)));
        }
        found.items.extend(self.shots(&own, tasks)?);
        let mut boards: Vec<PathBuf> = entries(&self.root);
        boards.sort();
        let idle = boards.iter().filter(|dir| **dir != own).filter_map(|dir| gone(dir).map(|item| (dir, item)));
        found.items.extend(idle.filter(|(dir, _)| Board::hold(dir).is_some()).map(|(_, item)| item));
        boards.retain(|dir| *dir != own && blank(dir) && Board::hold(dir).is_some());
        if !boards.is_empty() {
            let size = boards.iter().map(|dir| size(dir)).sum();
            found.items.push(Item { junk: Junk::Blank(boards), size });
        }
        found.items.extend(self.servers.iter().map(|s| Item { junk: Junk::Server(s.clone()), size: 0 }));
        Ok(found)
    }

    /// Убирает то из `items`, что и сейчас мусор. Замок очереди проекта держится всё это время.
    pub fn remove(&self, items: &[Item], tasks: &[Issue], say: &dyn Fn(&str)) -> Result<Removed> {
        let own = Board::place(&self.root, &self.work.project);
        let lock: Option<File> = if own.is_dir() { Board::hold(&own) } else { None };
        let running = own.is_dir() && lock.is_none();
        let mut done = Removed::default();
        if running {
            done.kept.push(words::CLEAN_RUNNING.into());
        }
        for item in items {
            let removed = match &item.junk {
                Junk::Branch { .. } | Junk::Log(_) if running => continue,
                Junk::Branch { name, .. } => match self.branch(name, tasks)? {
                    Verdict::Junk(now) => {
                        let Junk::Branch { copy, .. } = &now.junk else { continue };
                        let gone = self.work.drop_branch(name, copy.as_ref(), say);
                        Some((now, gone))
                    }
                    Verdict::Kept(why) => {
                        done.kept.push(why);
                        None
                    }
                    Verdict::Live => None,
                },
                Junk::Board { dir, .. } => {
                    // Замок — чтобы очередь не началась на доске, которую убирают.
                    let held = Board::hold(dir);
                    held.and_then(|_held| {
                        let now = gone(dir)?;
                        let removed = fs::remove_dir_all(dir).with_context(|| dir.display().to_string());
                        Some((now, removed))
                    })
                }
                Junk::Blank(dirs) => {
                    let (mut gone, mut size, mut result) = (Vec::new(), 0, Ok(()));
                    for dir in dirs {
                        let held = Board::hold(dir);
                        if held.is_none() || !blank(dir) {
                            continue;
                        }
                        let space = self::size(dir);
                        match fs::remove_dir_all(dir).with_context(|| dir.display().to_string()) {
                            Ok(()) => {
                                gone.push(dir.clone());
                                size += space;
                            }
                            why => result = why,
                        }
                    }
                    (!gone.is_empty() || result.is_err()).then_some((Item { junk: Junk::Blank(gone), size }, result))
                }
                Junk::Log(file) => self.old(file).filter(|_| logs(&own).contains(file)).map(|now| {
                    let removed = fs::remove_file(file).with_context(|| file.display().to_string());
                    (now, removed)
                }),
                Junk::Shot(file) => {
                    let now = self.shots(&own, tasks)?.into_iter().find(|i| i.junk == item.junk);
                    now.map(|now| (now, fs::remove_file(file).with_context(|| file.display().to_string())))
                }
                Junk::Server(server) => dolt::stop_lost(server).map(|stopped| {
                    (item.clone(), if stopped { Ok(()) } else { Err(anyhow!(words::CLEAN_SERVER_STAYS)) })
                }),
            };
            match removed {
                Some((now, Ok(()))) => {
                    done.count += if let Junk::Blank(dirs) = &now.junk { dirs.len() } else { 1 };
                    done.freed += now.size;
                    say(&words::clean_removed(&now.line()));
                }
                Some((now, Err(why))) => done.kept.push(words::clean_failed(&now.line(), &format!("{why:#}"))),
                None => {}
            }
        }
        Ok(done)
    }

    /// Снимки доски, которые пора убрать: не записаны ни в одной находке, а задачи, в тексте которых
    /// названы, закрыты давно.
    fn shots(&self, board: &Path, tasks: &[Issue]) -> Result<Vec<Item>> {
        let dir = board.join(found::SHOTS);
        // По ссылке ушли бы в чужую папку.
        if !fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
            return Ok(Vec::new());
        }
        let waiting = Board::ready(board)?.found()?;
        let edge = self.now.as_second() - i64::from(self.keep_days) * 24 * 60 * 60;
        let mut files = entries(&dir);
        files.sort();
        let unused = |file: PathBuf| {
            let meta = fs::symlink_metadata(&file).ok().filter(fs::Metadata::is_file)?;
            let name = file.file_name()?.to_str()?;
            let recorded = waiting.iter().flat_map(|f| &f.shots).any(|shot| shot.path.file_name() == file.file_name());
            let needed = tasks.iter().any(|t| {
                let texts = [&t.description, &t.design, &t.acceptance_criteria, &t.notes];
                let fresh = !t.closed() || t.closed_at.is_none_or(|at| at.as_second() >= edge);
                fresh && texts.iter().any(|text| text.contains(name))
            });
            (!recorded && !needed).then(|| Item { junk: Junk::Shot(file.clone()), size: meta.blocks() * 512 })
        };
        Ok(files.into_iter().filter_map(unused).collect())
    }

    /// Ветка очереди, влитая в основную, копия которой ничего не потеряет.
    fn branch(&self, name: &str, tasks: &[Issue]) -> Result<Verdict> {
        let Some(base) = &self.work.base else { return Ok(Verdict::Live) };
        if name == base || !finished(name, tasks) || !self.work.has(name)? || !self.work.contains(base, name)? {
            return Ok(Verdict::Live);
        }
        let tree = self.work.trees()?.into_iter().find(|t| t.branch.as_deref() == Some(name));
        let Some(tree) = tree else {
            let junk = Junk::Branch { name: name.into(), copy: None };
            return Ok(Verdict::Junk(Item { junk, size: 0 }));
        };
        let at = tree.path;
        if !self.is_copy(&at) {
            return Ok(Verdict::Kept(words::clean_elsewhere(name, &at)));
        }
        if at.exists() {
            if self.work.clean_tree(&at)?.is_none() {
                return Ok(Verdict::Kept(words::clean_dirty(name)));
            }
            if let Some(file) = self.work.untracked(&at)?.into_iter().find(|f| self.would_lose(&at, f)) {
                return Ok(Verdict::Kept(words::clean_precious(name, &file)));
            }
        }
        let size = size(&at);
        Ok(Verdict::Junk(Item { junk: Junk::Branch { name: name.into(), copy: Some(at) }, size }))
    }

    /// Лежит ли копия там, где их заводит очередь, и не уводит ли ссылка из проекта.
    fn is_copy(&self, at: &Path) -> bool {
        let Ok(project) = self.work.project.canonicalize() else { return false };
        let Ok(copies) = self.work.project.join(".claude/worktrees").canonicalize() else { return false };
        if !copies.starts_with(&project) || fs::symlink_metadata(at).is_ok_and(|m| m.is_symlink()) {
            return false;
        }
        // Папку копии могли уже убрать: сверяется родитель.
        let parent = at.parent().and_then(|p| p.canonicalize().ok());
        parent.is_some_and(|parent| parent == copies)
    }

    /// Пропадёт ли вместе с копией `at` то, что трогать нельзя: в проекте такого же файла нет.
    fn would_lose(&self, at: &Path, file: &str) -> bool {
        if !precious(file) {
            return false;
        }
        let copy = at.join(file);
        let Ok(meta) = fs::symlink_metadata(&copy) else { return false };
        // Ссылку git уберёт саму, не то, на что она ведёт.
        if meta.is_symlink() {
            return false;
        }
        let same = || Some(fs::read(&copy).ok()? == fs::read(self.work.project.join(file)).ok()?);
        !meta.is_file() || same() != Some(true)
    }

    /// Журнал очереди старше срока.
    fn old(&self, file: &Path) -> Option<Item> {
        let meta = fs::symlink_metadata(file).ok().filter(fs::Metadata::is_file)?;
        let written = Timestamp::try_from(meta.modified().ok()?).ok()?;
        let edge = self.now.as_second() - i64::from(self.log_days) * 24 * 60 * 60;
        (written.as_second() < edge).then(|| Item { junk: Junk::Log(file.into()), size: meta.blocks() * 512 })
    }
}

/// Кончена ли работа, ради которой очередь завела ветку `name`. Чужая ветка — нет.
fn finished(name: &str, tasks: &[Issue]) -> bool {
    let task = |branch: &str| tasks.iter().find(|t| rules::task_branch(&t.id) == branch);
    if let Some(task) = task(name) {
        return task.closed();
    }
    let Some(owner) = name.strip_suffix("-integration") else { return false };
    if let Some(epic) = task(owner) {
        return epic.closed() && tasks.iter().filter(|t| t.parent == epic.id).all(Issue::closed);
    }
    let labelled = |t: &&Issue| {
        t.labels.iter().filter_map(|l| l.strip_prefix(GROUP_PREFIX)).any(|group| rules::task_branch(group) == owner)
    };
    let mut group = tasks.iter().filter(labelled).peekable();
    group.peek().is_some() && group.all(Issue::closed)
}

/// Файлы, которые git не вернёт и которые не пересобрать: настройки, ключи, базы, данные.
pub(crate) fn precious(file: &str) -> bool {
    let parts: Vec<&str> = file.trim_end_matches('/').split('/').collect();
    let Some((name, folders)) = parts.split_last() else { return false };
    // В зависимостях и сборке всё ставится и собирается заново, в том числе чужие тестовые ключи.
    if folders.iter().any(|p| DEPS.contains(p) || BUILT.contains(p)) {
        return false;
    }
    // Вложенный репозиторий: что в нём, отсюда не видно.
    if file.ends_with('/') {
        return !DEPS.contains(name) && !BUILT.contains(name);
    }
    let extension = Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or_default();
    let pair = |a: &str, b: &[&str]| parts.windows(2).any(|w| w[0] == a && b.contains(&w[1]));
    parts.iter().any(|p| p.starts_with(".env") || ["pgdata", "dbdata", "mysql-data", "postgres-data"].contains(p))
        || ["pem", "key", "p12", "pfx", "jks", "keystore", "ppk", "db", "sqlite", "sqlite3"].contains(&extension)
        || ["id_rsa", "id_ed25519", "id_ecdsa", "auth.json", "credentials.json"].contains(name)
        || pair(".beads", &["dolt", "embeddeddolt"])
        || pair("storage", &["app"])
}

/// Папку проекта удалили или перенесли. Только если есть её родитель: иначе это может быть
/// неподключённый диск.
pub fn vanished(project: &Path) -> bool {
    let parent = project.parent().filter(|p| p.is_dir() && *p != Path::new("/Volumes"));
    parent.is_some() && fs::symlink_metadata(project).is_err_and(|e| e.kind() == ErrorKind::NotFound)
}

/// Доска, все записанные проекты которой исчезли.
fn gone(dir: &Path) -> Option<Item> {
    if !fs::symlink_metadata(dir).ok()?.is_dir() || !fs::symlink_metadata(dir.join("board.db")).ok()?.is_file() {
        return None;
    }
    // Переписка законченных задач больше нигде не лежит. Не прочиталась папка — считаем, что она там есть.
    let empty = |mut all: fs::ReadDir| all.next().is_none();
    if !fs::read_dir(Board::journals_in(dir)).map_or_else(|e| e.kind() == ErrorKind::NotFound, empty) {
        return None;
    }
    let projects = Board::projects_of(dir);
    if !projects.iter().all(|p| vanished(p)) {
        return None;
    }
    let project = projects.into_iter().next()?;
    Some(Item { junk: Junk::Board { dir: dir.into(), project }, size: size(dir) })
}

/// Доска, на которой никто ничего не записал, даже проекта: прежние версии оставляли такую после любой
/// короткой команды. Терять в ней нечего, а понадобится — появится снова.
fn blank(dir: &Path) -> bool {
    let own = |f: &PathBuf| f.file_name().is_some_and(|n| n == "lock" || n.to_string_lossy().starts_with("board.db"));
    fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()) && entries(dir).iter().all(own) && Board::blank(dir)
}

/// Журналы доски: `run.log` и `*.log` проверок задач. Остальное там нужно, пока задача не закрыта.
/// По ссылкам не ходим.
fn logs(board: &Path) -> Vec<PathBuf> {
    let real = |p: &Path| fs::symlink_metadata(p).is_ok_and(|m| m.is_dir());
    let checks = board.join("checks");
    let tasks = if real(&checks) { entries(&checks) } else { Vec::new() };
    let files = tasks.iter().filter(|t| real(t)).flat_map(|t| entries(t));
    let mut all: Vec<PathBuf> = files.filter(|f| f.extension().is_some_and(|e| e == "log")).collect();
    all.push(board.join("run.log"));
    all.sort();
    all
}

fn entries(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect()
}

/// Место на диске, без переходов по ссылкам.
pub(crate) fn size(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else { return 0 };
    let inside = if meta.is_dir() { entries(path).iter().map(|p| size(p)).sum() } else { 0 };
    meta.blocks() * 512 + inside
}
