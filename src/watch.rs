//! Сбор снимка мира: доска, задачи, сессии и журналы. Им пользуются экран в терминале и окно.
//!
//! Один шаг — `step`; экран крутит шаги в своих потоках (`start`), окно — когда ему нужно.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Result;
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::board::Board;
use crate::claude::{self, Claude};
use crate::forest::Forest;
use crate::how::{self, How};
use crate::journal::Journal;
use crate::kinds::Rules;
use crate::screen::Shot;
use crate::store::Store;
use crate::tasks::Door;
use crate::{accept, config, digest, exits, found, report, settings, spans, summary, words, work};

const BOARD_EVERY: Duration = Duration::from_secs(1);
const AGENTS_EVERY: Duration = Duration::from_secs(5);
const TASKS_EVERY: Duration = Duration::from_secs(15);
/// Как часто смотреть, не сдвинулась ли очередь: тогда задачи и сессии читаются сразу.
const QUEUE_EVERY: Duration = Duration::from_millis(500);
const EVENTS: u32 = 500;
/// Запись доски с лимитами подписки.
pub const LIMITS: &str = "limits";
/// Имя задач в строке о том, что не прочиталось.
pub const TASKS: &str = "задачи";
const BACKUPS: &str = "копии задач";

pub type Shared = Arc<Mutex<Shot>>;

/// Пустой снимок проекта в папке `project`.
pub fn shot(project: &Path) -> Shared {
    let project = project.file_name().unwrap_or_default().to_string_lossy().into_owned();
    Arc::new(Mutex::new(Shot { project, ..Shot::default() }))
}

/// Чужой текст без управляющих знаков терминала.
pub fn plain(text: &str) -> String {
    text.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect()
}

/// `Claude` на аккаунте, на котором начата очередь проекта, вместе с сессиями на других: иначе их не
/// увидеть и не открыть.
pub fn queue_claude(board: &Board, home: &Path, project: &Path) -> Claude {
    let recorded = board.note::<How>(how::KEY).ok().flatten().and_then(|h| h.account);
    let mut claude = Claude {
        account: claude::account_of(recorded, home),
        home: home.to_owned(),
        project: project.to_owned(),
        in_place: false,
        marks: None,
        session: Default::default(),
        away: Vec::new(),
    };
    claude.away = board.away(&claude.account_dir()).unwrap_or_default();
    claude
}

/// Замок снимка: паника другого потока его не отнимает.
pub fn see(shot: &Shared) -> MutexGuard<'_, Shot> {
    shot.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Отмечает, прочиталось ли `what`, и отдаёт прочитанное.
pub fn heard<T>(shot: &Shared, what: &'static str, answer: Result<T>) -> Option<T> {
    let mut s = see(shot);
    match answer {
        Ok(v) => {
            s.troubles.remove(what);
            Some(v)
        }
        Err(e) => {
            s.troubles.insert(what, format!("{what}: {e:#}"));
            None
        }
    }
}

/// Читает в `shot` доску и журналы, пока не остановят программу, и так же задачи с сессиями.
pub fn start(shot: &Shared, home: &Path, project: &Path, root: &Path) -> Result<()> {
    let mut board = BoardWatch::new(home, project, root)?;
    let mut world = WorldWatch::new(home, project, root)?;
    let seen = Arc::clone(shot);
    thread::spawn(move || {
        loop {
            board.step(&seen);
            thread::sleep(BOARD_EVERY);
        }
    });
    let seen = Arc::clone(shot);
    thread::spawn(move || {
        loop {
            world.step(&seen);
            thread::sleep(QUEUE_EVERY);
        }
    });
    Ok(())
}

/// Задачи и сессии: каждый ответ ждут до нескольких секунд, поэтому отдельно от доски.
pub struct WorldWatch {
    claude: Claude,
    board: Board,
    checks: PathBuf,
    /// Основная папка проекта: проверки хранятся по ней.
    at: PathBuf,
    agents_at: Option<Instant>,
    tasks_at: Option<Instant>,
    queue: Option<crate::engine::Queue>,
}

impl WorldWatch {
    pub fn new(home: &Path, project: &Path, root: &Path) -> Result<Self> {
        let board = Board::open(root, project)?;
        Ok(Self {
            claude: queue_claude(&board, home, project),
            board,
            checks: accept::root(home),
            at: work::main_tree(project),
            agents_at: None,
            tasks_at: None,
            queue: None,
        })
    }

