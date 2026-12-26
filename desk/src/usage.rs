//! Аккаунты, их лимиты и расходы проекта — для разделов «Расходы» и «Аккаунты». Из папки аккаунта
//! ничего не читается: только имя, путь и снятые программой лимиты.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use anyhow::Result;
use bdvr::board::Board;
use bdvr::claude::Claude;
use bdvr::engine::Cost;
use bdvr::pace::{Limits, STALE};
use bdvr::settings::MAIN;
use bdvr::tasks::Door;
use bdvr::{claude, config, prefs, settings, work};
use jiff::Timestamp;
use jiff::tz::TimeZone;

#[derive(Debug, Clone, PartialEq)]
pub struct Account {
    pub name: String,
    pub dir: PathBuf,
    /// Основной есть всегда, и из списка его не убрать.
    pub main: bool,
    pub exists: bool,
    pub reading: Option<(Timestamp, Limits)>,
    /// Последняя попытка снять лимиты не вышла: `reading`, если есть, — прежнее.
    pub failed: bool,
}

/// Сколько потрачено задачей; из нескольких в работе — самой дорогой.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pub issue: String,
    /// Номер без приставки проекта.
    pub number: String,
    pub tokens: u64,
    /// Миллионные доли доллара.
    pub micros: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Spent {
    pub task: Option<Task>,
    pub bug: Option<Task>,
    /// Последний запуск очереди; `None` — их не было.
    pub run: Option<u64>,
    pub day: u64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Usage {
    pub accounts: Vec<Account>,
    /// `None` — доску не прочитать.
    pub spent: Option<Spent>,
}

/// Папки аккаунтов, чьи лимиты снять не вышло, и когда: пробовать снова — вместе с устареванием.
static FAILED: Mutex<BTreeMap<PathBuf, Timestamp>> = Mutex::new(BTreeMap::new());
/// Виды задач в работе: спрашивать их у хранилища при каждом чтении — это запуск `bd`.
static BUGS: Mutex<BTreeMap<(PathBuf, String), bool>> = Mutex::new(BTreeMap::new());
static ASKING: AtomicBool = AtomicBool::new(false);

fn lock<T>(of: &'static Mutex<T>) -> MutexGuard<'static, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn accounts(home: &Path, project: &Path) -> Vec<Account> {
    let layers = config::layers(home, project).0;
    let failed = lock(&FAILED);
    let account = |a: settings::Account| Account {
        main: a.name == MAIN,
        exists: a.dir.is_dir(),
        reading: config::reading(home, &a.dir),
        failed: failed.contains_key(&a.dir),
        name: a.name,
        dir: a.dir,
    };
    settings::accounts(&layers, home).into_iter().map(account).collect()
}

pub fn read(home: &Path, project: &Path) -> Usage {
    let spent = spent(home, project).map_err(|why| eprintln!("bdvr: {why:#}")).ok();
    Usage { accounts: accounts(home, project), spent }
}

fn spent(home: &Path, project: &Path) -> Result<Spent> {
    let root = home.join(".config/bdvr");
    let main = work::main_folder(project);
    if !Board::place(&root, &main).exists() {
        return Ok(Spent::default());
    }
    let board = Board::open(&root, &main)?;
    let now = Timestamp::now();
    let today = now.to_zoned_datetime(TimeZone::system()).start_of_day().map_or(now, |z| z.timestamp());
    let queue = board.queue()?;
    let going: Vec<&str> = queue.iter().flat_map(|q| &q.jobs).map(|j| j.issue.as_str()).collect();
    let costs = board.costs()?;
    let bugs = bugs(home, &main, &going);
    let prefix = going.first().and_then(|id| id.rsplit_once('-')).map(|(p, _)| format!("{p}-")).unwrap_or_default();
    let task = |id: &&str| {
        let all = costs.get(*id).map(Vec::as_slice).unwrap_or_default();
        let sum = |of: fn(&Cost) -> u64| all.iter().map(|(_, cost)| of(cost)).sum();
        let number = id.strip_prefix(&prefix).unwrap_or(id).to_owned();
        Task { issue: (*id).to_owned(), number, tokens: sum(|c| c.tokens), micros: sum(|c| c.micros) }
    };
    Ok(Spent {
        task: going.iter().map(task).max_by_key(|t| t.tokens),
        bug: going.iter().filter(|id| bugs.iter().any(|b| b == *id)).map(task).max_by_key(|t| t.tokens),
        run: queue.as_ref().map(|q| board.spent(q.started)).transpose()?,
        day: board.spent(today)?,
    })
}

/// Какие из задач в работе — баги.
fn bugs(home: &Path, project: &Path, going: &[&str]) -> Vec<String> {
    let key = |id: &str| (project.to_owned(), id.to_owned());
    let mut known = lock(&BUGS);
    if going.iter().any(|id| !known.contains_key(&key(id))) {
        match Door::of(home, project).and_then(|door| door.list()) {
            Ok(all) => {
                for id in going {
                    known.insert(key(id), all.iter().any(|i| i.id == *id && i.issue_type == "bug"));
                }
            }
            Err(why) => eprintln!("bdvr: {why:#}"),
        }
    }
    going.iter().filter(|id| known.get(&key(id)) == Some(&true)).map(|id| (*id).to_owned()).collect()
}

/// Снимает устаревшие лимиты, как `bdvr config`; токенов это не стоит.
pub fn refresh(home: &Path, project: &Path) {
    if ASKING.swap(true, Ordering::SeqCst) {
        return;
    }
    refresh_with(home, project, |dir| {
        let claude = Claude {
            account: claude::account_of(Some(dir.to_owned()), home),
            home: home.to_owned(),
            project: project.to_owned(),
            in_place: false,
            marks: None,
            session: Default::default(),
            away: Vec::new(),
        };
        claude.limits(Timestamp::now(), &AtomicBool::new(false))
    });
    ASKING.store(false, Ordering::SeqCst);
}

fn refresh_with(home: &Path, project: &Path, ask: impl Fn(&Path) -> Result<Limits>) {
    for account in accounts(home, project) {
        let now = Timestamp::now();
        let fresh = |at: Timestamp| now.duration_since(at) < STALE;
        let tried = lock(&FAILED).get(&account.dir).copied();
        // Несуществующую папку claude создал бы сам.
        if !account.exists || account.reading.is_some_and(|(at, _)| fresh(at)) || tried.is_some_and(fresh) {
            continue;
        }
        match ask(&account.dir).and_then(|limits| config::remember_reading(home, &account.dir, now, &limits)) {
            Ok(()) => {
                lock(&FAILED).remove(&account.dir);
            }
            Err(why) => {
                eprintln!("bdvr: {why:#}");
                lock(&FAILED).insert(account.dir, now);
            }
        }
    }
}

/// Дописывает папку аккаунта; отдаёт имя, под которым она записана.
pub fn add(home: &Path, project: &Path, dir: &Path) -> Result<String, String> {
    prefs::add_account(home, project, dir).map_err(|why| format!("{why:#}"))
}

/// Убирает аккаунт из списка, папку не трогает.
pub fn remove(home: &Path, project: &Path, name: &str) -> Result<(), String> {
    prefs::remove_account(home, project, name).map_err(|why| format!("{why:#}"))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use anyhow::bail;
    use bdvr::pace::{Span, Window};

    use super::*;

    #[test]
    fn a_reading_is_taken_when_it_is_old_and_a_failure_is_remembered() {
        let home = std::env::temp_dir().join(format!("bdvr-usage-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        let (project, dir) = (home.join("shop"), home.join(".claude"));
        fs::create_dir_all(&project).expect("проект");
        // Нет папки — спрашивать нечего.
        refresh_with(&home, &project, |_| bail!("не спрашивать"));
        assert!(!accounts(&home, &project)[0].failed);
        fs::create_dir_all(&dir).expect("аккаунт");

        let old = Limits(vec![Window { span: Span::Week, model: None, used: 5.0, resets: Timestamp::now() }]);
        let then = Timestamp::now() - STALE - STALE;
        config::remember_reading(&home, &dir, then, &old).expect("прежнее");
        refresh_with(&home, &project, |_| bail!("нет сети"));
        let now = accounts(&home, &project).remove(0);
        assert!(now.failed);
        assert_eq!(now.reading, Some((then, old.clone())), "прежние цифры остаются со своим временем");

        // Сразу снова не спрашивают.
        refresh_with(&home, &project, |_| Ok(Limits::default()));
        assert_eq!(accounts(&home, &project)[0].reading, Some((then, old)));
        lock(&FAILED).remove(&dir);
        refresh_with(&home, &project, |_| Ok(Limits::default()));
        let now = accounts(&home, &project).remove(0);
        assert!(!now.failed && now.reading.is_some_and(|(at, _)| at > then));
    }
}
