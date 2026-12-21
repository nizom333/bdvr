//! Экран вживую: снимок мира собирают отдельные потоки, этот рисует его и слушает клавиши.

use std::collections::HashMap;
use std::io::{IsTerminal, stdin, stdout};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use bdvr::bd;
use bdvr::board::{Board, Demand};
use bdvr::claude::{self, Claude};
use bdvr::forest::Forest;
use bdvr::journal::Journal;
use bdvr::screen::{self, Action, Shot, Ui};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyEventKind};
use ratatui::crossterm::execute;

use crate::{LIMITS, drop_task, start_in_background};

/// Как часто перерисовывать; клавиша будит сразу.
const FRAME: Duration = Duration::from_millis(500);
const BOARD_EVERY: Duration = Duration::from_secs(1);
const AGENTS_EVERY: Duration = Duration::from_secs(5);
const TASKS_EVERY: Duration = Duration::from_secs(15);
/// Как часто смотреть, не сдвинулась ли очередь: тогда задачи и сессии читаются сразу.
const QUEUE_EVERY: Duration = Duration::from_millis(500);
const EVENTS: u32 = 500;

type Shared = Arc<Mutex<Shot>>;

pub fn run(project: &Path, home: &Path, root: &Path) -> Result<()> {
    ensure!(stdin().is_terminal() && stdout().is_terminal(), "экрану нужен терминал; без него — bdvr status");
    let claude = Claude {
        account: claude::account_from_env(home),
        home: home.to_owned(),
        project: project.to_owned(),
        in_place: false,
    };
    let shot = Shared::default();
    watch_board(Arc::clone(&shot), Board::open(root, project)?, claude.clone());
    watch_world(Arc::clone(&shot), claude.clone());
    let board = Board::open(root, project)?;
    let mut app = App { project: project.to_owned(), board, claude, shot, ui: Ui::default() };
    ratatui::run(|terminal| app.run(terminal))
}

fn see(shot: &Shared) -> MutexGuard<'_, Shot> {
    shot.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Отмечает, прочиталось ли `what`, и отдаёт прочитанное.
