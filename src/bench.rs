//! Сравнение настроек: одни и те же закрытые задачи делаются заново, каждая — в своей копии от
//! исходного коммита, а засчитывают их приёмочные проверки. Ветки проекта и beads не меняются.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::accept::{self, Answer};
use crate::claude::{Claude, Trial};
use crate::config;
use crate::environ;
use crate::finish;
use crate::journal::Spend;
use crate::model::Issue;
use crate::price;
use crate::proc::{self, Cmd};
use crate::rules;
use crate::settings::Checks;
use crate::setup;
use crate::tasks;

/// Меньше запусков каждой задачи ничего не доказывают: разброс между ними больше разницы настроек.
pub const RUNS: u32 = 3;

/// Сколько последних коммитов видит сессия: столько же обычно хватает, чтобы понять стиль проекта.
const HISTORY: &str = "--depth=50";

/// Задача набора.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub title: String,
    /// Описание, критерии и заметки.
    pub text: String,
    /// Коммит, с которого её начинали.
    pub from: String,
}

/// Один запуск одной задачи.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cell {
    pub task: String,
    /// Прошли все приёмочные проверки.
    pub accepted: bool,
    pub tokens: u64,
    pub micros: u64,
    pub secs: u64,
    pub requests: u32,
}

/// Прогон набора с одними настройками.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Round {
    pub at: Timestamp,
    pub model: String,
    pub effort: String,
    pub cells: Vec<Cell>,
}

/// Чего прогон не превысит.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bound {
    pub sessions: u32,
    pub dollars: u32,
    /// Столько вышло бы, если бы всё читалось из кеша: дешевле токенов не бывает.
    pub tokens: u64,
}

pub fn bound(tasks: usize, runs: u32, cap: u32, model: &str) -> Bound {
    let sessions = u32::try_from(tasks).unwrap_or(u32::MAX).saturating_mul(runs);
    let dollars = sessions.saturating_mul(cap);
    let read = Spend { read: 1_000_000, ..Spend::default() };
    // Модели нет в прайсе — граница по цене неназванной: ноль обещал бы токены без конца.
    let million = Some(price::micros(model, &read)).filter(|m| *m > 0).unwrap_or_else(|| price::micros("", &read));
    Bound { sessions, dollars, tokens: u64::from(dollars).saturating_mul(1_000_000_000_000) / million }
}

/// Медиана и края.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range {
    pub median: u64,
    pub min: u64,
    pub max: u64,
}

impl Range {
    fn of(mut all: Vec<u64>) -> Option<Self> {
        all.sort_unstable();
        let (min, max) = (*all.first()?, *all.last()?);
        Some(Self { median: all[all.len() / 2].midpoint(all[(all.len() - 1) / 2]), min, max })
    }

    /// Пересекаются ли прогоны: тогда разница меньше разброса.
    pub fn meets(&self, other: &Self) -> bool {
        self.min <= other.max && other.min <= self.max
    }
}

/// Итог задачи в одном прогоне.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Score {
    pub accepted: usize,
    pub runs: usize,
    pub tokens: Range,
    pub secs: Range,
}

impl Round {
    /// Задачи прогона по порядку.
    pub fn tasks(&self) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        for c in &self.cells {
            if !out.contains(&c.task.as_str()) {
                out.push(&c.task);
            }
        }
        out
    }

    /// `None` — такой задачи в прогоне нет.
    pub fn score(&self, task: &str) -> Option<Score> {
        let own: Vec<&Cell> = self.cells.iter().filter(|c| c.task == task).collect();
        Some(Score {
            accepted: own.iter().filter(|c| c.accepted).count(),
            runs: own.len(),
            tokens: Range::of(own.iter().map(|c| c.tokens).collect())?,
            secs: Range::of(own.iter().map(|c| c.secs).collect())?,
        })
    }
}

/// Набор на диске: задачи, их проверки и прошлые прогоны.
pub struct Bench<'a> {
    pub claude: &'a Claude,
    dir: PathBuf,
}

impl<'a> Bench<'a> {
    /// `board` — папка доски проекта: вне его папки, как и проверки.
    pub fn open(claude: &'a Claude, board: &Path, set: &str) -> Result<Self> {
        let good = |c: char| c.is_alphanumeric() || "-_".contains(c);
        ensure!(!set.is_empty() && set.chars().all(good), "имя набора — буквы, цифры, «-» и «_»: {set}");
        Ok(Self { claude, dir: board.join("bench").join(set) })
    }