    /// Читает то, чему пришёл срок.
    pub fn step(&mut self, shot: &Shared) {
        let (home, project) = (self.claude.home.clone(), self.claude.project.clone());
        // Каждый раз заново: очередь могла начаться или кончиться, а настройка — смениться.
        let door = || Door::of(&home, &project);
        // Комментарии — только у задачи, которую смотрят в списке, и сразу, как её выбрали.
        let looking = see(shot).looking.clone();
        let have = see(shot).comments.as_ref().map(|(id, _)| id.clone());
        if let Some(id) = looking.filter(|id| have.as_ref() != Some(id) || self.tasks_at.is_none()) {
            let said = heard(shot, TASKS, door().and_then(|d| d.comments(&id))).unwrap_or_default();
            see(shot).comments = Some((id, said.iter().map(|c| plain(c)).collect()));
        }
        let moved = {
            let s = see(shot);
            let moved = s.queue != self.queue;
            self.queue.clone_from(&s.queue);
            moved
        };
        let due = |at: Option<Instant>, every| moved || at.is_none_or(|t| t.elapsed() >= every);
        // Новую очередь могли начать на другом аккаунте, пока экран открыт.
        if moved {
            self.claude = queue_claude(&self.board, &home, &project);
        }
        if due(self.agents_at, AGENTS_EVERY) {
            if let Some(agents) = heard(shot, "claude", self.claude.agents()) {
                see(shot).agents = agents;
            }
            self.agents_at = Some(Instant::now());
        }
        if due(self.tasks_at, TASKS_EVERY) {
            if let Some(all) = heard(shot, TASKS, door().and_then(|d| d.list())) {
                see(shot).forest = Some(Forest::new(all));
            }
            let checks = accept::counts(&self.checks, &self.at);
            let unmet = unmet(&self.checks, &self.at, self.queue.as_ref());
            let failed = Store::backup_trouble(&home.join(".config/bdvr"), &project);
            let mut s = see(shot);
            match failed {
                Some(why) => s.troubles.insert(BACKUPS, plain(&words::backup_failed(&why))),
                None => s.troubles.remove(BACKUPS),
            };
            s.checks = checks;
            s.unmet = unmet;
            // Комментарии могли прибавиться: перечитать их со следующим кругом.
            s.comments = None;
            drop(s);
            self.tasks_at = Some(Instant::now());
        }
    }
}

/// Доска и журналы сессий.
pub struct BoardWatch {
    board: Board,
    home: PathBuf,
    project: PathBuf,
    journals: HashMap<String, (String, Journal)>,
    counted: Option<Instant>,
    /// Поднятые, что с подъёма закрывали: счёт с beads — запуск `bd`, поэтому не каждый раз.
    reclosed: BTreeSet<String>,
}

impl BoardWatch {
    pub fn new(home: &Path, project: &Path, root: &Path) -> Result<Self> {
        Ok(Self {
            board: Board::open(root, project)?,
            home: home.to_owned(),
            project: project.to_owned(),
            journals: HashMap::new(),
            counted: None,
            reclosed: BTreeSet::new(),
        })
    }

    pub fn step(&mut self, shot: &Shared) {
        let claude = queue_claude(&self.board, &self.home, &self.project);
        let read = read_board(shot, &self.board, &claude, Some(&mut self.journals), &self.reclosed);
        heard(shot, "доска", read);
        // Перебирает всю историю доски: чаще, чем задачи, незачем.
        if self.counted.is_none_or(|at| at.elapsed() >= TASKS_EVERY) {
            if let Some((typical, usual)) = heard(shot, "доска", summary::typical(&self.board)) {
                let mut shot = see(shot);
                (shot.typical, shot.usual) = (typical, usual);
            }
            let gone = Door::of(&claude.home, &claude.project)
                .and_then(|door| door.reclosed(&self.board, self.board.raised()?.keys()));
            if let Some(gone) = heard(shot, "доска", gone) {
                self.reclosed = gone;
            }
            self.counted = Some(Instant::now());
        }
    }
}

/// Снимок одним чтением, без сессий и их журналов: хватает там, где нужны очередь, её вопросы и ход.
pub fn once(home: &Path, project: &Path, root: &Path) -> Result<Shot> {
    let board = Board::open(root, project)?;
    let claude = queue_claude(&board, home, project);
    let shot = shot(project);
    read_board(&shot, &board, &claude, None, &BTreeSet::new())?;
    let queue = see(&shot).queue.clone();
    let mut s = std::mem::take(&mut *see(&shot));
    s.forest = Some(Forest::new(Door::of(home, project)?.list()?));
    s.unmet = unmet(&accept::root(home), &work::main_tree(project), queue.as_ref());
    Ok(s)
}