fn heard<T>(shot: &Shared, what: &'static str, answer: Result<T>) -> Option<T> {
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

/// Задачи и сессии: каждый ответ ждут до нескольких секунд, поэтому отдельно от доски.
fn watch_world(shot: Shared, claude: Claude) {
    thread::spawn(move || {
        let (mut agents_at, mut tasks_at) = (None::<Instant>, None::<Instant>);
        let mut queue = None;
        loop {
            let moved = {
                let s = see(&shot);
                let moved = s.queue != queue;
                queue.clone_from(&s.queue);
                moved
            };
            let due = |at: Option<Instant>, every| moved || at.is_none_or(|t| t.elapsed() >= every);
            if due(agents_at, AGENTS_EVERY) {
                if let Some(agents) = heard(&shot, "claude", claude.agents()) {
                    see(&shot).agents = agents;
                }
                agents_at = Some(Instant::now());
            }
            if due(tasks_at, TASKS_EVERY) {
                if let Some(all) = heard(&shot, "bd", bd::list(&claude.project)) {
                    see(&shot).forest = Some(Forest::new(all));
                }
                tasks_at = Some(Instant::now());
            }
            thread::sleep(QUEUE_EVERY);
        }
    });
}

fn watch_board(shot: Shared, board: Board, claude: Claude) {
    thread::spawn(move || {
        let mut journals = HashMap::new();
        loop {
            let read = read_board(&shot, &board, &claude, &mut journals);
            heard(&shot, "доска", read);
            thread::sleep(BOARD_EVERY);
        }
    });
}

/// Читает доску и журналы. Медленное — без замка: экран не замирает.
fn read_board(
    shot: &Shared,
    board: &Board,
    claude: &Claude,
    journals: &mut HashMap<String, (String, Journal)>,
) -> Result<()> {
    let now = Timestamp::now();
    let today = now.to_zoned_datetime(TimeZone::system()).start_of_day()?.timestamp();
    let (queue, running) = (board.queue()?, board.running());
    let since = queue.as_ref().map_or(today, |q| q.started.min(today));
    let (events, runs, limits) = (board.events(None, EVENTS)?, board.runs(since)?, board.note(LIMITS)?);
    let sessions: Vec<String> = queue
        .iter()
        .flat_map(|q| {
            let jobs = q.jobs.iter().filter_map(|j| j.session.clone());
            jobs.chain(q.parked.iter().filter_map(|p| p.session.clone()))
        })
        .collect();
    journals.retain(|id, _| sessions.contains(id));
    for id in sessions {
        if !journals.contains_key(&id)
            && let Some(full) = claude.full_id(&id)
        {
            journals.insert(id.clone(), (full, Journal::default()));
        }
        if let Some((full, journal)) = journals.get_mut(&id) {
            journal.read(&claude.account_dir(), full);
        }
    }
    let seen = journals.iter().map(|(id, (_, j))| (id.clone(), j.clone())).collect();
    let mut s = see(shot);
    (s.now, s.today, s.queue, s.running) = (now, today, queue, running);
    (s.events, s.runs, s.limits, s.journals) = (events, runs, limits, seen);
    Ok(())
}

struct App {
    project: PathBuf,
    board: Board,
    claude: Claude,
    shot: Shared,
    ui: Ui,
}

impl App {
    fn run(&mut self, terminal: &mut DefaultTerminal) -> Result<()> {
        // Вставка приходит целиком, а не россыпью клавиш: «й» в ней не закроет экран.
        execute!(std::io::stdout(), EnableBracketedPaste)?;
        let ran = self.serve(terminal);
        execute!(std::io::stdout(), DisableBracketedPaste)?;
        ran
    }

    fn serve(&mut self, terminal: &mut DefaultTerminal) -> Result<()> {
        loop {
            terminal.draw(|f| screen::draw(f, &see(&self.shot), &mut self.ui))?;
            if !event::poll(FRAME)? {
                continue;
            }
            let key = match event::read()? {
                Event::Key(key) => key,
                Event::Paste(text) => {
                    self.ui.paste(&text);
                    continue;
                }
                _ => continue,
            };
            if key.kind != KeyEventKind::Press {
                continue;
            }
            let act = self.ui.press(key, &see(&self.shot));
            match act {
                None => {}
                Some(Action::Quit) => return Ok(()),
                Some(act) => {
                    let said = self.perform(act, terminal).unwrap_or_else(|e| format!("{e:#}"));
                    self.ui.flash = Some(said).filter(|s| !s.is_empty());
                }
            }
        }
    }

    /// Выполняет просьбу и отвечает, что вышло.
    fn perform(&self, act: Action, terminal: &mut DefaultTerminal) -> Result<String> {
        match act {
            Action::Quit => Ok(String::new()),
            Action::Answer { issue, text } => self.pass(&Demand::Answer { issue, text }, "ответ передан очереди"),
            Action::Retry { issue } => self.pass(&Demand::Retry { issue }, "передано очереди"),
            Action::Check { issue } => {
                self.pass(&Demand::Check { issue }, "очередь проверит работу как есть, сессию не будит")
            }
            Action::Pause => self.pass(&Demand::Pause, "новых задач очередь не возьмёт, начатые доведёт до конца"),
            Action::Resume if self.board.running() => {
                self.pass(&Demand::Resume { parallel: None }, "очередь идёт дальше")
            }
            Action::Resume => {
                let refused = start_in_background(&self.project, &self.board)?;
                Ok(refused.map_or_else(|| "очередь идёт в фоне".into(), |(_, said)| said))
            }
            Action::Drop { issue } => Ok(format!("{issue}: {}", drop_task(&self.board, &issue)?)),
            Action::Open { session } => self.open(&session, terminal),
        }
    }

    fn pass(&self, demand: &Demand, done: &str) -> Result<String> {
        self.board.demand(demand)?;
        Ok(if self.board.running() {
            done.into()
        } else {
            "записано; чтобы очередь это сделала — p".into()
        })
    }

    /// Отдаёт терминал самой сессии. Ctrl+Z возвращает сюда, а стрелка влево — в список агентов
    /// Claude Code; сессия в обоих случаях работает дальше.
    fn open(&self, session: &str, terminal: &mut DefaultTerminal) -> Result<String> {
        execute!(std::io::stdout(), DisableBracketedPaste)?;
        ratatui::restore();
        let status = self.claude.attach(session).status();
        *terminal = ratatui::init();
        execute!(std::io::stdout(), EnableBracketedPaste)?;
        let status = status.context("claude attach не запустился")?;
        Ok(if status.success() { String::new() } else { "claude attach закончился ошибкой".into() })
    }
}