    fn accept(&self) -> PathBuf {
        self.dir.join("accept")
    }

    pub fn tasks(&self) -> Result<Vec<Task>> {
        read_all(&self.dir.join("tasks"))
    }

    /// Прошлые прогоны, от старых к новым.
    pub fn rounds(&self) -> Result<Vec<Round>> {
        let mut all: Vec<Round> = read_all(&self.dir.join("rounds"))?;
        all.sort_by_key(|r| r.at);
        Ok(all)
    }

    /// Кладёт в набор сделанную задачу. `from` — с какого коммита её начинали. Без кода задачи
    /// проверки обязаны не проходить: иначе засчитали бы и пустую работу.
    pub fn add(&self, is: &Issue, from: &str, checks: &Path) -> Result<usize> {
        let project = &self.claude.project;
        let found = accept::list(checks, project, &is.id)?;
        ensure!(!found.is_empty(), "{}: нет приёмочных проверок, засчитывать нечем", is.id);
        accept::copy(&found, &self.accept(), project, &is.id)?;
        let parts = [&is.description, &is.acceptance_criteria, &is.notes];
        let text: Vec<&str> = parts.into_iter().map(|p| p.trim()).filter(|p| !p.is_empty()).collect();
        let task = Task { id: is.id.clone(), title: is.title.clone(), text: text.join("\n\n"), from: from.to_owned() };
        let place = Place::new(&self.dir)?;
        clone(project, from, &place.copy())?;
        ensure!(
            !self.accepted(&task, &place, &environ::added(&place.copy()))?,
            "{}: проверки проходят и без её кода, засчитывать нечем",
            is.id
        );
        write(&self.dir.join("tasks").join(format!("{}.json", rules::task_branch(&is.id))), &task)?;
        Ok(found.len())
    }

    /// Делает каждую задачу `runs` раз. Прогон записан после каждого запуска: оборвётся — сделанное
    /// и оплаченное останется.
    pub fn run(&self, model: &str, effort: &str, runs: u32, cap: u32, say: &dyn Fn(&Task, &Cell)) -> Result<Round> {
        let tasks = self.tasks()?;
        let mut round = Round { at: Timestamp::now(), model: model.into(), effort: effort.into(), cells: Vec::new() };
        let file = self.dir.join("rounds").join(format!("{}.json", round.at.as_millisecond()));
        // По кругу, а не подряд: занятость серверов тогда ложится на все задачи поровну.
        for _ in 0..runs {
            for task in &tasks {
                let cell = self.once(task, model, effort, cap)?;
                say(task, &cell);
                round.cells.push(cell);
                write(&file, &round)?;
            }
        }
        Ok(round)
    }

    fn once(&self, task: &Task, model: &str, effort: &str, cap: u32) -> Result<Cell> {
        let place = Place::new(&self.dir)?;
        let copy = place.copy();
        clone(&self.claude.project, &task.from, &copy)?;
        flow_skill(&copy)?;
        // До сессии: дописав имя в `.bdvr/env`, она открыла бы своему коду в проверке чужой ключ.
        let added = environ::added(&copy);
        // Файлом, а не в сообщении: иначе текст задачи прошёл бы через подстановки скилла.
        let told = place.0.join("task.md");
        fs::write(&told, format!("# {}: {}\n\n{}\n", task.id, task.title, task.text))?;
        let prompt = format!(
            "/bdvr-implement {}\n\nThis is an isolated copy without beads: `bd` and `bdvr` do not work here, skip every step that needs them. The whole task is attached. Commit your work and end with READY: @\"{}\"",
            task.id,
            told.display()
        );
        let is = Issue { id: task.id.clone(), title: task.title.clone(), ..Issue::default() };
        // Отметки — вне копии: без папки для них не ставятся хуки, и пробная сессия шла бы не так, как в очереди.
        let marks = Some(place.0.join("marks"));
        let claude = Claude { project: copy.clone(), in_place: true, marks, ..self.claude.clone() };
        let since = Instant::now();
        let tried = claude.attempt(&Trial {
            is: &is,
            prompt: &prompt,
            // Папки `.beads` там нет: настоящая база задач недостижима, даже если запрет обойдут.
            rule: &rules::session(&place.0, None, cap, false, tasks::speaking()),
            model,
            effort,
            cap,
            closed: &self.dir,
            beads: &place.0.join(".beads"),
        })?;
        let secs = since.elapsed().as_secs();
        Ok(Cell {
            task: task.id.clone(),
            accepted: self.accepted(task, &place, &added)?,
            tokens: tried.spend.tokens(),
            micros: tried.spend.micros,
            secs,
            requests: tried.requests,
        })
    }

