//! Команды `bdvr` — первый клиент ядра.

use std::fs::{self, OpenOptions};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{self, ExitCode, Stdio};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use bdvr::board::{Board, Demand, Total};
use bdvr::claude::{self, Agent, Claude};
use bdvr::driver::{self, Options, Outcome, World};
use bdvr::engine::{Engine, Pause, Queue};
use bdvr::forest::{Forest, Target};
use bdvr::journal::Journal;
use bdvr::model::Issue;
use bdvr::proc::{self, Cmd};
use bdvr::{bd, machine, rules};
use clap::{Args, Parser, Subcommand};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

/// Код выхода очереди, которая ждёт человека.
const WAITS: u8 = 3;

/// Запись доски: как вести очередь.
const HOW: &str = "how";

/// Сколько событий показывает `bdvr log`.
const LOG: u32 = 50;

/// Ведёт задачи beads одну за другой: каждую — в новой фоновой сессии Claude Code.
#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// Папка проекта; по умолчанию — текущая
    #[arg(short = 'C', long, global = true, value_name = "ПАПКА")]
    project: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Показать задачи по порядку выполнения
    Next(TargetArgs),
    /// Начать очередь и вести её, пока она не закончится или не позовёт человека
    Run {
        #[command(flatten)]
        target: TargetArgs,
        #[command(flatten)]
        how: How,
        /// Только показать команду первой сессии, ничего не запуская
        #[arg(long)]
        dry_run: bool,
        /// Вести очередь в фоне: терминал можно закрыть
        #[arg(short, long, conflicts_with = "dry_run")]
        detach: bool,
    },
    /// Продолжить очередь, которая встала, — с теми же настройками
    Resume {
        /// Сколько задач делать сразу
        #[arg(long, value_parser = clap::value_parser!(u8).range(1..=3))]
        parallel: Option<u8>,
        /// Вести очередь в фоне: терминал можно закрыть
        #[arg(short, long)]
        detach: bool,
    },
    /// Попросить очередь встать; сессии продолжат работать
    Pause,
    /// Показать очередь
    Status {
        #[arg(long)]
        json: bool,
    },
    /// Показать события очереди или одной задачи
    Log { issue: Option<String> },
    /// Показать, чего стоила каждая задача
    Spend,
    /// Убрать задачу из очереди или вернуть убранную
    Drop { issue: String },
    /// Забыть очередь; сессии продолжат работать
    Stop,
}

#[derive(Args)]
#[group(required = true, multiple = false)]
struct TargetArgs {
    /// Задачи эпика
    #[arg(long, value_name = "ID")]
    epic: Option<String>,
    /// Задачи группы (метка group:ИМЯ)
    #[arg(long, value_name = "ИМЯ")]
    group: Option<String>,
    /// Все задачи проекта
    #[arg(long)]
    all: bool,
}

