//! Экран вживую: снимок мира собирают отдельные потоки, этот рисует его и слушает клавиши.

use std::collections::{BTreeSet, HashMap};
use std::io::{IsTerminal, stdin, stdout};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail, ensure};
use bdvr::board::{Board, Demand};
use bdvr::claude::Claude;
use bdvr::digest;
use bdvr::forest::Forest;
use bdvr::found;
use bdvr::how;
use bdvr::journal::Journal;
use bdvr::pane::Pane;
use bdvr::prefs;
use bdvr::report;
use bdvr::screen::{self, Action, Shot, Tab, Ui};
use bdvr::settings::{self, Value};
use bdvr::store::Store;
use bdvr::tab;
use bdvr::tasks::{self, Door};
use bdvr::{accept, clip, config, proc, rules, summary, words, work};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{
    self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture, Event, KeyEventKind,
    KeyboardEnhancementFlags, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use ratatui::crossterm::execute;

use crate::app::commands::{drop_task, urgent_said};
use crate::app::queue::start_in_background;
use crate::app::{LIMITS, plain, queue_claude};

/// Как часто перерисовывать; клавиша будит сразу.
const FRAME: Duration = Duration::from_millis(500);
const BOARD_EVERY: Duration = Duration::from_secs(1);
const AGENTS_EVERY: Duration = Duration::from_secs(5);
const TASKS_EVERY: Duration = Duration::from_secs(15);
/// Как часто смотреть, не сдвинулась ли очередь: тогда задачи и сессии читаются сразу.
const QUEUE_EVERY: Duration = Duration::from_millis(500);
const EVENTS: u32 = 500;
/// Как часто спрашивать окошко сессии о новой картинке.
const ECHO: Duration = Duration::from_millis(15);
/// Имя задач в строке о том, что не прочиталось.
const TASKS: &str = "задачи";
const BACKUPS: &str = "копии задач";
const SORTING: &str = "разбор находок";

type Shared = Arc<Mutex<Shot>>;

/// `project` — основная папка; `launched` — откуда экран открыли: это может быть рабочая копия.
pub fn run(project: &Path, launched: &Path, home: &Path, root: &Path) -> Result<()> {
    ensure!(stdin().is_terminal() && stdout().is_terminal(), "экрану нужен терминал; без него — bdvr status");
    let claude = queue_claude(&Board::open(root, project)?, home, project);
    let shot = Shared::default();
    {
        let mut s = see(&shot);
        s.tabs = tab::command(env, None, project, "").is_some();
        s.draws_round = tab::draws_round(env);
        s.project = project.file_name().unwrap_or_default().to_string_lossy().into_owned();
    }
    watch_board(Arc::clone(&shot), Board::open(root, project)?, claude.clone());
    let tasks =
        Checked { board: Board::open(root, project)?, checks: accept::root(home), at: work::main_tree(project) };
    watch_world(Arc::clone(&shot), claude.clone(), tasks);
    let board = Board::open(root, project)?;
    let ui = Ui::at_launch(&mut see(&shot), home, project);
    let project = project.to_owned();
    let launched = launched.to_owned();
    let root = root.to_owned();
    let mut app = App { root, project, launched, board, claude, shot, ui, pane: None, captured: false };
    ratatui::run(|terminal| app.run(terminal))
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok()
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

/// Откуда списку брать цену задач и их проверки.
struct Checked {
    board: Board,
    checks: std::path::PathBuf,
    /// Основная папка проекта: проверки хранятся по ней.
    at: PathBuf,
}

/// Задачи и сессии: каждый ответ ждут до нескольких секунд, поэтому отдельно от доски.
fn watch_world(shot: Shared, mut claude: Claude, tasks: Checked) {
    thread::spawn(move || {
        let (mut agents_at, mut tasks_at) = (None::<Instant>, None::<Instant>);
        let mut queue = None;
        let (home, project) = (claude.home.clone(), claude.project.clone());
        loop {
            // Каждый раз заново: очередь могла начаться или кончиться, а настройка — смениться.
            let door = || Door::of(&home, &project);
            // Комментарии — только у задачи, которую смотрят в списке, и сразу, как её выбрали.
            let looking = see(&shot).looking.clone();
            let have = see(&shot).comments.as_ref().map(|(id, _)| id.clone());
            if let Some(id) = looking.filter(|id| have.as_ref() != Some(id) || tasks_at.is_none()) {
                let said = heard(&shot, TASKS, door().and_then(|d| d.comments(&id))).unwrap_or_default();
                see(&shot).comments = Some((id, said.iter().map(|c| plain(c)).collect()));
            }
            let moved = {
                let s = see(&shot);
                let moved = s.queue != queue;
                queue.clone_from(&s.queue);
                moved
            };
            let due = |at: Option<Instant>, every| moved || at.is_none_or(|t| t.elapsed() >= every);
            // Новую очередь могли начать на другом аккаунте, пока экран открыт.
            if moved {
                claude = queue_claude(&tasks.board, &claude.home, &claude.project);
            }
            if due(agents_at, AGENTS_EVERY) {
                if let Some(agents) = heard(&shot, "claude", claude.agents()) {
                    see(&shot).agents = agents;
                }
                agents_at = Some(Instant::now());
            }
            if due(tasks_at, TASKS_EVERY) {
                if let Some(all) = heard(&shot, TASKS, door().and_then(|d| d.list())) {
                    see(&shot).forest = Some(Forest::new(all));
                }
                let checks = accept::counts(&tasks.checks, &tasks.at);
                let failed = Store::backup_trouble(&home.join(".config/bdvr"), &project);
                let mut s = see(&shot);
                match failed {
                    Some(why) => s.troubles.insert(BACKUPS, plain(&words::backup_failed(&why))),
                    None => s.troubles.remove(BACKUPS),
                };
                s.checks = checks;
                // Комментарии могли прибавиться: перечитать их со следующим кругом.
                s.comments = None;
                drop(s);
                tasks_at = Some(Instant::now());
            }
            thread::sleep(QUEUE_EVERY);
        }
    });
}

fn watch_board(shot: Shared, board: Board, claude: Claude) {
    thread::spawn(move || {
        let mut journals = HashMap::new();
        let mut counted = None::<Instant>;
        // Поднятые, что с подъёма закрывали: счёт с beads — запуск `bd`, поэтому не каждый раз.
        let mut reclosed = BTreeSet::new();
        loop {
            let claude = queue_claude(&board, &claude.home, &claude.project);
            let read = read_board(&shot, &board, &claude, &mut journals, &reclosed);
            heard(&shot, "доска", read);
            // Перебирает всю историю доски: чаще, чем задачи, незачем.
            if counted.is_none_or(|at| at.elapsed() >= TASKS_EVERY) {
                if let Some(typical) = heard(&shot, "доска", summary::typical(&board)) {
                    see(&shot).typical = typical;
                }
                let gone = Door::of(&claude.home, &claude.project)
                    .and_then(|door| door.reclosed(&board, board.raised()?.keys()));
                if let Some(gone) = heard(&shot, "доска", gone) {
                    reclosed = gone;
                }
                counted = Some(Instant::now());
            }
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
    let delays = if running { board.delays()? } else { Vec::new() };
    let (stood, beat) = (board.stood()?, board.seen()?);
    let (files, skipped) = config::layers(&claude.home, &claude.project);
    let settled = bdvr::how::How::new(bdvr::settings::Layer::flags([]), files.clone());
    let since = queue.as_ref().map_or(today, |q| q.started.min(today));
    let (events, runs, limits) = (board.events(None, EVENTS)?, board.runs(since)?, board.note(LIMITS)?);
    let sleeps = board.note(bdvr::spans::SLEEPS)?.unwrap_or_default();
    let pauses = board.note(bdvr::spans::PAUSES)?.unwrap_or_default();
    let past = digest::past(board);
    // Замок до черновика: отпустивший его черновик уже записал.
    let sorting = found::sorting(board);
    let (notes, draft) = (board.found()?, found::draft(board)?);
    let ids = queue.iter().flat_map(|q| q.jobs.iter().map(|j| &j.issue).chain(q.parked.iter().map(|p| &p.issue)));
    let ids = ids.chain(queue.iter().flat_map(|q| &q.done));
    let (mut reports, mut marks) = (HashMap::new(), HashMap::new());
    for id in ids {
        if let Some(kept) = board.note(&bdvr::spans::note(id))? {
            marks.insert(id.clone(), kept);
        }
        if let Some(report) = board.note(&report::note(id))? {
            reports.insert(id.clone(), report);
        }
    }
    let seen = claude.journals(queue.as_ref(), journals);
    let mut s = see(shot);
    (s.now, s.today, s.queue, s.running, s.how) = (now, today, queue, running, how);
    (s.outdated, s.delays, s.stood, s.seen) = (outdated, delays, stood, beat);
    s.raised = raised;
    (s.events, s.runs, s.limits, s.journals) = (events, runs, limits, seen);
    (s.reports, s.settled, s.marks) = (reports, settled, marks);
    (s.sleeps, s.pauses, s.past) = (sleeps, pauses, past);
    (s.files, s.skipped) = (files, skipped);
    (s.found, s.notes, s.draft) = (notes.len(), notes, draft);
    s.sorting = sorting || s.sent;
    Ok(())
}

struct App {
    root: PathBuf,
    project: PathBuf,
    launched: PathBuf,
    board: Board,
    claude: Claude,
    shot: Shared,
    ui: Ui,
    /// Терминал окошка и чья в нём сессия.
    pane: Option<(String, Pane)>,
    /// Просили ли у внешнего терминала мышь и различимые клавиши.
    captured: bool,
}

impl App {
    fn run(&mut self, terminal: &mut DefaultTerminal) -> Result<()> {
        // Вставка приходит целиком, а не россыпью клавиш: «й» в ней не закроет экран.
        execute!(std::io::stdout(), EnableBracketedPaste)?;
        let ran = self.serve(terminal);
        self.capture(false);
        execute!(std::io::stdout(), DisableBracketedPaste)?;
        ran
    }

    fn serve(&mut self, terminal: &mut DefaultTerminal) -> Result<()> {
        loop {
            self.look();
            self.keep_pane();
            self.draw(terminal)?;
            self.capture(self.ui.typing());
            if !self.wait()? {
                continue;
            }
            loop {
                if !self.take(event::read()?, terminal)? {
                    return Ok(());
                }
                // Мышь шлёт события пачками: агенту они уходят все, а рисуется после.
                if !(self.ui.typing() && event::poll(Duration::ZERO)?) {
                    break;
                }
            }
        }
    }

    fn draw(&mut self, terminal: &mut DefaultTerminal) -> Result<()> {
        let mut resized = Ok(());
        terminal.draw(|f| {
            screen::draw(f, &see(&self.shot), &mut self.ui);
            let (Some(a), Some((_, pane))) = (&self.ui.attached, &self.pane) else { return };
            if a.area.is_empty() {
                return;
            }
            resized = pane.resize(a.area.height, a.area.width);
            if let Some(cursor) = pane.draw(a.area, f.buffer_mut()).filter(|_| a.typing) {
                f.set_cursor_position(cursor);
            }
        })?;
        resized
    }

    /// Ждёт события; `false` — пора перерисовать без него.
    fn wait(&mut self) -> Result<bool> {
        let until = Instant::now() + FRAME;
        loop {
            let step = if self.pane.is_some() { ECHO } else { FRAME };
            if event::poll(step)? {
                return Ok(true);
            }
            let news = self.pane.as_mut().is_some_and(|(_, p)| p.fresh() || p.ended().is_some());
            if news || Instant::now() >= until {
                return Ok(false);
            }
        }
    }

    /// Закрывает окошко, которого на экране больше нет, и то, чья команда закончилась. Агента это не трогает:
    /// его сессию держит Claude Code.
    fn keep_pane(&mut self) {
        let wanted = self.ui.attached.as_ref().map(|a| &a.session);
        if self.pane.as_ref().is_some_and(|(session, _)| Some(session) != wanted) {
            self.pane = None;
        }
        let Some((session, pane)) = self.pane.as_mut() else { return };
        if let Some(code) = pane.ended() {
            let why = words::session_over(session, code, pane.last_line().as_deref());
            self.pane = None;
            self.ui.closed(why);
        }
    }

    /// Мышь и различимые Shift+Enter нужны только агенту: списку они помешали бы выделять текст.
    fn capture(&mut self, on: bool) {
        if on == self.captured {
            return;
        }
        self.captured = on;
        let keys = KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES;
        // Терминал, который этого не умеет, просьбу пропускает.
        let _ = if on {
            execute!(std::io::stdout(), EnableMouseCapture, PushKeyboardEnhancementFlags(keys))
        } else {
            execute!(std::io::stdout(), PopKeyboardEnhancementFlags, DisableMouseCapture)
        };
    }

    /// Разбирает одно событие; `false` — выход.
    fn take(&mut self, event: Event, terminal: &mut DefaultTerminal) -> Result<bool> {
        let pane = self.pane.as_ref().map(|(_, pane)| pane).filter(|_| self.ui.typing());
        let key = match event {
            Event::Key(key) => key,
            Event::Paste(text) => {
                match pane {
                    Some(pane) => pane.paste(&text),
                    None => self.ui.paste(&text),
                }
                return Ok(true);
            }
            Event::Mouse(mouse) => {
                if let (Some(pane), Some(a)) = (pane, &self.ui.attached) {
                    pane.mouse(mouse, a.area);
                }
                return Ok(true);
            }
            _ => return Ok(true),
        };
        if key.kind != KeyEventKind::Press {
            return Ok(true);
        }
        let act = self.ui.press(key, &see(&self.shot));
        match act {
            None => {}
            Some(Action::Quit) => return Ok(false),
            Some(Action::Type { key }) => {
                if let Some((_, pane)) = &self.pane {
                    pane.key(key);
                }
            }
            Some(act) => {
                // Сделанное с отмеченными снимает отметки; после отказа они на месте.
                let on_marked = matches!(act, Action::RunMarked { .. } | Action::Group { .. });
                // Запомненный вид говорит только об отказе: прежнее сообщение остаётся.
                let quiet = matches!(act, Action::View { .. });
                let viewed = matches!(act, Action::Set { key: "ui.view", .. });
                let jotted = matches!(act, Action::Found { .. });
                let done = self.perform(act, terminal);
                if viewed && done.is_ok() {
                    self.ui.view.by = Ui::opened(&see(&self.shot)).view.by;
                }
                if jotted && done.is_ok() {
                    self.ui.saved();
                }
                if on_marked && done.is_ok() {
                    self.ui.marked.clear();
                }
                let said = done.unwrap_or_else(|e| format!("{e:#}"));
                if !(quiet && said.is_empty()) {
                    self.ui.flash = Some(said).filter(|s| !s.is_empty());
                }
            }
        }
        Ok(true)
    }

    /// Выполняет просьбу и отвечает, что вышло.
    fn perform(&mut self, act: Action, terminal: &mut DefaultTerminal) -> Result<String> {
        let queued = match act {
            Action::Resume => Some("bdvr resume"),
            Action::Run { .. } | Action::UndeferRun { .. } | Action::RunGroup { .. } | Action::RunMarked { .. } => {
                Some("bdvr run")
            }
            _ => None,
        };
        // Как сами команды: из рабочей копии очередь не начинают и не продолжают.
        if let Some(command) = queued.filter(|_| self.launched != self.project) {
            bail!(words::run_from_copy(&words::at_project(command, &self.project)));
        }
        match act {
            // Выход и ввод агенту разбирает `take`.
            Action::Quit | Action::Type { .. } => Ok(String::new()),
            Action::Answer { issue, text } => self.pass(&Demand::Answer { issue, text }, "ответ передан очереди"),
            Action::Retry { issue } => self.pass(&Demand::Retry { issue }, "передано очереди"),
            Action::Check { issue } => {
                self.pass(&Demand::Check { issue }, "очередь проверит работу как есть, сессию не будит")
            }
            Action::Pause => self.pass(&Demand::Pause, "новых задач очередь не возьмёт, начатые доведёт до конца"),
            Action::Resume if self.board.running() => {
                // Как `bdvr resume`: новые `queue.parallel`, `queue.ask` и `queue.week_limit` доходят и отсюда.
                let (revised, _) = how::reload(&self.board, &self.claude.home, &self.claude.project, None)?;
                let how = revised.map(|(how, _)| how);
                let week_limit = how.as_ref().map(|h| h.week_limit);
                let patience = how.as_ref().map(|h| h.patience);
                let accept = how.as_ref().is_some_and(|h| h.accepts());
                let (parallel, ask) = (how.as_ref().map(|h| h.parallel), how.map(|h| h.ask));
                let demand =
                    Demand::Resume { parallel, ask, week_limit, patience, budget: None, day_budget: None, accept };
                self.pass(&demand, "очередь идёт дальше")
            }
            Action::Resume => {
                let refused = start_in_background(&self.project, &self.board)?;
                Ok(refused.map_or_else(|| "очередь идёт в фоне".into(), |(_, said)| said))
            }
            Action::Drop { issue } => {
                let claude = queue_claude(&self.board, &self.claude.home, &self.claude.project);
                Ok(format!("{issue}: {}", drop_task(&self.board, &claude, &issue)?))
            }
            Action::Defer { issue } => {
                self.tasks()?.defer(&issue)?;
                self.reread();
                Ok(words::deferred(&issue, false))
            }
            Action::Undefer { issue } => {
                self.tasks()?.undefer(&issue)?;
                self.reread();
                Ok(words::deferred(&issue, true))
            }
            Action::UndeferRun { issue } => {
                self.tasks()?.undefer(&issue)?;
                self.reread();
                Ok(words::back_started(&issue, &self.start("--epic", &issue)?))
            }
            Action::Close { issue } => {
                self.tasks()?.close_own(&issue)?;
                self.reread();
                Ok(words::closed_by_you(&issue))
            }
            Action::Picture => {
                self.ui.add_shot(found::image(clip::picture("osascript")?)?);
                Ok(String::new())
            }
            Action::Found { text, shots } => {
                self.jot(&text, &shots)?;
                Ok(String::new())
            }
            Action::Fix { text, shots } => self.fix(&text, &shots),
            Action::Sort => self.sort(),
            Action::Draft { number, entry } => {
                let mut draft = found::draft(&self.board)?;
                let old = number.checked_sub(1).and_then(|i| draft.get_mut(i));
                let Some(old) = old.filter(|old| old.findings == entry.findings && old.taken.is_none()) else {
                    bail!(words::DRAFT_CHANGED);
                };
                *old = entry;
                found::keep_draft(&self.board, &draft)?;
                see(&self.shot).draft = draft;
                Ok(String::new())
            }
            Action::Take { numbers } => self.take_draft(&numbers),
            Action::Copy { issue } => {
                clip::copy(std::process::Command::new("pbcopy"), &issue, &mut stdout())?;
                Ok(words::copied(&issue))
            }
            Action::CopyCommand { session } => {
                let account = self.account_of(&session);
                let line = tab::line(account.as_deref(), &self.project, &session);
                clip::copy(std::process::Command::new("pbcopy"), &line, &mut stdout())?;
                Ok(words::command_copied(&session))
            }
            Action::Open { session } if see(&self.shot).opens_tab() => self.open_tab(&session),
            Action::Open { session } if see(&self.shot).opens_inside() => self.open_inside(session, terminal),
            Action::Open { session } => self.open(&session, terminal),
            Action::Run { epic } => self.start("--epic", &epic),
            Action::RunGroup { group } => self.start("--group", &group),
            Action::RunMarked { issues } => {
                // После `--` ID не прочитается как флаг.
                let mut args: Vec<String> = ["run", "--ask", "--detach", "--"].map(str::to_owned).to_vec();
                args.extend(issues);
                self.bdvr(&args)
            }
            Action::Group { name, issues } => {
                let count = issues.len();
                let mut args: Vec<String> = ["group", "add", "--"].map(str::to_owned).to_vec();
                args.push(name.clone());
                args.extend(issues);
                self.bdvr(&args).map(|_| words::grouped(&name, count))
            }
            Action::Set { key, value, shared } => self.set(key, value, shared),
            Action::View { by } => {
                self.set("ui.view", Some(Value::Text(by.name().into())), false)?;
                Ok(String::new())
            }
        }
    }

    /// Записывает находку и отдаёт её номер. Ветка и коммит — той папки, где человек проверяет.
    fn jot(&self, text: &str, shots: &[found::Image]) -> Result<Option<u64>> {
        let id = found::add(&self.board, &self.launched, text, shots, Path::new("sips"), Timestamp::now())?;
        self.reread_found()?;
        Ok(id)
    }

    fn reread_found(&self) -> Result<()> {
        let (notes, draft) = (self.board.found()?, found::draft(&self.board)?);
        let mut s = see(&self.shot);
        (s.found, s.notes, s.draft) = (notes.len(), notes, draft);
        Ok(())
    }

    /// Находка сразу срочным багом. Поле очищается, как только она записана: повтор завёл бы вторую.
    fn fix(&mut self, text: &str, shots: &[found::Image]) -> Result<String> {
        let Some(number) = self.jot(text, shots)? else { bail!(words::FOUND_EMPTY) };
        self.ui.saved();
        let tasks = self.tasks()?.at(&work::main_tree(&self.project));
        let id = found::fix(&self.board, &tasks, &self.launched, number)?;
        self.reread_found()?;
        self.reread();
        if self.board.queue()?.is_none() {
            let said =
                self.run_found(&["--epic", &id]).unwrap_or_else(|e| words::not_started("записан", &e.to_string()));
            return Ok(words::fixed_started(&id, &said));
        }
        urgent_said(&self.board, &Forest::new(tasks.list()?), &id, false)
    }

    /// Очередь на том, что пришло из находок; из рабочей копии, как и сама команда, не начинается.
    fn run_found(&self, target: &[&str]) -> Result<String> {
        let mut args: Vec<String> = ["run"].iter().chain(target).map(|a| (*a).to_owned()).collect();
        args.extend(["--ask".into(), "--detach".into()]);
        ensure!(
            self.launched == self.project,
            words::run_from_copy(&words::at_project(&format!("bdvr {}", args.join(" ")), &self.project))
        );
        self.bdvr(&args)
    }

    fn take_draft(&self, numbers: &[usize]) -> Result<String> {
        let tasks = self.tasks()?.at(&work::main_tree(&self.project));
        let taken = found::take(&self.board, &tasks, Some(numbers), &|_| {});
        self.reread_found()?;
        // Заведённое до сбоя тоже идёт в группу: второй раз его уже не возьмут.
        let draft = see(&self.shot).draft.clone();
        let mut ids: Vec<String> = Vec::new();
        for id in numbers.iter().filter_map(|n| draft.get(n.checked_sub(1)?)?.taken.clone()) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        if !ids.is_empty() {
            let mut args: Vec<String> = ["group", "add", "--", words::FOUND_GROUP].map(str::to_owned).to_vec();
            args.extend(ids.clone());
            self.bdvr(&args)?;
        }
        self.reread();
        taken?;
        if ids.is_empty() {
            return Ok(words::NOTHING_TO_TAKE.into());
        }
        if let Some(queue) = self.board.queue()? {
            return Ok(words::taken_beside(&ids, &queue.target));
        }
        let branch = {
            let s = see(&self.shot);
            let how = &s.settled;
            let named = || how.branch.clone().unwrap_or_else(|| rules::integration_branch(words::FOUND_GROUP));
            (!how.land_groups && !how.no_branch).then(named)
        };
        let count = ids.len();
        Ok(match self.run_found(&["--group", words::FOUND_GROUP]) {
            Ok(_) => words::taken_started(count, branch.as_deref()),
            Err(e) => words::not_started(&format!("в группе found задач: {count}"), &e.to_string()),
        })
    }

    /// Разбор — отдельной командой в своей группе: экран не ждёт, а выход из него оплаченное не обрывает.
    fn sort(&self) -> Result<String> {
        // Снимок экрана мог ещё не увидеть чужой разбор.
        if found::sorting(&self.board) {
            see(&self.shot).sorting = true;
            return Ok(words::SORTING.into());
        }
        let child = std::process::Command::new(std::env::current_exe()?)
            .arg("-C")
            .arg(&self.project)
            .args(["found", "--sort"])
            .stdin(Stdio::null())
            // Не в трубу: после выхода из экрана печать в неё убила бы разбор до записи черновика.
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .process_group(0)
            .spawn()
            .context("команда не запустилась")?;
        let board = Board::open(&self.root, &self.project)?;
        let shot = Arc::clone(&self.shot);
        {
            let mut s = see(&shot);
            (s.sorting, s.sent) = (true, true);
            s.troubles.remove(SORTING);
        }
        thread::spawn(move || {
            let failed = match child.wait_with_output() {
                Ok(out) if out.status.success() => None,
                Ok(out) => {
                    let said = String::from_utf8_lossy(&out.stderr);
                    Some(said.lines().rfind(|l| !l.trim().is_empty()).map_or_else(|| "не вышел".into(), plain))
                }
                Err(e) => Some(e.to_string()),
            };
            // Черновик до снятия отметки: иначе верх на миг снова звал бы разбирать.
            let draft = found::draft(&board);
            let mut s = see(&shot);
            if let Ok(draft) = draft {
                s.draft = draft;
            }
            if let Some(why) = failed {
                s.troubles.insert(SORTING, format!("{SORTING}: {why}"));
            }
            (s.sorting, s.sent) = (false, false);
        });
        Ok(String::new())
    }

    /// Пишет настройку, как `bdvr config set`, и сразу перечитывает файлы: экран не ждёт доску.
    fn set(&self, key: &str, value: Option<Value>, shared: bool) -> Result<String> {
        let entry = settings::find(key).map_err(|why| anyhow!(why))?;
        let home = &self.claude.home;
        if key == tasks::KEY
            && let Some(why) = tasks::locked(home, &self.project)?
        {
            bail!(why);
        }
        let path = if shared { config::project(&self.project)? } else { config::person(home) };
        config::save(&path, entry, value.clone(), !shared)?;
        if key == tasks::KEY {
            tasks::speak(tasks::Door::of(home, &self.project)?.kind());
            bdvr::setup::prime(&self.project)?;
        }
        let (files, skipped) = config::layers(home, &self.project);
        let said = prefs::saved(entry, value.as_ref(), shared, &files);
        let mut s = see(&self.shot);
        (s.files, s.skipped) = (files, skipped);
        Ok(said)
    }

    /// Хранилище на этот миг: очередь и настройка меняются, пока экран открыт.
    fn tasks(&self) -> Result<Door> {
        Door::of(&self.claude.home, &self.project)
    }

    /// Сразу перечитывает задачи, чтобы изменённая не стояла в списке по-старому. Не вышло —
    /// их прочитает поток задач: само изменение уже сделано.
    fn reread(&self) {
        if let Some(all) = heard(&self.shot, TASKS, self.tasks().and_then(|d| d.list())) {
            see(&self.shot).forest = Some(Forest::new(all));
        }
    }

    /// Сообщает потоку задач, чьи комментарии нужны.
    fn look(&self) {
        let mut s = see(&self.shot);
        let picked = (self.ui.tab == Tab::Tasks).then(|| self.ui.looking(&s)).flatten();
        s.looking = picked;
    }

    /// Та же очередь, что `bdvr run --epic <id>` (или `--group <имя>`) `--ask --detach`.
    fn start(&self, flag: &str, target: &str) -> Result<String> {
        let args = ["run", flag, target, "--ask", "--detach"].map(str::to_owned);
        Ok(self.bdvr(&args).unwrap_or_else(|e| e.to_string()))
    }

    /// Команда этой же программы; от её слов остаётся последняя строка, у отказа — в ошибке.
    fn bdvr(&self, args: &[String]) -> Result<String> {
        let out = std::process::Command::new(std::env::current_exe()?)
            .arg("-C")
            .arg(&self.project)
            .args(args)
            .stdin(std::process::Stdio::null())
            .output()
            .context("команда не запустилась")?;
        let said = String::from_utf8_lossy(if out.status.success() { &out.stdout } else { &out.stderr }).into_owned();
        let last = said.lines().rfind(|l| !l.trim().is_empty()).map(plain);
        ensure!(out.status.success(), last.unwrap_or_else(|| "команда не вышла".into()));
        Ok(last.unwrap_or_else(|| "очередь идёт в фоне".into()))
    }

    fn pass(&self, demand: &Demand, done: &str) -> Result<String> {
        self.board.demand(demand)?;
        Ok(if self.board.running() {
            done.into()
        } else {
            format!("записано; чтобы очередь это сделала — {}", see(&self.shot).key("pause"))
        })
    }

    /// Аккаунт, на котором идёт сессия: у прежней очереди он мог быть другим.
    fn account_of(&self, session: &str) -> Option<PathBuf> {
        queue_claude(&self.board, &self.claude.home, &self.claude.project).of(session).account
    }

    /// Открывает сессию новой вкладкой: экран остаётся в своей.
    fn open_tab(&self, session: &str) -> Result<String> {
        let cmd = tab::command(env, self.account_of(session).as_deref(), &self.project, session)
            .context("терминал не умеет вкладки")?;
        proc::run(&cmd).context("вкладка не открылась")?;
        Ok(format!("сессия {session} открыта новой вкладкой"))
    }

    /// Открывает сессию окошком: сперва рисует экран, чтобы узнать его размер.
    fn open_inside(&mut self, session: String, terminal: &mut DefaultTerminal) -> Result<String> {
        self.pane = None;
        self.draw(terminal)?;
        let area = self.ui.attached.as_ref().map(|a| a.area).unwrap_or_default();
        let claude = queue_claude(&self.board, &self.claude.home, &self.claude.project);
        match Pane::open(&claude.attached(&session), area.height, area.width) {
            Ok(pane) => {
                self.pane = Some((session, pane));
                Ok(String::new())
            }
            Err(e) => {
                self.ui.attached = None;
                Err(e.context("сессия не открылась"))
            }
        }
    }

    /// Отдаёт терминал самой сессии. Ctrl+Z возвращает сюда, а стрелка влево — в список агентов
    /// Claude Code; сессия в обоих случаях работает дальше.
    fn open(&self, session: &str, terminal: &mut DefaultTerminal) -> Result<String> {
        execute!(std::io::stdout(), DisableBracketedPaste)?;
        ratatui::restore();
        let claude = queue_claude(&self.board, &self.claude.home, &self.claude.project);
        let status = claude.attach(session).status();
        *terminal = ratatui::init();
        execute!(std::io::stdout(), EnableBracketedPaste)?;
        let status = status.context("claude attach не запустился")?;
        Ok(if status.success() { String::new() } else { "claude attach закончился ошибкой".into() })
    }
}