    /// Проходят ли все проверки задачи в её копии.
    fn accepted(&self, task: &Task, place: &Place, added: &[String]) -> Result<bool> {
        let copy = place.copy();
        let checks = accept::list(&self.accept(), &self.claude.project, &task.id)?;
        ensure!(!checks.is_empty(), "{}: проверки набора пропали", task.id);
        let env = [("BDV_TASK".to_owned(), rules::task_branch(&task.id))];
        let (files, _) = config::layers(&self.claude.home, &self.claude.project);
        let limit = finish::minutes(Checks::of(&files).accept_minutes);
        let mut all = true;
        for c in checks {
            let log = place.0.join(format!("accept-{}.log", c.name));
            match c.run(&copy, added, &env, &log, limit)? {
                Answer::Works => {}
                Answer::Missing => all = false,
                // Стенд не поднялся — это не ошибка модели.
                Answer::Broken(code) => {
                    let said = fs::read_to_string(&log).unwrap_or_default();
                    let last = said.lines().last().unwrap_or_default();
                    bail!("{}: проверка {} не смогла проверить, код {code:?}: {last}", task.id, c.name)
                }
            }
        }
        Ok(all)
    }
}

/// Папка одного запуска; уходит вместе с ним. Лежит во временной папке: до проекта и проверок из
/// неё не дойти по соседству.
struct Place(PathBuf);

impl Place {
    fn new(set: &Path) -> Result<Self> {
        fs::create_dir_all(set).with_context(|| format!("не создать {}", set.display()))?;
        let name = format!("bdvr-bench-{}-{}", std::process::id(), Timestamp::now().as_nanosecond());
        let dir = std::env::temp_dir().join(name);
        fs::create_dir(&dir).with_context(|| format!("не создать {}", dir.display()))?;
        Ok(Self(dir.canonicalize()?))
    }

    fn copy(&self) -> PathBuf {
        self.0.join("work")
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Копия проекта на коммите `from`. Более поздних коммитов в ней нет: в них лежит готовое решение.
fn clone(project: &Path, from: &str, to: &Path) -> Result<()> {
    fs::create_dir_all(to)?;
    let git = |args: &[&str]| {
        proc::run(&Cmd {
            program: "git".into(),
            args: args.iter().map(ToString::to_string).collect(),
            only: None,
            env: Vec::new(),
            dir: to.to_owned(),
            timeout: Duration::from_secs(300),
        })
    };
    let source = format!("file://{}", project.display());
    git(&["init", "-q", "-b", "bench"])?;
    git(&["fetch", "-q", "--no-tags", HISTORY, &source, from]).with_context(|| format!("не взять коммит {from}"))?;
    git(&["reset", "-q", "--hard", "FETCH_HEAD"])?;
    // Адрес проекта из копии убран: сессии он не нужен.
    let _ = fs::remove_file(to.join(".git/FETCH_HEAD"));
    Ok(())
}

/// Скилл сессии: в старом коммите его могло не быть. От git он скрыт, иначе сессия закоммитила бы
/// его вместе с работой.
fn flow_skill(copy: &Path) -> Result<()> {
    if copy.join(setup::skill_file("bdvr-implement")).exists() {
        return Ok(());
    }
    let hidden: Vec<String> = setup::install(copy, false)?.placed.iter().map(|n| setup::skill_file(n)).collect();
    let info = copy.join(".git/info");
    fs::create_dir_all(&info)?;
    fs::write(info.join("exclude"), hidden.join("\n") + "\n").context("скилл сессии не скрыт от git")
}

fn read_all<T: serde::de::DeserializeOwned>(dir: &Path) -> Result<Vec<T>> {
    let Ok(entries) = fs::read_dir(dir) else { return Ok(Vec::new()) };
    let mut files: Vec<PathBuf> =
        entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
    files.sort();
    let read = |p: &PathBuf| serde_json::from_slice(&fs::read(p)?).with_context(|| format!("испорчен {}", p.display()));
    files.iter().map(read).collect()
}

fn write<T: Serialize>(file: &Path, what: &T) -> Result<()> {
    fs::create_dir_all(file.parent().context("нет папки")?)?;
    // Рядом и переименовать: оборванная запись не испортит уже оплаченного.
    let new = file.with_extension("new");
    fs::write(&new, serde_json::to_vec_pretty(what)?)?;
    fs::rename(&new, file).with_context(|| format!("не записать {}", file.display()))
}