#[derive(Args, Serialize, Deserialize)]
struct How {
    /// Сколько задач делать сразу
    #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u8).range(1..=3))]
    parallel: u8,
    /// Спрашивать перед каждой следующей задачей
    #[arg(long)]
    ask: bool,
    /// Команда сессии; {id} — задача
    #[arg(long, default_value = "/bdv-implement {id}")]
    prompt: String,
    /// Модель сессий; по умолчанию — модель аккаунта
    #[arg(long)]
    model: Option<String>,
    /// Общая ветка готовых задач; по умолчанию — ИМЯ-integration
    #[arg(long, conflicts_with = "no_branch")]
    branch: Option<String>,
    /// Без общей ветки: по одной задаче, прямо в папке проекта
    #[arg(long)]
    no_branch: bool,
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("bdvr: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode> {
    let project = match cli.project {
        Some(p) => p.canonicalize().with_context(|| format!("нет папки {}", p.display()))?,
        None => std::env::current_dir()?,
    };
    let home = std::env::home_dir().context("нет домашней папки")?;
    let root = home.join(".config/bdvr");
    match cli.command {
        Command::Next(target) => {
            let forest = Forest::new(bd::list(&project)?);
            show_next(&forest, &target.resolve(&forest)?)?;
        }
        Command::Run { target, how, dry_run, detach } => {
            let forest = Forest::new(bd::list(&project)?);
            let target = target.resolve(&forest)?;
            let world = Real::new(&project, &home, Board::open(&root, &project)?, &how, &target)?;
            if dry_run {
                return world.show_first(&forest, &target);
            }
            let lock = world.board.lock()?;
            ensure!(world.board.queue()?.is_none(), "очередь уже есть: bdvr resume продолжит её, bdvr stop забудет");
            refuse_beside_bdv(&project)?;
            world.board.put(HOW, &how)?;
            let queue = Queue::new(target, Timestamp::now());
            if detach {
                world.board.save(&queue)?;
                drop(lock);
                return in_background(&project, &world.board);
            }
            return drive(Engine::new(queue), world, &how);
        }
        Command::Resume { parallel, detach } => {
            let board = Board::open(&root, &project)?;
            let lock = board.lock()?;
            let queue = board.queue()?.context("очереди нет: начните её командой bdvr run")?;
            let mut how: How = board.note(HOW)?.context("неизвестно, как вести очередь: bdvr stop, затем bdvr run")?;
            how.parallel = parallel.unwrap_or(how.parallel);
            refuse_beside_bdv(&project)?;
            board.put(HOW, &how)?;
            if detach {
                drop(lock);
                return in_background(&project, &board);
            }
            // Пауза, которую просили до остановки, уже не нужна.
            for (id, _) in board.demands()?.iter().filter(|(_, d)| *d == Demand::Pause) {
                board.settle(*id)?;
            }
            let world = Real::new(&project, &home, board, &how, &queue.target)?;
            let mut engine = Engine::new(queue);
            engine.resume();
            return drive(engine, world, &how);
        }
        Command::Pause => {
            let board = Board::open(&root, &project)?;
            ensure!(board.running(), "очередь и так стоит");
            board.demand(&Demand::Pause)?;
            println!("очередь встанет через пару секунд; сессии продолжат работать");
        }
        Command::Status { json } => {
            let board = Board::open(&root, &project)?;
            match board.queue()? {
                Some(q) if json => println!("{}", serde_json::to_string_pretty(&q)?),
                Some(q) => show_queue(&q, board.running()),
                None if json => println!("null"),
                None => println!("очереди нет"),
            }
        }
        Command::Log { issue } => {
            let id = issue.map(|i| find(&project, &i)).transpose()?;
            show_log(&Board::open(&root, &project)?, id.as_deref())?;
        }
        Command::Spend => {
            let board = Board::open(&root, &project)?;
            let account = claude::account_from_env(&home);
            show_spend(&board, &Claude { account, home, project, model: None, in_place: false })?;
        }
        Command::Drop { issue } => {
            let board = Board::open(&root, &project)?;
            let id = find(&project, &issue)?;
            if board.running() {
                board.demand(&Demand::Drop { issue: id.clone() })?;
                println!("{id}: передано очереди");
                return Ok(ExitCode::SUCCESS);
            }
            let _lock = board.lock()?;
            let mut engine = Engine::new(board.queue()?.context("очереди нет")?);
            ensure!(engine.toggle_drop(&id), "{id} сейчас делает агент");
            board.save(engine.queue())?;
            let gone = engine.queue().dropped.contains(&id);
            println!("{id}: {}", if gone { "убрана из очереди" } else { "снова в очереди" });
        }
        Command::Stop => {
            let board = Board::open(&root, &project)?;
            let _lock = board.lock().context("сначала остановите её: bdvr pause")?;
            board.clear()?;
            println!("очередь забыта");
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// Задача по её номеру, можно коротко.
fn find(project: &Path, issue: &str) -> Result<String> {
    let forest = Forest::new(bd::list(project)?);
    Ok(forest.resolve(issue).with_context(|| format!("нет задачи {issue}"))?.to_owned())
}

/// Запускает `bdvr resume` отдельно от терминала и ждёт, пока он возьмёт очередь.
fn in_background(project: &Path, board: &Board) -> Result<ExitCode> {
    let log = OpenOptions::new().create(true).append(true).open(board.log())?;
    let mut child = process::Command::new(std::env::current_exe()?)
        .arg("-C")
        .arg(project)
        .arg("resume")
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        // Своя группа: Ctrl+C в этом терминале очередь не тронет.
        .process_group(0)
        .spawn()
        .context("очередь не запустилась")?;
    // Замок виден и у процесса, который сейчас откажется: смотрим, остался ли он жив.
    for _ in 0..20 {
        thread::sleep(Duration::from_millis(100));
        if let Some(end) = child.try_wait()? {
            let said = fs::read_to_string(board.log()).unwrap_or_default();
            println!("{}", said.lines().last().unwrap_or("очередь ничего не сказала"));
            return Ok(ExitCode::from(end.code().and_then(|c| u8::try_from(c).ok()).unwrap_or(1)));
        }
    }
    println!("очередь идёт в фоне. Что происходит: bdvr log, остановить: bdvr pause");
    Ok(ExitCode::SUCCESS)
}

fn drive(mut engine: Engine, mut world: Real, how: &How) -> Result<ExitCode> {
    world.save(engine.queue())?;
    let opt = Options { parallel: how.parallel.into(), ask: how.ask, alone: how.no_branch };
    let outcome = match driver::run(&mut engine, &mut world, opt) {
        Ok(o) => o,
        Err(e) => {
            // Из фона об этом узнают только с доски.
            world.board.tell(Timestamp::now(), None, &format!("очередь упала: {e:#}"))?;
            return Err(e);
        }
    };
    show_queue(engine.queue(), true);
    Ok(match outcome {
        Outcome::Finished => {
            world.say(None, "всё сделано");
            world.board.clear()?;
            ExitCode::SUCCESS
        }
        Outcome::Paused => {
            if let Some(why) = &engine.queue().pause {
                world.board.tell(Timestamp::now(), None, &format!("очередь встала: {}", explain(why)))?;
            }
            ExitCode::from(WAITS)
        }
    })
}

/// Две программы не ведут один проект: они запустили бы одну задачу дважды.
fn refuse_beside_bdv(project: &Path) -> Result<()> {
    #[derive(serde::Deserialize)]
    struct Status {
        queue: Option<serde_json::Value>,
    }
    let cmd = Cmd {
        program: "bdv".into(),
        args: vec!["status".into(), "--json".into()],
        env: Vec::new(),
        dir: project.to_owned(),
        timeout: Duration::from_secs(60),
    };
    // bdv не установлен или не знает проект — мешать некому.
    let status = proc::run(&cmd).ok().and_then(|out| serde_json::from_str::<Status>(&out).ok());
    ensure!(
        status.and_then(|s| s.queue).is_none(),
        "у этого проекта есть очередь в bdv: сначала закончите или остановите её"
    );
    Ok(())
}

impl TargetArgs {
    fn resolve(&self, forest: &Forest) -> Result<Target> {
        let target = match (&self.epic, &self.group) {
            (Some(id), _) => Target::Epic(forest.resolve(id).with_context(|| format!("нет эпика {id}"))?.to_owned()),
            (_, Some(name)) => Target::Group(name.clone()),
            _ => Target::Project,
        };
        ensure!(forest.set(&target).is_some(), "нет группы {}", self.group.as_deref().unwrap_or_default());
        Ok(target)
    }
}

fn show_next(forest: &Forest, target: &Target) -> Result<()> {
    let set = forest.set(target).context("нет такой цели")?;
    for row in set.0.iter().filter(|r| !r.closed) {
        let title = forest.get(&row.id).map(|x| x.title.as_str()).unwrap_or_default();
        println!("{} {}  {title}", if row.ready { "▶" } else { "⊘" }, row.id);
    }
    println!("закрыто {} из {}", set.closed(), set.0.len());
    Ok(())
}

/// Чужой текст для терминала: управляющие знаки могли бы стереть экран или подделать вывод.
fn plain(text: &str) -> String {
    text.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect()
}

fn show_log(board: &Board, issue: Option<&str>) -> Result<()> {
    for e in board.events(issue, LOG)? {
        let at = e.at.to_zoned_datetime(TimeZone::system()).strftime("%d.%m %H:%M").to_string();
        let about = e.issue.filter(|_| issue.is_none()).map(|i| format!("{i}: ")).unwrap_or_default();
        println!("{at}  {about}{}", plain(&e.text));
    }
    if let Some(run) = board.runs(Timestamp::UNIX_EPOCH)?.iter().rfind(|r| Some(r.issue.as_str()) == issue)
        && !run.total.report.is_empty()
    {
        println!("\nАгент в конце: {}", plain(&run.total.report));
    }
    Ok(())
}

fn dollars(micros: u64) -> f64 {
    micros as f64 / 1e6
}

/// Расход задач. Итог незаконченной сессии обновляется из её журнала.
fn show_spend(board: &Board, claude: &Claude) -> Result<()> {
    for r in board.runs(Timestamp::UNIX_EPOCH)?.iter().filter(|r| r.ended.is_none()) {
        measure(board, claude, &r.session, None)?;
    }
    let runs = board.runs(Timestamp::UNIX_EPOCH)?;
    for r in &runs {
        let t = &r.total;
        println!(
            "{}  ${:.2} · вызовов {}, с ошибкой {} · сжатий {} · {}{}",
            r.issue,
            dollars(t.spend.micros),
            t.calls,
            t.failed,
            t.compactions,
            if t.model.is_empty() { "журнала нет".into() } else { plain(&t.model) },
            if r.ended.is_none() { " · не закончена" } else { "" }
        );
    }
    println!("сессий {}, ${:.2} по прайсу API", runs.len(), dollars(runs.iter().map(|r| r.total.spend.micros).sum()));
    Ok(())
}

/// Читает журнал сессии и записывает её итог; журнала нет — прежний итог остаётся.
fn measure(board: &Board, claude: &Claude, session: &str, ended: Option<Timestamp>) -> Result<Total> {
    let mut journal = Journal::default();
    if let Some(full) = claude.full_id(session) {
        journal.read(&claude.account_dir(), &full);
    }
    let total = if journal.calls().is_empty() {
        board.runs(Timestamp::UNIX_EPOCH)?.into_iter().find(|r| r.session == session).map(|r| r.total)
    } else {
        Some(Total::from(&journal))
    };
    let total = total.unwrap_or_default();
    board.measured(session, &total, ended)?;
    Ok(total)
}

fn show_queue(q: &Queue, running: bool) {
    for j in &q.jobs {
        let state = if j.stopped { "остановлена" } else { "в работе" };
        println!("{}: {state}, сессия {}", j.issue, j.session.as_deref().unwrap_or("—"));
    }
    if !q.done.is_empty() {
        println!("сделано: {}", q.done.join(", "));
    }
    match &q.pause {
        None if running => {}
        None => println!("очередь никто не ведёт. Продолжить: bdvr resume"),
        Some(why) => println!("очередь стоит: {}", explain(why)),
    }
}

/// Что случилось и что сделать человеку.
fn explain(why: &Pause) -> String {
    match why {
        Pause::User => "вы поставили её на паузу. Дальше: bdvr resume".into(),
        Pause::Stopped => "агента остановили. Продолжить его: bdvr resume".into(),
        Pause::SessionEnded { issue } => {
            format!(
                "сессия {issue} раз за разом заканчивает, а задача открыта. Посмотрите её; bdvr resume продолжит ту же сессию"
            )
        }
        Pause::NothingReady => "открытые задачи ждут другие задачи или человека. Смотрите bdvr next".into(),
        Pause::LaunchFailed { issue, error } => format!("{issue} не запустилась: {error}. Повторить: bdvr resume"),
        Pause::LaunchLost { issue } => {
            format!("bdvr закрылся посреди запуска {issue}. Проверьте claude agents, затем bdvr resume")
        }
        Pause::TooManyLaunches { issue } => {
            format!(
                "{issue} запускали несколько раз, а она всё открыта: похоже, ей нужны вы. Убрать её: bdvr drop {issue}; попробовать ещё: bdvr resume"
            )
        }
        Pause::TargetGone => "эпика или группы больше нет. Забыть очередь: bdvr stop".into(),
        Pause::Busy { issue, by } => format!("над {issue} уже работает сессия {by}. Когда закончит: bdvr resume"),
        Pause::HasSession { issue } => format!("у {issue} уже есть сессия. Начать новую: bdvr resume"),
        Pause::Ask { issue } => format!("следующая — {issue}. Начать: bdvr resume"),
    }
}

/// Настоящий мир: bd, claude и диск.
struct Real {
    claude: Claude,
    board: Board,
    prompt: String,
    rule: String,
}

impl Real {
    fn new(project: &Path, home: &Path, board: Board, how: &How, target: &Target) -> Result<Self> {
        let into = match (how.no_branch, &how.branch, target) {
            (true, ..) => None,
            (_, Some(b), _) => Some(b.clone()),
            (_, _, Target::Epic(name) | Target::Group(name)) => Some(rules::integration_branch(name)),
            (_, _, Target::Project) => bail!("для всех задач проекта назовите ветку: --branch ИМЯ или --no-branch"),
        };
        ensure!(how.prompt.contains("{id}"), "в --prompt нет {{id}}: сессия не узнает свою задачу");
        Ok(Self {
            claude: Claude {
                account: claude::account_from_env(home),
                home: home.to_owned(),
                project: project.to_owned(),
                model: how.model.clone(),
                in_place: how.no_branch,
            },
            board,
            prompt: how.prompt.clone(),
            rule: rules::session(project, into.as_deref()),
        })
    }

    fn prompt(&self, issue: &str) -> String {
        self.prompt.replace("{id}", issue)
    }

    fn show_first(&self, forest: &Forest, target: &Target) -> Result<ExitCode> {
        let set = forest.set(target).context("нет такой цели")?;
        let Some(is) = set.next().and_then(|id| forest.get(id)) else {
            println!("готовых задач нет");
            return Ok(ExitCode::from(WAITS));
        };
        let cmd = self.claude.launch_cmd(&is.id, &is.title, &self.prompt(&is.id), &self.rule)?;
        println!("{}", cmd.program);
        for a in &cmd.args {
            println!("  {a}");
        }
        Ok(ExitCode::SUCCESS)
    }
}

impl World for Real {
    fn now(&self) -> Timestamp {
        Timestamp::now()
    }

    fn sleep(&mut self, d: Duration) {
        std::thread::sleep(d);
    }

    fn tasks(&mut self) -> Result<Vec<Issue>> {
        bd::list(&self.claude.project)
    }

    fn agents(&mut self) -> Result<Vec<Agent>> {
        self.claude.agents()
    }

    fn launch(&mut self, is: &Issue) -> Result<String> {
        let session = self.claude.launch(&is.id, &is.title, &self.prompt(&is.id), &self.rule)?;
        self.board.started(&session, &is.id, Timestamp::now())?;
        Ok(session)
    }

    fn wake(&mut self, issue: &str, session: &str) -> Result<String> {
        let words = format!("Continue the task {issue} from where you stopped and finish it.");
        let session = self.claude.wake(session, &words)?;
        self.board.started(&session, issue, Timestamp::now())?;
        Ok(session)
    }

    fn demands(&mut self) -> Result<Vec<(i64, Demand)>> {
        self.board.demands()
    }

    fn settle(&mut self, demand: i64) -> Result<()> {
        self.board.settle(demand)
    }

    fn finished(&mut self, issue: &str, session: &str) -> Result<()> {
        let total = measure(&self.board, &self.claude, session, Some(Timestamp::now()))?;
        self.say(Some(issue), &format!("сделана, ${:.2}", dollars(total.spend.micros)));
        Ok(())
    }

    fn retire(&mut self, session: &str) -> Result<()> {
        self.claude.stop(session)
    }

    fn overloaded(&mut self) -> bool {
        machine::overloaded()
    }

    fn save(&mut self, queue: &Queue) -> Result<()> {
        self.board.save(queue)
    }

    fn say(&mut self, issue: Option<&str>, text: &str) {
        let now = Timestamp::now();
        let about = issue.map(|i| format!("{i}: ")).unwrap_or_default();
        println!("{} {about}{}", now.to_zoned_datetime(TimeZone::system()).strftime("%H:%M:%S"), plain(text));
        // Не записалось событие — не повод останавливать работу.
        if let Err(e) = self.board.tell(now, issue, text) {
            eprintln!("{e:#}");
        }
    }
}