/// Критерии, по которым одним не проходят отложенные задачи.
fn unmet(checks: &Path, at: &Path, queue: Option<&crate::engine::Queue>) -> BTreeMap<String, String> {
    let parked = queue.into_iter().flat_map(|q| &q.parked);
    let unmet = parked.filter_map(|p| {
        let crate::engine::Why::Check { flaw, .. } = &p.why else { return None };
        let all = accept::list(checks, at, &p.issue).ok()?;
        Some((p.issue.clone(), exits::unmet(&all, flaw)?.what.clone()))
    });
    unmet.collect()
}

/// Читает доску и, если даны, журналы. Медленное — без замка: экран не замирает.
fn read_board(
    shot: &Shared,
    board: &Board,
    claude: &Claude,
    journals: Option<&mut HashMap<String, (String, Journal)>>,
    reclosed: &BTreeSet<String>,
) -> Result<()> {
    let now = Timestamp::now();
    let today = now.to_zoned_datetime(TimeZone::system()).start_of_day()?.timestamp();
    let (queue, running, outdated) = (board.queue()?, board.running(), board.outdated());
    let how = board.note(how::KEY)?;
    let mut raised = board.raised()?;
    // Идущая очередь свои подъёмы ведёт сама.
    if queue.is_none() {
        raised.retain(|id, _| !reclosed.contains(id));
    }
    let (chain, dropped) = (board.chain()?, board.dropped()?);
    let plan = board.plan()?;
    let base = board.base()?;
    let delays = if running { board.delays()? } else { Vec::new() };
    let (stood, beat) = (board.stood()?, board.seen()?);
    let (files, skipped) = config::layers(&claude.home, &claude.project);
    let mut settled = how::How::new(settings::Layer::flags([]), files.clone());
    settled.chosen_rules = board.note::<Option<Rules>>(how::RULES)?.flatten();
    settled.settle_rules(&files);
    let since = queue.as_ref().map_or(today, |q| q.started.min(today));
    let (events, runs, limits) = (board.events(None, EVENTS)?, board.runs(since)?, board.note(LIMITS)?);
    let sleeps = board.note(spans::SLEEPS)?.unwrap_or_default();
    let pauses = board.note(spans::PAUSES)?.unwrap_or_default();
    let past = digest::past(board);
    let landing = digest::landing(board)?;
    // Замок до черновика: отпустивший его черновик уже записал.
    let sorting = found::sorting(board);
    let (notes, draft) = (board.found()?, found::draft(board)?);
    let ids = queue.iter().flat_map(|q| q.jobs.iter().map(|j| &j.issue).chain(q.parked.iter().map(|p| &p.issue)));
    let ids = ids.chain(queue.iter().flat_map(|q| &q.done));
    let (mut reports, mut marks) = (HashMap::new(), HashMap::new());
    for id in ids {
        if let Some(kept) = board.note(&spans::note(id))? {
            marks.insert(id.clone(), kept);
        }
        if let Some(report) = board.note(&report::note(id))? {
            reports.insert(id.clone(), report);
        }
    }
    let stages = match &queue {
        Some(q) => board.note(&spans::stages(q.target.name()))?.unwrap_or_default(),
        None => Vec::new(),
    };
    let seen = journals.map(|known| claude.journals(board.dir(), queue.as_ref(), known)).unwrap_or_default();
    let mut s = see(shot);
    (s.now, s.today, s.queue, s.running, s.how) = (now, today, queue, running, how);
    (s.outdated, s.delays, s.stood, s.seen) = (outdated, delays, stood, beat);
    s.raised = raised;
    (s.chain, s.dropped, s.base, s.plan) = (chain, dropped, base, plan);
    s.landing = landing;
    (s.events, s.runs, s.limits, s.journals) = (events, runs, limits, seen);
    (s.reports, s.settled, s.marks, s.stages) = (reports, settled, marks, stages);
    (s.sleeps, s.pauses, s.past) = (sleeps, pauses, past);
    (s.files, s.skipped) = (files, skipped);
    (s.found, s.notes, s.draft) = (notes.len(), notes, draft);
    s.sorting = sorting || s.sent;
    Ok(())
}
