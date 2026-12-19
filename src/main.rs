//! Команды `bdvr` — первый клиент ядра.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use bdvr::claude::{self, Agent, Claude};
use bdvr::driver::{self, Options, Outcome, World};
use bdvr::engine::{Engine, Pause, Queue};
use bdvr::forest::{Forest, Target};
use bdvr::model::Issue;
use bdvr::proc::{self, Cmd};
use bdvr::store::Store;
use bdvr::{bd, machine, rules};
use clap::{Args, Parser, Subcommand};
use jiff::Timestamp;

/// Код выхода очереди, которая ждёт человека.
const WAITS: u8 = 3;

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
    },
    /// Продолжить очередь, которая встала
    Resume(How),
    /// Показать очередь
    Status {
        #[arg(long)]
        json: bool,
    },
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

#[derive(Args)]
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
    let store = Store::new(&home.join(".config/bdvr"), &project);
    match cli.command {
        Command::Next(target) => {
            let forest = Forest::new(bd::list(&project)?);
            show_next(&forest, &target.resolve(&forest)?)?;
        }
        Command::Run { target, how, dry_run } => {
            let forest = Forest::new(bd::list(&project)?);
            let target = target.resolve(&forest)?;
            let world = Real::new(&project, &home, &store, &how, &target)?;
            if dry_run {
                return world.show_first(&forest, &target);
            }
            let _lock = store.lock()?;
            ensure!(store.load()?.is_none(), "очередь уже есть: bdvr resume продолжит её, bdvr stop забудет");
            refuse_beside_bdv(&project)?;
            return drive(Engine::new(Queue::new(target, Timestamp::now())), world, &how);
        }
        Command::Resume(how) => {
            let _lock = store.lock()?;
            let queue = store.load()?.context("очереди нет: начните её командой bdvr run")?;
            refuse_beside_bdv(&project)?;
            let world = Real::new(&project, &home, &store, &how, &queue.target)?;
            let mut engine = Engine::new(queue);
            engine.resume();
            return drive(engine, world, &how);
        }
        Command::Status { json } => match store.load()? {
            Some(q) if json => println!("{}", serde_json::to_string_pretty(&q)?),
            Some(q) => show_queue(&q),
            None if json => println!("null"),
            None => println!("очереди нет"),
        },
        Command::Drop { issue } => {
            let _lock = store.lock().context("сначала остановите bdvr run (Ctrl+C)")?;
            let mut engine = Engine::new(store.load()?.context("очереди нет")?);
            let forest = Forest::new(bd::list(&project)?);
            let id = forest.resolve(&issue).with_context(|| format!("нет задачи {issue}"))?;
            ensure!(engine.toggle_drop(id), "{id} сейчас делает агент");
            store.save(engine.queue())?;
            println!(
                "{id}: {}",
                if engine.queue().dropped.contains(id) {
                    "убрана из очереди"
                } else {
                    "снова в очереди"
                }
            );
        }
        Command::Stop => {
            let _lock = store.lock().context("сначала остановите bdvr run (Ctrl+C)")?;
            store.clear()?;
            println!("очередь забыта");
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn drive(mut engine: Engine, mut world: Real, how: &How) -> Result<ExitCode> {
    world.save(engine.queue())?;
    let opt = Options { parallel: how.parallel.into(), ask: how.ask, alone: how.no_branch };
    let outcome = driver::run(&mut engine, &mut world, opt)?;
    show_queue(engine.queue());
    Ok(match outcome {
        Outcome::Finished => {
            world.store.clear()?;
            println!("всё сделано");
            ExitCode::SUCCESS
        }
        Outcome::Paused => ExitCode::from(WAITS),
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

fn show_queue(q: &Queue) {
    for j in &q.jobs {
        let state = if j.stopped { "остановлена" } else { "в работе" };
        println!("{}: {state}, сессия {}", j.issue, j.session.as_deref().unwrap_or("—"));
    }
    if !q.done.is_empty() {
        println!("сделано: {}", q.done.join(", "));
    }
    match &q.pause {
        None => {}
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
    store: Store,
    prompt: String,
    rule: String,
}

impl Real {
    fn new(project: &Path, home: &Path, store: &Store, how: &How, target: &Target) -> Result<Self> {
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
            },
            store: store.clone(),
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
        self.claude.launch(&is.id, &is.title, &self.prompt(&is.id), &self.rule)
    }

    fn wake(&mut self, issue: &str, session: &str) -> Result<String> {
        self.claude.wake(session, &format!("Continue the task {issue} from where you stopped and finish it."))
    }

    fn retire(&mut self, session: &str) -> Result<()> {
        self.claude.stop(session)
    }

    fn overloaded(&mut self) -> bool {
        machine::overloaded()
    }

    fn save(&mut self, queue: &Queue) -> Result<()> {
        self.store.save(queue)
    }

    fn say(&mut self, text: &str) {
        println!("{} {text}", jiff::ZonedDateTime::now().strftime("%H:%M:%S"));
    }
}
