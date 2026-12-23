//! Команды `bdvr` — первый клиент ядра.

mod ui;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io;
use std::os::unix::process::CommandExt;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::process::{self, Child, ExitCode, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail, ensure};
use bdvr::accept::Prints;
use bdvr::bench::{self, Bench};
use bdvr::board::{Board, Delay, Demand, Flaky, Run, Sum, Total};
use bdvr::claude::{self, Agent, Claude, Question, Reply};
use bdvr::clean::Clean;
use bdvr::config;
use bdvr::digest;
use bdvr::driver::{self, End, Options, Outcome, World};
use bdvr::ending::{self, Ending, Whole};
use bdvr::engine::{Cost, Engine, Pause, Queue, Words};
use bdvr::environ;
use bdvr::finish::{self, Finish, Flaw, Outside, Proof};
use bdvr::flaky;
use bdvr::forest::{Forest, GROUP_PREFIX, Hold, Target};
use bdvr::gate::Gate;
use bdvr::handoff;
use bdvr::how::{self, How};
use bdvr::import;
use bdvr::journal::{Journal, Pulse, Spend};
use bdvr::merge;
use bdvr::model::{HUMAN_LABEL, Issue};
use bdvr::pace::{Limits, STALE};
use bdvr::places;
use bdvr::proc;
use bdvr::rate::{self, Level, Picks, Rated};
use bdvr::report::{self, Report};
use bdvr::revert::{self, Revert, Span, Undo};
use bdvr::review::{self, Blind, Finding, Look, Place, Seen};
use bdvr::sessions;
use bdvr::settings::{self, Checks, Layer, Origin, Value};
use bdvr::setup;
use bdvr::spans::{self, Mark, Phase, Sleep};
use bdvr::study;
use bdvr::tidy;
use bdvr::words::{self, dollars};
use bdvr::work::{self, Range, Work};
use bdvr::{accept, check, dock};
use bdvr::{bd, group, light, machine, rules, stop, summary};
use clap::error::ErrorKind;
use clap::{Args, CommandFactory, Parser, Subcommand};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, ZonedDateTime};

/// Код выхода очереди, которая ждёт человека.
const WAITS: u8 = 3;

/// Сколько раз по 0,1 с ждать, что ушедшая в фон очередь не упала на первом чтении.
const DETACH_WAIT: u32 = 300;

/// Код выхода `bdvr wait`, у которого вышел срок, а очередь идёт.
const STILL_GOING: u8 = 4;

/// Как часто `bdvr wait` смотрит на доску. Дважды подряд одно и то же — значит, не минутное: между
/// `run --detach` и её фоновым `resume` замок ничей.
const WAIT_EVERY: Duration = Duration::from_secs(2);

/// Код выхода прерванной очереди: как у оболочки после Ctrl+C.
const INTERRUPTED: u8 = 130;

/// Запись доски: лимиты подписки и когда их узнали.
const LIMITS: &str = "limits";

/// Запись доски: отпечатки приёмочных проверок задачи на момент запуска её первой сессии.
fn sealed_note(issue: &str) -> String {
    format!("sealed {issue}")
}

/// Запись доски: хуки и настройки git, с которыми согласился человек (`work::git_prints`). Одна на
/// проект и живёт между запусками: своя у каждой задачи приняла бы за норму то, что подложила
/// предыдущая.
const GIT: &str = "git";

/// Запись доски: что очередь сама влила в общую ветку.
fn forwarded_note(into: &str) -> String {
    format!("forwarded {into}")
}

/// Запись доски: сколько раз подряд целое не прошло прогон или не слилось.
fn whole_note(epic: &str) -> String {
    format!("whole {epic}")
}

/// Сколько задач об этом заводить подряд, прежде чем звать человека.
const WHOLE_TRIES: u32 = 2;

/// Сколько ждать при остановке очереди: проверку задачи (до 20 мин) и уборку полного прогона.
const HALT_WAIT: Duration = Duration::from_secs(30 * 60);

/// Сколько раз ещё пробовать закрыть задачу.
const CLOSE_TRIES: u32 = 5;

/// Сколько раз по 200 мс ждать, пока очередь остановится.
const STOP_TRIES: u32 = 150;

/// Сколько файлов рискованной задачи назвать человеку: длинный список никто не прочтёт.
const RISKY_FILES: usize = 5;

/// Сколько событий показывает `bdvr log`.
const LOG: u32 = 50;

/// Ведёт задачи beads одну за другой: каждую — в новой фоновой сессии Claude Code.
#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// Папка проекта; по умолчанию — текущая
    #[arg(short = 'C', long, global = true, value_name = "ПАПКА")]
    project: Option<PathBuf>,
    /// Без команды открывается экран
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum AcceptOp {
    /// Записать проверку: скрипт из stdin или --file сразу запускается здесь и сохраняется,
    /// только если упал с кодом 1 — поведения ещё нет
    Add {
        issue: String,
        /// Поведение словами
        #[arg(long)]
        what: String,
        /// Имя проверки; без него — check-N
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        file: Option<PathBuf>,
    },
    /// Проверки задачи; без задачи — у каких задач они есть
    List { issue: Option<String> },
    /// Запустить проверки задачи в этой папке.
    /// Код 0 — прошли; 3 — поведения нет: чинить и запустить снова; 4 — проверка сломана: решает человек.
    Run { issue: String },
    /// Убрать проверку задачи; без имени — все
    Rm { issue: String, name: Option<String> },
}

#[derive(Subcommand)]
enum ConfigOp {
    /// Записать значение в файл настроек
    Set {
        key: String,
        #[arg(allow_hyphen_values = true)]
        value: String,
        /// В файл проекта .bdv/config.json, а не в свой; можно писать --project
        #[arg(long)]
        in_project: bool,
    },
    /// Убрать настройку из файла: снова действует следующая по порядку
    Unset {
        key: String,
        /// Из файла проекта .bdv/config.json; можно писать --project
        #[arg(long)]
        in_project: bool,
    },
    /// Перенести настройки из прежней программы bdv; её файл не меняется
    Import,
}

#[derive(Subcommand)]
enum Command {
    /// Настройки: .bdv/config.json проекта и ~/.config/bdvr/config.json. Из них берёт умолчания bdvr run
    #[command(args_conflicts_with_subcommands = true)]
    Config {
        /// Только эта настройка
        key: Option<String>,
        #[command(subcommand)]
        op: Option<ConfigOp>,
    },
    /// Открыть экран: что ждёт вас, что в работе, что дальше
    Ui,
    /// Показать задачи по порядку выполнения
    Next(TargetArgs),
    /// Проверить, готовы ли задачи к очереди; ничего не меняет. Код 0 — ошибок нет, 1 — есть, 2 — неверные аргументы
    Check {
        #[command(flatten)]
        target: TargetArgs,
        /// Для программ: вид, важность и ID каждой нехватки
        #[arg(long)]
        json: bool,
    },
    /// Начать очередь и вести её, пока она не закончится или не позовёт человека
    Run {
        /// Отдельные задачи по ID, через пробел: очередь запишет их в группу run-<первая> и проведёт
        /// как группу
        #[arg(value_name = "ID", group = "TargetArgs")]
        issues: Vec<String>,
        #[command(flatten)]
        target: TargetArgs,
        #[command(flatten)]
        how: Asked,
        #[command(flatten)]
        budget: Budget,
        /// Только показать команду первой сессии, ничего не запуская
        #[arg(long)]
        dry_run: bool,
        /// Вести очередь в фоне: терминал можно закрыть
        #[arg(short, long, conflicts_with = "dry_run")]
        detach: bool,
    },
    /// Продолжить очередь, которая встала, и вернуть всё, что застряло
    Resume {
        /// Сколько задач делать сразу
        #[arg(long, value_parser = clap::value_parser!(u8).range(1..=3))]
        parallel: Option<u8>,
        #[command(flatten)]
        budget: Budget,
        /// Влить готовое без ревью
        #[arg(long)]
        no_review: bool,
        /// Вести очередь в фоне: терминал можно закрыть
        #[arg(short, long)]
        detach: bool,
        /// На паузе ждать поручений, а не выходить
        #[arg(long, hide = true)]
        stay: bool,
    },
    /// Ответить на вопрос задачи
    Answer { issue: String, text: String },
    /// Вернуть отложенную задачу в работу
    Retry {
        issue: String,
        /// Не будить сессию, а проверить и влить то, что она уже закоммитила; будит, только если не прошло
        #[arg(long)]
        checks: bool,
    },
    /// Попросить очередь встать; сессии продолжат работать
    Pause,
    /// Ждать молча, пока очередь не закончится, не встанет или не позовёт человека.
    /// Код 0 — всё сделано, 3 — ждёт вас, 1 — ошибка или очереди нет, 4 — вышел срок --timeout
    Wait {
        /// Сколько минут ждать; без него — сколько понадобится
        #[arg(long, value_name = "МИНУТЫ")]
        timeout: Option<u32>,
    },
    /// Показать очередь
    Status {
        #[arg(long)]
        json: bool,
        /// Все сессии проекта и задачи «в работе» без сессии; очередь для этого не нужна
        #[arg(long)]
        sessions: bool,
    },
    /// Показать события очереди или одной задачи
    Log { issue: Option<String> },
    /// Показать проверки, которые упали и прошли на том же коде: их чинит человек, а не сессия задачи
    Flaky {
        /// Очистить список
        #[arg(long)]
        clear: bool,
    },
    /// Показать, чего стоила каждая задача, и сводку по сложности, а с ID — на что ушли запросы её сессий
    Spend {
        issue: Option<String>,
        /// Все итоги целиком: для скриптов и агентов
        #[arg(long)]
        json: bool,
    },
    /// Сводка за ночь: что сделано, что стоит, сколько токенов ушло, какой код прочесть
    Digest {
        /// С какого времени: 18:00, 2026-12-21 или "2026-12-21 18:00"; по умолчанию — вчера в 18:00
        #[arg(long)]
        since: Option<String>,
        /// То же для скриптов и бота
        #[arg(long)]
        json: bool,
    },
    /// Сдать итог задачи: JSON со стандартного ввода, его зовёт сама сессия
    ///
    /// Поля: status (ready или question), changed, verified, not_verified — списки строк, noticed — такой же список, если
    /// есть что назвать, question —
    /// текст вопроса. Неверный отчёт не сохраняется, код возврата 1.
    Report { issue: String },
    /// Сравнить модели и усилие: сделать заново одни и те же закрытые задачи в отдельных копиях
    ///
    /// Без --model и --effort показывает набор и два последних прогона. С ними сначала называет верхнюю
    /// границу расхода и ничего не запускает, пока её не повторят в --agree. Засчитывают задачу её
    /// приёмочные проверки. Ветки проекта и beads не меняются.
    Bench {
        /// Имя набора
        set: String,
        /// Положить в набор закрытые задачи, у которых есть приёмочные проверки
        #[arg(long, num_args = 1.., value_name = "ID", conflicts_with_all = ["model", "effort"])]
        add: Vec<String>,
        #[arg(long, requires = "effort")]
        model: Option<String>,
        #[arg(long, requires = "model")]
        effort: Option<String>,
        /// Сколько раз делать каждую задачу, не меньше трёх
        #[arg(long, default_value_t = bench::RUNS, value_parser = clap::value_parser!(u32).range(i64::from(bench::RUNS)..))]
        runs: u32,
        /// Потолок одной сессии в долларах по прайсу API
        #[arg(long, default_value_t = 2, value_parser = clap::value_parser!(u32).range(1..))]
        cap: u32,
        /// Согласие на названную границу: та же сумма в долларах
        #[arg(long, value_name = "ДОЛЛАРЫ")]
        agree: Option<u32>,
    },
    /// Мусор проекта: влитые копии и ветки очереди, доски исчезнувших проектов, старые журналы
    Clean {
        /// Удалить; без него — только список
        #[arg(long)]
        yes: bool,
    },
    /// Найти плохие места в коде и завести о них до пяти отложенных задач
    ///
    /// Места ищет скрипт: длинные файлы и функции, повторы, пропущенные тесты, часто меняемые файлы.
    /// Одна платная сессия только читает и выбирает из найденного, потолок — $3.
    Tidy {
        /// Только показать, что нашёл скрипт: без модели и без задач
        #[arg(long)]
        dry_run: bool,
        /// Убирать самой после каждых N влитых спецификаций; 0 — выключить (так и по умолчанию)
        #[arg(long, value_name = "N", conflicts_with = "dry_run")]
        every: Option<u32>,
    },
    /// Убрать из develop одну влитую задачу: один коммит, остальные задачи остаются
    ///
    /// Перед этим на результате проходит .bdv/check. Задача открывается снова с меткой ready-for-human.
    Revert {
        issue: String,
        /// Из какой ветки убрать
        #[arg(long, value_name = "ВЕТКА", default_value = setup::BASE)]
        base: String,
    },
    /// Убрать задачу из очереди или вернуть убранную
    Drop { issue: String },
    /// Группы задач: без операции — список; add, remove и delete собирают их
    #[command(args_conflicts_with_subcommands = true)]
    Group {
        /// Для программ: список групп в JSON
        #[arg(long)]
        json: bool,
        #[command(subcommand)]
        op: Option<GroupOp>,
    },
    /// Объединить похожие мелкие задачи: без ID называет пары, ничего не меняя
    Merge {
        /// Главная задача и те, что в неё влить
        #[arg(value_name = "ID")]
        issues: Vec<String>,
        /// Только показать изменения
        #[arg(long, requires = "issues")]
        dry_run: bool,
    },
    /// Зовёт Claude Code из настроек сессии задачи
    #[command(subcommand, hide = true)]
    Hook(HookOp),
    /// Приёмочные проверки задачи: что должно работать, записано до кода.
    ///
    /// Проверки лежат вне репозитория: `~/.local/state/bdvr/accept` (или `$XDG_STATE_HOME/bdvr/accept`), по папке на задачу.
    #[command(subcommand)]
    Accept(AcceptOp),
    /// Создать спеку — эпик верхнего уровня с ID <префикс>-<слово> — и напечатать её ID
    Spec {
        title: String,
        /// Слово в ID спеки: строчные латинские буквы, цифры и дефис
        #[arg(long)]
        name: Option<String>,
        /// Остальное передаётся bd create, например --body-file -
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        flags: Vec<String>,
    },
    /// Забыть очередь; сессии продолжат работать
    Stop,
    /// Проверить, готов ли проект к очереди и что сессия получает в начале контекста
    Setup {
        #[arg(long, conflicts_with_all = ["prompt", "apply", "skills"])]
        json: bool,
        /// Перенести в .claude правила и скиллы, которые сессия настройки оставила в .bdv/setup
        #[arg(long, conflicts_with_all = ["prompt", "apply", "skills", "json"])]
        accept: bool,
        /// Поставить в проект скиллы bdvr и потока (bdvr-spec, bdvr-tickets, bdvr-checks, bdvr-implement)
        #[arg(long, conflicts_with_all = ["prompt", "apply"])]
        skills: bool,
        /// Заменить и те, текст которых в проекте другой
        #[arg(long, requires = "skills")]
        force: bool,
        /// Показать задание для сессии, которая исправит находки
        #[arg(long, conflicts_with = "apply")]
        prompt: bool,
        /// Исправить находки одной сессией Claude Code; правки она не коммитит
        #[arg(long)]
        apply: bool,
        /// Модель сессии для --apply
        #[arg(long, default_value = "sonnet", requires = "apply")]
        model: String,
        /// Потолок цены сессии для --apply, в долларах
        #[arg(long, default_value_t = 3.0, requires = "apply")]
        budget: f64,
    },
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

/// Флаги запуска. Незаданный берётся из настроек `queue.*`, поэтому у них нет умолчаний `clap`.
#[derive(Args)]
struct Asked {
    /// Сколько задач делать сразу
    #[arg(long, value_parser = clap::value_parser!(u8).range(1..=3))]
    parallel: Option<u8>,
    /// Спрашивать перед каждой следующей задачей; --ask=false — не спрашивать
    #[arg(long, num_args = 0..=1, require_equals = true, default_missing_value = "true")]
    ask: Option<bool>,
    /// Команда сессии; {id} — задача
    #[arg(long)]
    prompt: Option<String>,
    /// Модель всех сессий; по умолчанию — по сложности задачи (haiku, sonnet, opus)
    #[arg(long)]
    model: Option<String>,
    /// Уровень усилия всех сессий: auto — по сложности задачи (простой low, остальным medium), model —
    /// уровень самой модели
    #[arg(long, value_parser = clap::builder::PossibleValuesParser::new(settings::EFFORTS))]
    effort: Option<String>,
    /// Советник — сильная модель внутри сессии (claude --advisor): off, auto (только средней задаче,
    /// opus) или имя модели. Без флага — off
    #[arg(long, value_name = "off|auto|МОДЕЛЬ")]
    advisor: Option<String>,
    /// Общая ветка готовых задач; по умолчанию — ИМЯ-integration
    #[arg(long, conflicts_with = "no_branch")]
    branch: Option<String>,
    /// Основная ветка: от неё начинается ветка спецификации и в неё же вливается готовая.
    /// По умолчанию — develop, если она есть; нет — готовое остаётся в общей ветке
    #[arg(long, value_name = "ВЕТКА", conflicts_with = "no_branch")]
    base: Option<String>,
    /// Не делать ревью готовой спецификации или группы
    #[arg(long)]
    no_review: bool,
    /// Без общей ветки: по одной задаче, прямо в папке проекта
    #[arg(long)]
    no_branch: bool,
    /// Не ждать человека из-за убранных тестов, правки скиллов bdvr и рискованных мест: тесты и скиллы
    /// посмотрит ревью всей работы
    #[arg(long, num_args = 0..=1, require_equals = true, default_missing_value = "true")]
    accept_changes: Option<bool>,
    /// Не начинать новых задач, пока лимит подписки тратится быстрее времени
    #[arg(long, num_args = 0..=1, require_equals = true, default_missing_value = "true")]
    pace: Option<bool>,
    /// Не начинать новых задач, когда недельный лимит подписки потрачен на столько процентов
    #[arg(long, value_name = "ПРОЦЕНТЫ", value_parser = clap::value_parser!(u32).range(1..=100))]
    week_limit: Option<u32>,
    /// Отложить задачу, все сессии которой вместе стоят больше: доллары по прайсу API
    #[arg(long, value_name = "ДОЛЛАРЫ")]
    cap: Option<u32>,
    /// То же в токенах: новое, ответ и чтение кеша, как в bdvr spend. Срабатывает тот потолок, что раньше
    #[arg(long, value_name = "МИЛЛИОНЫ", value_parser = clap::value_parser!(u32).range(1..))]
    cap_tokens: Option<u32>,
    /// Не начинать задачу, пока для рабочей копии свободно меньше: гигабайты, 0 — не проверять.
    /// Диск Docker не проверяется
    #[arg(long, value_name = "ГБ")]
    min_free: Option<u32>,
    /// Опытный режим: если контекст сессии больше, исправления и ответ человека получает не она, а
    /// новая сессия в той же рабочей копии. Без флага — всегда прежняя
    #[arg(long, value_name = "ТЫС. ТОКЕНОВ", value_parser = clap::value_parser!(u32).range(1..))]
    fresh_above: Option<u32>,
    /// Не звать уведомлениями, когда без вас дальше нельзя
    #[arg(long, num_args = 0..=1, require_equals = true, default_missing_value = "true")]
    quiet: Option<bool>,
}

impl Asked {
    /// Названное флагами — старший источник настроек.
    fn layer(&self, budget: Budget) -> Layer {
        let flag = |v: Option<bool>| v.map_or(Value::Unset, Value::Bool);
        let int = |v: Option<u32>| v.map_or(Value::Unset, Value::Int);
        let text = |v: &Option<String>| v.clone().map_or(Value::Unset, |t| Value::Text(t.into()));
        Layer::flags([
            ("queue.parallel", int(self.parallel.map(u32::from))),
            ("queue.ask", flag(self.ask)),
            ("queue.accept_changes", flag(self.accept_changes)),
            ("queue.cap", int(self.cap)),
            ("queue.cap_tokens", int(self.cap_tokens)),
            ("queue.budget", int(budget.budget)),
            ("queue.day_budget", int(budget.day_budget)),
            ("queue.pace", flag(self.pace)),
            ("queue.week_limit", int(self.week_limit)),
            ("queue.prompt", text(&self.prompt)),
            ("queue.effort", text(&self.effort)),
            ("queue.base", text(&self.base)),
            ("queue.min_free", int(self.min_free)),
            ("queue.fresh_above", int(self.fresh_above)),
            ("queue.quiet", flag(self.quiet)),
        ])
    }

    /// Как вести новую очередь и какие у неё пределы расходов. Второе — действующие настройки по
    /// строке на ключ, для `--dry-run`.
    fn settle(self, home: &Path, project: &Path, budget: Budget) -> (How, Budget, Vec<String>) {
        let (files, skipped) = config::layers(home, project);
        skipped.iter().for_each(|why| eprintln!("bdvr: {why}"));
        let layers: Vec<Layer> = std::iter::once(self.layer(budget)).chain(files).collect();
        let shown = settings::TABLE.iter().map(|entry| {
            let (value, origin) = settings::resolve(entry, &layers);
            words::setting(entry, &value, origin)
        });
        let shown = shown.collect();
        let limit = |key| settings::find(key).ok().and_then(|e| settings::resolve(e, &layers).0.int());
        let budget = Budget { budget: limit("queue.budget"), day_budget: limit("queue.day_budget") };
        let mut layers = layers.into_iter();
        let flags = layers.next().unwrap_or_else(|| Layer::flags([]));
        let mut how = How::new(flags, layers.collect());
        (how.model, how.advisor, how.branch) = (self.model, self.advisor, self.branch);
        (how.no_review, how.no_branch) = (self.no_review, self.no_branch);
        (how, budget, shown)
    }
}

/// Сколько ждать команду уведомлений: дольше очередь не стоит.
const CALL_TIME: Duration = Duration::from_secs(5);

/// Пределы расходов очереди. Дойдя до них, она доводит начатое и новых задач не берёт.
#[derive(Args, Clone, Copy)]
struct Budget {
    /// Предел на этот запуск очереди: доллары по прайсу API
    #[arg(long, value_name = "ДОЛЛАРЫ", value_parser = clap::value_parser!(u32).range(1..))]
    budget: Option<u32>,
    /// Предел на сутки по всем запускам проекта
    #[arg(long, value_name = "ДОЛЛАРЫ", value_parser = clap::value_parser!(u32).range(1..))]
    day_budget: Option<u32>,
}

#[derive(Subcommand)]
enum GroupOp {
    /// Записать задачи в группу; новое имя создаёт группу
    Add {
        name: String,
        #[arg(required = true)]
        issues: Vec<String>,
    },
    /// Убрать задачи из группы; сами задачи остаются
    Remove {
        name: String,
        #[arg(required = true)]
        issues: Vec<String>,
    },
    /// Снять метку группы со всех её задач; сами задачи остаются
    Delete { name: String },
}

#[derive(Subcommand)]
enum HookOp {
    /// Сессия закончила ход: записать отметку
    Stop { board: PathBuf },
}

/// Всегда успех: код выхода 2 заставил бы сессию продолжать.
fn mark_stop(board: &Path) -> ExitCode {
    let written = std::io::read_to_string(std::io::stdin())
        .map_err(anyhow::Error::from)
        .and_then(|input| stop::record(board, &input, Timestamp::now()));
    if let Err(e) = written {
        eprintln!("bdvr: {e:#}");
    }
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args = spelled(std::env::args_os().collect());
    let cli = Cli::try_parse_from(&args).unwrap_or_else(|e| match e.kind() {
        ErrorKind::DisplayHelp => help(&args),
        _ => e.exit(),
    });
    match run(cli) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("bdvr: {e:#}");
            ExitCode::FAILURE
        }
    }
}

/// Справка с тем, что знают только настройки: срок приёмочной проверки берётся тот же, что при запуске.
fn help(args: &[OsString]) -> ! {
    let mut command = Cli::command();
    if let Some(home) = std::env::home_dir() {
        let named = args.iter().enumerate().find_map(|(at, a)| match a.to_str()? {
            "-C" | "--project" => args.get(at + 1).map(PathBuf::from),
            a => a.strip_prefix("--project=").or_else(|| a.strip_prefix("-C")).map(PathBuf::from),
        });
        let here = named.or_else(|| std::env::current_dir().ok()).unwrap_or_default();
        let minutes = checks_of(&home, &work::main_tree(&project_root(&here))).accept_minutes;
        command = command.mut_subcommand("accept", |accept| {
            accept.mut_subcommand("add", |add| add.long_about(words::accept_add_help(minutes)))
        });
    }
    command.get_matches_from(args);
    // Сюда не дойти: на тех же аргументах clap уже показывал справку и выходит сам.
    std::process::exit(0)
}

/// `config set|unset … --project` — в файл проекта. Имя занято общим флагом папки, а два одинаковых
/// clap не принимает, поэтому после этих слов оно читается как `--in-project`.
fn spelled(mut args: Vec<OsString>) -> Vec<OsString> {
    let edit = args.windows(2).position(|w| w[0] == "config" && (w[1] == "set" || w[1] == "unset"));
    if let Some(at) = edit {
        for arg in args.iter_mut().skip(at + 2).filter(|a| *a == "--project") {
            *arg = "--in-project".into();
        }
    }
    args
}

fn run(cli: Cli) -> Result<ExitCode> {
    // Раньше всего: хуку не нужны ни проект, ни git.
    if let Some(Command::Hook(HookOp::Stop { board })) = &cli.command {
        return Ok(mark_stop(board));
    }
    let here = match cli.project {
        Some(p) => p.canonicalize().with_context(|| format!("нет папки {}", p.display()))?,
        None => std::env::current_dir()?,
    };
    let project = project_root(&here);
    let home = std::env::home_dir().context("нет домашней папки")?;
    let root = home.join(".config/bdvr");
    match cli.command.unwrap_or(Command::Ui) {
        Command::Config { key, op } => config_cmd(&home, &project, key.as_deref(), op)?,
        Command::Ui => ui::run(&project, &home, &root)?,
        Command::Hook(_) => unreachable!("разобрано выше"),
        Command::Accept(op) => return accept_cmd(op, &home, &work::main_tree(&project), &here),
        Command::Spec { title, name, flags } => {
            let id = bd::spec(&work::main_tree(&project), &title, name.as_deref(), &flags)?;
            println!("{id}");
        }
        Command::Next(target) => {
            let forest = Forest::new(bd::list(&project)?);
            show_next(&forest, &target.resolve(&forest)?)?;
        }
        // 1 занят найденными ошибками, поэтому любой сбой здесь — 2, как у неверных аргументов.
        Command::Check { target, json } => {
            return Ok(check_cmd(&root, &project, &target, json).unwrap_or_else(|e| {
                eprintln!("bdvr: {e:#}");
                ExitCode::from(2)
            }));
        }
        Command::Run { issues, target, how, budget, dry_run, detach } => {
            let mut forest = Forest::new(bd::list(&project)?);
            let (mut add, mut said, mut held) = (Vec::new(), Vec::new(), Vec::new());
            let target = if issues.is_empty() {
                target.resolve(&forest)?
            } else {
                let run = group::gather(&forest, &issues)?;
                (add, forest) = (run.add, run.forest);
                let target = Target::Group(run.name);
                let rows = forest.set(&target).unwrap_or_default().0;
                let ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
                said.push(words::run_group(target.name(), &ids));
                held = run.held;
                target
            };
            let (how, budget, settings) = how.settle(&home, &project, budget);
            if let Target::Epic(top) = &target
                && let Some(said) = deferred_epic(&forest, top)
            {
                bail!(said);
            }
            let mut world = Real::new(&project, &home, Board::open(&root, &project)?, &how, &target)?;
            let drift = skill_check(&world)?;
            // Сданную прежней очередью работу новая возьмёт, хоть задача и в работе.
            let former = world.former(Timestamp::now())?;
            for (id, why) in &held {
                let handed = matches!(why, Hold::Working)
                    && former.get(id).is_some_and(|(s, _)| world.pulse(s).is_some_and(|p| p.ready));
                if !handed {
                    said.push(words::run_held(id, why));
                }
            }
            if dry_run {
                said.iter().for_each(|line| println!("{}", plain(line)));
                if let Some(line) = &drift {
                    println!("{line}");
                }
                let code = world.show_first(&forest, &target)?;
                if how.parallel > 1 && !how.no_branch {
                    show_clashes(&forest, &target);
                }
                println!("{}", words::limits(how.cap, how.cap_tokens, budget.budget, budget.day_budget));
                println!("{}", words::review_plan(&how.review, how.no_review, how.no_branch));
                settings.iter().for_each(|line| println!("{line}"));
                return Ok(code);
            }
            let lock = world.board.lock()?;
            world.board.remember_program(&std::env::current_exe()?)?;
            world.board.remember_project(&project)?;
            ensure!(world.board.queue()?.is_none(), "очередь уже есть: bdvr resume продолжит её, bdvr stop забудет");
            if let Some(line) = &drift {
                world.say(None, line);
            }
            // Метки пишутся, только когда очередь точно начнётся: замок взят, другой очереди нет.
            for id in &add {
                bd::label(&project, id, &group::label(target.name()))?;
            }
            said.iter().for_each(|line| world.say(None, line));
            world.board.put(how::KEY, &how)?;
            let big = oversized(&forest, &target);
            if !big.is_empty() {
                world.say(None, &words::oversized_list(&big));
            }
            let mut queue = Queue::new(target, Timestamp::now());
            queue.budget = budget.budget.map(driver::micros);
            queue.day_budget = budget.day_budget.map(driver::micros);
            if detach {
                world.board.save(&queue)?;
                drop(lock);
                return in_background(&project, &world.board);
            }
            return drive(Engine::new(queue), world, &how, false);
        }
        Command::Resume { parallel, budget, no_review, detach, stay } => {
            let board = Board::open(&root, &project)?;
            if no_review && let Some(mut how) = board.note::<How>(how::KEY)? {
                how.no_review = true;
                board.put(how::KEY, &how)?;
            }
            if board.running() {
                pass_resume(&board, &home, &project, parallel, budget)?;
                println!("передано очереди: она идёт дальше");
                return Ok(ExitCode::SUCCESS);
            }
            let lock = board.lock()?;
            board.remember_program(&std::env::current_exe()?)?;
            board.remember_project(&project)?;
            let mut queue = board.queue()?.context("очереди нет: начните её командой bdvr run")?;
            let (how, _) = revise(&board, &home, &project, parallel)?
                .context("неизвестно, как вести очередь: bdvr stop, затем bdvr run")?;
            // Сразу на доску: фоновый запуск прочтёт пределы оттуда.
            queue.budget = budget.budget.map(driver::micros).or(queue.budget);
            queue.day_budget = budget.day_budget.map(driver::micros).or(queue.day_budget);
            board.save(&queue)?;
            if detach {
                drop(lock);
                return in_background(&project, &board);
            }
            // Пауза, которую просили до остановки, уже не нужна.
            for (id, _) in board.demands()?.iter().filter(|(_, d)| matches!(d, Demand::Pause | Demand::Stop)) {
                board.settle(*id)?;
            }
            let mut world = Real::new(&project, &home, board, &how, &queue.target)?;
            let drift = skill_check(&world)?;
            let mut engine = Engine::new(queue);
            engine.resume();
            if how.accepts() {
                engine.accept_cuts();
            }
            // Первое слово в ленте: по нему `--detach` видит, что очередь взята. Продолженная очередь
            // с уже идущей задачей иначе молчала бы, и запуск ждал бы весь DETACH_WAIT.
            world.say(None, "очередь продолжена");
            if let Some(line) = &drift {
                world.say(None, line);
            }
            return drive(engine, world, &how, stay);
        }
        Command::Pause => {
            let board = Board::open(&root, &project)?;
            ensure!(board.running(), "очередь и так стоит");
            board.demand(&Demand::Pause)?;
            println!("новых задач очередь не возьмёт, начатые доведёт до конца");
        }
        Command::Answer { issue, text } => {
            let board = Board::open(&root, &project)?;
            let issue = find(&project, &issue)?;
            pass(&board, &Demand::Answer { issue, text })?;
        }
        Command::Retry { issue, checks } => {
            let board = Board::open(&root, &project)?;
            let issue = find(&project, &issue)?;
            pass(&board, &if checks { Demand::Check { issue } } else { Demand::Retry { issue } })?;
        }
        Command::Wait { timeout } => return wait(&Board::open(&root, &project)?, timeout),
        Command::Status { json, sessions: true } => {
            let project = work::main_folder(&project);
            let board = Board::open(&root, &project)?;
            show_sessions(&board, &home, project, json)?;
        }
        Command::Status { json, sessions: false } => {
            let board = Board::open(&root, &project)?;
            // Записи умершего процесса — уже не решения очереди.
            let delayed = if board.running() { board.delays()? } else { Vec::new() };
            match board.queue()? {
                Some(q) if json => {
                    let said = Said { queue: &q, outdated: board.outdated(), delayed };
                    println!("{}", serde_json::to_string_pretty(&said)?);
                }
                Some(q) => {
                    if board.outdated() {
                        println!("{}", words::OUTDATED);
                    }
                    let account = claude::account_from_env(&home);
                    let claude = Claude { account, home, project, in_place: false, marks: None };
                    show_queue(&q, board.running(), &live(&board, &claude, &q)?);
                    delayed.iter().for_each(|d| println!("{}", words::delay(d)));
                    show_limits(&board)?;
                }
                None if json => println!("null"),
                None => println!("очереди нет"),
            }
        }
        Command::Log { issue } => {
            let id = issue.map(|i| find(&project, &i)).transpose()?;
            show_log(&Board::open(&root, &project)?, id.as_deref())?;
        }
        Command::Flaky { clear } => {
            let board = Board::open(&root, &project)?;
            if clear {
                board.clear_flaky()?;
                println!("список нестабильных проверок пуст");
            } else {
                show_flaky(&board)?;
            }
        }
        Command::Spend { issue, json } => {
            let id = issue.map(|i| find(&project, &i)).transpose()?;
            let board = Board::open(&root, &project)?;
            let account = claude::account_from_env(&home);
            let claude = Claude { account, home, project, in_place: false, marks: None };
            match id {
                _ if json => {
                    let runs = spent(&board, &claude, id.as_deref())?;
                    let all = match id {
                        Some(_) => serde_json::to_value(&runs)?,
                        None => serde_json::json!({
                            "runs": runs,
                            "purposes": summary::by_purpose(&board)?,
                            "returns": summary::returns(&board)?,
                            "models": summary::by_model(&board)?,
                        }),
                    };
                    println!("{}", serde_json::to_string_pretty(&all)?);
                }
                Some(id) => show_study(&board, &claude, &id)?,
                None => show_spend(&board, &claude)?,
            }
        }
        Command::Digest { since, json } => {
            let now = ZonedDateTime::now();
            let from = digest::since(since.as_deref(), &now)?;
            let board = Board::open(&root, &project)?;
            let all = digest::collect(&board, from, now.timestamp(), board.running())?;
            println!("{}", if json { all.json()? } else { words::digest(&all) });
        }
        Command::Report { issue } => {
            // Сессия зовёт её из рабочей копии задачи, а доска — у основной папки.
            return hand_in(&root, &work::main_folder(&project), &issue);
        }
        Command::Bench { set, add, model, effort, runs, cap, agree } => {
            let board = Board::open(&root, &project)?;
            let account = claude::account_from_env(&home);
            let claude = Claude { account, home: home.clone(), project: project.clone(), in_place: true, marks: None };
            let bench = Bench::open(&claude, board.dir(), &set)?;
            if !add.is_empty() {
                return bench_add(&bench, &board, &accept::root(&home), &add);
            }
            let rounds = bench.rounds()?;
            let (Some(model), Some(effort)) = (model, effort) else {
                let tasks = bench.tasks()?;
                println!("в наборе {set} задач: {}", tasks.len());
                tasks.iter().for_each(|t| println!("  {} {}", t.id, plain(&t.title)));
                if let Some((new, old)) = rounds.split_last() {
                    println!("{}", words::bench_table(new, old.last()));
                }
                return Ok(ExitCode::SUCCESS);
            };
            let tasks = bench.tasks()?.len();
            ensure!(tasks > 0, "набор {set} пуст: bdvr bench {set} --add <закрытая задача>");
            let bound = bench::bound(tasks, runs, cap, &model);
            println!("{}", words::bench_bound(&bound, cap));
            if agree != Some(bound.dollars) {
                println!("{}", words::bench_agree(bound.dollars));
                return Ok(ExitCode::from(WAITS));
            }
            let round = bench.run(&model, &effort, runs, cap, &|task, cell| {
                let spend = Spend { micros: cell.micros, input: cell.tokens, ..Spend::default() };
                // Сделанное дороже записи на доску: не записалось — прогон идёт дальше.
                if let Err(e) = board.reviewed("замер", spend, Timestamp::now()) {
                    eprintln!("расход не записан на доску: {e:#}");
                }
                let took = words::lasted(SignedDuration::from_secs(i64::try_from(cell.secs).unwrap_or_default()));
                let end = if cell.accepted { "принята" } else { "не принята" };
                println!("{}: {end}, {}, {took}", task.id, words::amount(&spend));
            })?;
            println!("{}", words::bench_table(&round, rounds.last()));
        }
        Command::Tidy { every: Some(n), .. } => {
            tidy::every(&Board::open(&root, &project)?, n)?;
            println!("{}", words::tidy_every(n));
        }
        Command::Tidy { dry_run: true, .. } => {
            let spots = tidy::fresh(tidy::scan(&project), &bd::list(&project)?, &[]);
            if spots.is_empty() {
                println!("{}", words::TIDY_NOTHING);
            }
            spots.iter().for_each(|s| println!("{}", plain(&words::spot(s))));
        }
        Command::Tidy { .. } => {
            let board = Board::open(&root, &project)?;
            let account = claude::account_from_env(&home);
            let claude = Claude { account, home, project, in_place: false, marks: None };
            tidy_up(&board, &claude, &|text| println!("{}", plain(text)))?;
        }
        Command::Clean { yes } => clean_cmd(&root, &home, &work::main_folder(&project), yes)?,
        Command::Revert { issue, base } => return undo(&root, &home, &project, &issue, &base),
        Command::Drop { issue } => {
            let board = Board::open(&root, &project)?;
            let id = find(&project, &issue)?;
            println!("{id}: {}", drop_task(&board, &id)?);
        }
        Command::Group { json, op } => group_cmd(&project, json, op)?,
        Command::Merge { issues, dry_run } => {
            let project = work::main_folder(&project);
            let board = Board::open(&root, &project)?;
            merge_cmd(&project, &accept::root(&home), &board, &issues, dry_run)?;
        }
        Command::Stop => {
            let board = Board::open(&root, &project)?;
            if board.running() {
                board.demand(&Demand::Stop)?;
                // Она прочтёт поручение после шага, а запуск сессии бывает долгим.
                for _ in 0..STOP_TRIES {
                    if !board.running() {
                        break;
                    }
                    thread::sleep(Duration::from_millis(200));
                }
                if board.running() {
                    println!("передано: очередь закончит шаг и остановится");
                    return Ok(ExitCode::SUCCESS);
                }
            }
            let _lock = board.lock()?;
            board.clear()?;
            println!("очередь забыта");
        }
        Command::Setup { json, accept, skills, force, prompt, apply, model, budget } => {
            let other = claude::account_from_env(&home);
            let account = other.clone().unwrap_or_else(|| home.join(".claude"));
            if accept {
                let done = setup::accept(&project)?;
                done.moved.iter().for_each(|name| println!("перенесён: {name}"));
                done.kept.iter().for_each(|name| println!("оставлен в .bdv/setup, такой файл уже есть: {name}"));
                if done.moved.is_empty() && done.kept.is_empty() {
                    println!("черновиков нет");
                }
                return Ok(ExitCode::SUCCESS);
            }
            if skills {
                let done = setup::install(&project, force)?;
                println!("{}", words::skills_installed(&done.placed, &done.kept));
                let shared =
                    setup::flow_skills(&project, &account).into_iter().filter(|f| f.kind == setup::Kind::SharedSkills);
                shared.for_each(|f| println!("{}\n  {}", f.what, f.how));
                return Ok(ExitCode::SUCCESS);
            }
            let report = setup_report(&project, &account);
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else if prompt {
                println!("{}", setup::prompt(&report, budget));
            } else if apply {
                return apply_setup(&project, &account, other.is_none(), &report, &model, budget);
            } else {
                show_setup(&report);
                println!("{}", words::withheld(&environ::withheld(&environ::added(&project))));
            }
            if !report.ready() {
                return Ok(ExitCode::FAILURE);
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// Папка проекта, в которой бы ни запустили: доска очереди названа по ней, и из подпапки видна
/// та же очередь. Ближайшая сверху с `.beads`, но не выше корня git; без неё — корень git;
/// вне git — эта папка.
fn project_root(here: &Path) -> PathBuf {
    let git = process::Command::new("git").arg("-C").arg(here).args(["rev-parse", "--show-toplevel"]).output();
    let top = git
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|top| PathBuf::from(top.trim_end()))
        .filter(|top| !top.as_os_str().is_empty());
    // Без git — эта папка как есть: выше неё может лежать чужое.
    let Some(top) = top else { return here.to_owned() };
    let beads = here.ancestors().take_while(|a| a.starts_with(&top)).find(|a| a.join(".beads").is_dir());
    beads.map_or(top, Path::to_owned)
}

/// Передаёт поручение очереди; если её никто не ведёт — она прочтёт его, когда продолжится.
fn pass(board: &Board, demand: &Demand) -> Result<()> {
    let engine = Engine::new(board.queue()?.context("очереди нет")?);
    match demand {
        Demand::Answer { issue, .. } => {
            ensure!(engine.takes_answer(issue), "{issue} ни о чём не спрашивает: ответ не передан")
        }
        Demand::Retry { issue } => {
            ensure!(engine.takes_retry(issue), "{issue} не отложена или ждёт ответа: вернуть нечего")
        }
        Demand::Check { issue } => {
            ensure!(engine.takes_recheck(issue), "{issue} не ждёт ни ответа, ни решения: проверять нечего")
        }
        _ => {}
    }
    board.demand(demand)?;
    println!(
        "{}",
        if board.running() {
            "передано очереди"
        } else {
            "записано; очередь стоит: bdvr resume"
        }
    );
    Ok(())
}

/// `how::revise` с нынешними файлами настроек; изменения печатаются.
fn revise(board: &Board, home: &Path, project: &Path, parallel: Option<u8>) -> Result<Option<(How, Vec<String>)>> {
    let (files, skipped) = config::layers(home, project);
    skipped.iter().for_each(|why| eprintln!("bdvr: {why}"));
    let revised = how::revise(board, parallel, &files)?;
    revised.iter().flat_map(|(_, said)| said).for_each(|line| println!("{line}"));
    Ok(revised)
}

/// `resume` идущей очереди: настройки и пределы — поручением ей.
fn pass_resume(board: &Board, home: &Path, project: &Path, parallel: Option<u8>, limits: Budget) -> Result<()> {
    let how = revise(board, home, project, parallel)?.map(|(how, _)| how);
    let Budget { budget, day_budget } = limits;
    let week_limit = how.as_ref().map(|h| h.week_limit);
    let patience = how.as_ref().map(|h| h.patience);
    let accept = how.as_ref().is_some_and(How::accepts);
    let (parallel, ask) = (how.as_ref().map(|h| h.parallel).or(parallel), how.map(|h| h.ask));
    board.demand(&Demand::Resume { parallel, ask, week_limit, patience, budget, day_budget, accept })
}

/// `bdvr config import`: то, чему есть ключ, — из файла bdv в файл человека. Заданное здесь не
/// затирается, поэтому повтор ничего не меняет.
fn import_bdv(home: &Path) -> Result<()> {
    let from = config::bdv(home);
    let text = match std::fs::read_to_string(&from) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            println!("{}", words::no_bdv(&from));
            return Ok(());
        }
        Err(e) => return Err(e).with_context(|| format!("не прочитать {}", from.display())),
    };
    let found = import::bdv(&text).map_err(|why| anyhow!("{}: {why}", from.display()))?;
    let path = config::person(home);
    let own = std::fs::read_to_string(&path).ok().map(|text| settings::layer(Origin::Person, &text).0);
    for (name, why) in &found.skipped {
        println!("{}", words::not_imported(name, why));
    }
    for import::Taken { from, entry, value } in found.taken {
        let set =
            own.as_ref().is_some_and(|own| settings::resolve(entry, std::slice::from_ref(own)).1 == Origin::Person);
        if set {
            println!("{}", words::not_imported(&from, &words::already_set(entry.key)));
        } else {
            let line = words::imported(entry.key, &value, &from);
            config::save(&path, entry, Some(value), true)?;
            println!("{line}");
        }
    }
    Ok(())
}

/// `bdvr config`: показать настройки или поменять одну в файле человека.
fn clean_cmd(root: &Path, home: &Path, project: &Path, yes: bool) -> Result<()> {
    let (layers, skipped) = config::layers(home, project);
    skipped.iter().for_each(|why| eprintln!("bdvr: {why}"));
    let value = |key| settings::find(key).ok().map(|e| settings::resolve(e, &layers).0);
    let named = value("queue.base").and_then(|v| v.text().map(str::to_owned));
    let log_days = value("queue.log_days").and_then(|v| v.int()).unwrap_or(settings::LOG_DAYS);
    // Как в `undo`: фильтры, подложенные после согласия, `git status` не выполнит.
    let dir = Board::place(root, project);
    let agreed = match dir.join("board.db").is_file() {
        true => Board::open(root, project)?.note::<Prints>(GIT)?,
        false => None,
    };
    let agreed = match agreed {
        Some(prints) => prints,
        None => work::git_prints(project)?,
    };
    let mut work =
        Work { project: project.to_owned(), into: String::new(), base: None, agreed: Some(Arc::new(agreed)) };
    let candidates: &[&str] = &[setup::BASE, "main", "master"];
    let candidates = named.as_deref().map_or_else(|| candidates.to_vec(), |n| vec![n]);
    for name in candidates {
        if work.has(name)? {
            work.base = Some(name.to_owned());
            break;
        }
    }
    let clean = Clean { work, root: root.to_owned(), log_days, now: Timestamp::now() };
    let found = clean.scan(&bd::list(project)?)?;
    if clean.work.base.is_none() {
        println!("{}", plain(&words::clean_no_base(named.as_deref())));
    }
    let kept = if yes {
        let done = clean.remove(&found.items, &bd::list(project)?, &|line| println!("{}", plain(line)))?;
        if done.count == 0 {
            println!("{}", words::CLEAN_NOTHING);
        } else {
            println!("{}", words::clean_freed(done.count, done.freed));
        }
        // Причины из списка `--yes` тоже называет.
        let mut kept = found.kept;
        done.kept.into_iter().for_each(|line| {
            if !kept.contains(&line) {
                kept.push(line);
            }
        });
        kept
    } else {
        if found.items.is_empty() {
            println!("{}", words::CLEAN_NOTHING);
        } else {
            println!("{}", words::CLEAN_FOUND);
            found.items.iter().for_each(|i| println!("  {}", plain(&i.line())));
            println!("{}", words::clean_total(found.items.len(), found.items.iter().map(|i| i.size).sum()));
        }
        found.kept
    };
    if !kept.is_empty() {
        println!("{}", words::CLEAN_KEPT);
        kept.iter().for_each(|line| println!("  {}", plain(line)));
    }
    Ok(())
}

fn config_cmd(home: &Path, project: &Path, key: Option<&str>, op: Option<ConfigOp>) -> Result<()> {
    let found = |key: &str| settings::find(key).map_err(|why| anyhow!(why));
    let save = |entry, value: Option<Value>, shared: bool| {
        let (files, _) = config::layers(home, project);
        if let Some(why) = settings::refusal(&files, entry, value.as_ref(), shared) {
            return Err(anyhow!(why));
        }
        let path = if shared { config::project(project)? } else { config::person(home) };
        config::save(&path, entry, value, !shared)
    };
    let changed = match op {
        Some(ConfigOp::Set { key, value, in_project }) => {
            let entry = found(&key)?;
            save(entry, Some(entry.parse(&value).map_err(|why| anyhow!(why))?), in_project)?;
            Some(entry)
        }
        Some(ConfigOp::Unset { key, in_project }) => {
            let entry = found(&key)?;
            save(entry, None, in_project)?;
            Some(entry)
        }
        Some(ConfigOp::Import) => return import_bdv(home),
        None => None,
    };
    let one = match changed {
        Some(entry) => Some(entry),
        None => key.map(found).transpose()?,
    };
    let (layers, skipped) = config::layers(home, project);
    skipped.iter().for_each(|why| eprintln!("bdvr: {why}"));
    let line = |entry| {
        let (value, origin) = settings::resolve(entry, &layers);
        words::setting(entry, &value, origin)
    };
    match one {
        Some(entry) => println!("{}", line(entry)),
        None => {
            let mut section = None;
            for entry in settings::TABLE {
                if section.replace(entry.section) != Some(entry.section) {
                    println!("{}", words::section(entry.section));
                }
                println!("  {}", line(entry));
            }
        }
    }
    Ok(())
}

/// Сроки проверок по настройкам, какие они сейчас: для команд мимо очереди.
fn checks_of(home: &Path, project: &Path) -> Checks {
    let (files, skipped) = config::layers(home, project);
    skipped.iter().for_each(|why| eprintln!("bdvr: {why}"));
    Checks::of(&files)
}

/// `bdvr accept`: отвечает агенту, который пишет или проходит проверки, поэтому по-английски.
fn accept_cmd(op: AcceptOp, home: &Path, project: &Path, here: &Path) -> Result<ExitCode> {
    use bdvr::accept::{Added, Answer};
    let root = accept::root(home);
    match op {
        AcceptOp::Add { issue, what, name, file } => {
            let issue = find(project, &issue)?;
            let script = match file {
                Some(f) => fs::read_to_string(&f).with_context(|| format!("cannot read {}", f.display()))?,
                None => std::io::read_to_string(std::io::stdin())?,
            };
            let minutes = checks_of(home, project).accept_minutes;
            let limit = finish::minutes(minutes);
            match accept::add(&root, project, &issue, name.as_deref(), &what, &script, here, limit)? {
                Added::Saved { check, tail } => println!("{}", words::accept_saved(&check.name, &tail)),
                Added::Proves => {
                    eprintln!("{}", words::ACCEPT_PROVES);
                    return Ok(ExitCode::FAILURE);
                }
                Added::Broken { code, tail } => {
                    eprintln!("{}", words::accept_broken(code, &tail, minutes));
                    return Ok(ExitCode::FAILURE);
                }
            }
        }
        AcceptOp::List { issue: None } => {
            let tasks = accept::tasks(&root, project);
            println!("{}", if tasks.is_empty() { "no checks".to_owned() } else { tasks.join("\n") });
        }
        AcceptOp::List { issue: Some(issue) } => {
            let checks = accept::list(&root, project, &find(project, &issue)?)?;
            if checks.is_empty() {
                println!("no checks");
            }
            for c in checks {
                let mark = if c.changed() { words::ACCEPT_CHANGED_MARK } else { "" };
                println!("{}  {}{mark}\n    {}", c.name, c.what, c.path.display());
            }
        }
        AcceptOp::Rm { issue, name } => {
            let n = accept::remove(&root, project, &find(project, &issue)?, name.as_deref())?;
            println!("removed: {n}");
        }
        AcceptOp::Run { issue } => {
            let issue = find(project, &issue)?;
            let checks = accept::list(&root, project, &issue)?;
            let env = [("BDV_TASK".to_owned(), bdvr::rules::task_branch(&issue))];
            let limit = finish::minutes(checks_of(home, project).accept_minutes);
            let (mut missing, mut broken, mut changed) = (Vec::new(), Vec::new(), Vec::new());
            for c in &checks {
                // Рядом с самой проверкой: папка своя, а не общая /tmp, где имя можно подложить заранее.
                let log = accept::dir(&root, project, &issue).join(format!(".{}.run.log", c.name));
                let answer = c.run(here, &environ::added(project), &env, &log, limit);
                let out = fs::read_to_string(&log).unwrap_or_default();
                let _ = fs::remove_file(&log);
                let tail: Vec<&str> = out.trim_end().lines().collect();
                let said = format!("- {}\n{}", c.what, tail[tail.len().saturating_sub(15)..].join("\n"));
                match answer? {
                    Answer::Works => {}
                    Answer::Missing => missing.push(said),
                    Answer::Broken(_) if c.changed() => changed.push(words::accept_changed(&c.name)),
                    Answer::Broken(_) => broken.push(said),
                }
            }
            // Совет свой у каждой беды: сломанную чинят настройкой папки, изменённую — только человек.
            if !changed.is_empty() {
                eprintln!("{}\n{}", words::ACCEPT_CHANGED_RUN, changed.join("\n"));
            }
            if !broken.is_empty() {
                eprintln!("{}\n{}", words::ACCEPT_BROKEN_RUN, broken.join("\n"));
            }
            if !changed.is_empty() || !broken.is_empty() {
                return Ok(ExitCode::from(4));
            }
            if !missing.is_empty() {
                eprintln!("{}\n{}", words::accept_missing(missing.len(), checks.len()), missing.join("\n"));
                return Ok(ExitCode::from(3));
            }
            println!("acceptance checks passed: {}", checks.len());
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// Задача по её номеру, можно коротко.
fn find(project: &Path, issue: &str) -> Result<String> {
    let forest = Forest::new(bd::list(project)?);
    Ok(forest.resolve(issue).with_context(|| format!("нет задачи {issue}"))?.to_owned())
}

/// Полные ID всех задач; одна неизвестная — отказ до любых изменений.
fn resolve_all(forest: &Forest, issues: &[String]) -> Result<Vec<String>> {
    issues.iter().map(|id| Ok(forest.resolve(id).with_context(|| format!("нет задачи {id}"))?.to_owned())).collect()
}

/// `bdvr group`: список групп, и сбор их по задачам. Метку пишет `bd label`, а имя проверяет `group`.
fn group_cmd(project: &Path, json: bool, op: Option<GroupOp>) -> Result<()> {
    let forest = Forest::new(bd::list(project)?);
    match op {
        None => {
            let sums = group::summaries(&forest);
            if json {
                println!("{}", serde_json::to_string_pretty(&sums)?);
            } else if sums.is_empty() {
                println!("{}", words::NO_GROUPS);
            } else {
                for s in &sums {
                    println!("{}", plain(&words::group_line(&s.name, s.closed, s.total, s.next.as_deref())));
                }
            }
        }
        Some(GroupOp::Add { name, issues }) => {
            group::check_name(&name)?;
            let ids = resolve_all(&forest, &issues)?;
            if !group::exists(&forest, &name) {
                println!("{}", plain(&words::group_created(&name)));
            }
            for id in &ids {
                bd::label(project, id, &group::label(&name))?;
                println!("{}", plain(&words::group_joined(id, &name)));
            }
        }
        Some(GroupOp::Remove { name, issues }) => {
            ensure!(group::exists(&forest, &name), words::group_missing(&name));
            let ids = resolve_all(&forest, &issues)?;
            let label = group::label(&name);
            for id in &ids {
                if forest.get(id).is_some_and(|x| x.labels.contains(&label)) {
                    bd::unlabel(project, id, &label)?;
                    println!("{}", plain(&words::group_left(id, &name)));
                } else {
                    println!("{}", plain(&words::group_not_member(id, &name)));
                }
            }
        }
        Some(GroupOp::Delete { name }) => {
            let label = group::label(&name);
            let tasks: Vec<&str> =
                forest.issues().filter(|x| x.labels.contains(&label)).map(|x| x.id.as_str()).collect();
            ensure!(!tasks.is_empty(), words::group_missing(&name));
            println!("{}", plain(&words::group_delete(&name, tasks.len())));
            for id in tasks {
                bd::unlabel(project, id, &label)?;
            }
        }
    }
    Ok(())
}

/// Взятые очередью: их сессии уже прочитали описание.
fn taken_by_queue(board: &Board) -> Result<HashSet<String>> {
    Ok(board.queue()?.map_or_else(HashSet::new, |q| {
        q.jobs.into_iter().map(|j| j.issue).chain(q.parked.into_iter().map(|p| p.issue)).collect()
    }))
}

/// `bdvr merge`: пары или объединение названных задач.
fn merge_cmd(project: &Path, checks: &Path, board: &Board, issues: &[String], dry_run: bool) -> Result<()> {
    let forest = Forest::new(bd::list(project)?);
    let taken = taken_by_queue(board)?;
    let Some((keep, others)) = issues.split_first() else {
        let pairs = merge::suggest(&forest, &taken);
        if pairs.is_empty() {
            println!("{}", words::NOTHING_TO_MERGE);
        }
        pairs.iter().for_each(|p| println!("{}", plain(&words::pair(p))));
        return Ok(());
    };
    let keep = resolve_all(&forest, std::slice::from_ref(keep))?.remove(0);
    let plan = merge::plan(&forest, &keep, &resolve_all(&forest, others)?, &taken)?;
    let tree = work::main_tree(project);
    // `counts` только читает, а `list` переносит проверки из bdv: для --dry-run это уже запись.
    let counts = accept::counts(checks, &tree);
    let folder = |id: &str| accept::dir(checks, &tree, id).file_name().map(|n| n.to_string_lossy().into_owned());
    let moved = plan.sources.iter().filter_map(|id| counts.get(&folder(id)?)).sum();
    if dry_run {
        if !plan.added.is_empty() {
            println!("{}\n", plain(plan.added.trim_start()));
        }
    } else {
        merge::apply(project, checks, &tree, &plan)?;
    }
    let changes = words::merge_changes(&plan, moved);
    if changes.is_empty() {
        println!("{}", words::ALREADY_MERGED);
    }
    changes.iter().for_each(|line| println!("{}", plain(line)));
    Ok(())
}

/// `bdvr report`: отвечает агенту, поэтому по-английски.
fn hand_in(root: &Path, project: &Path, issue: &str) -> Result<ExitCode> {
    let text = io::read_to_string(io::stdin()).context("cannot read the report from stdin")?;
    let report = match report::parse(&text, Timestamp::now()) {
        Ok(report) => report,
        Err(e) => {
            eprintln!("the report is not saved: {e}");
            return Ok(ExitCode::FAILURE);
        }
    };
    let id = find(project, issue)?;
    let board = Board::open(root, project)?;
    let queue = board.queue()?;
    // Отложенную сессию человек мог продолжить сам: очередь ждёт её и дальше.
    let led = queue.is_some_and(|q| q.job(&id).is_some() || q.parked.iter().any(|p| p.issue == id));
    if !led {
        eprintln!("the report is not saved: no queue is working on {id} now");
        return Ok(ExitCode::FAILURE);
    }
    // Вопрос живёт в комментариях задачи: там его видят человек, экран и ответ на него.
    if report.status == report::Status::Question && bd::question(project, &id)?.as_ref() != Some(&report.question) {
        bd::ask(project, &id, &report.question)?;
    }
    board.put(&report::note(&id), &report)?;
    println!("the report on {id} is saved: end your turn");
    Ok(ExitCode::SUCCESS)
}

/// Отчёт задачи, если он сдан последней её сессией.
fn handed_in(board: &Board, issue: &str) -> Result<Option<Report>> {
    let began = board.runs(Timestamp::UNIX_EPOCH)?.iter().rfind(|r| r.issue == issue && !r.side()).map(|r| r.started);
    let report: Option<Report> = board.note(&report::note(issue))?;
    Ok(report.filter(|r| began.is_none_or(|at| r.at >= at)))
}

/// `bdvr revert`: сначала ветка, потом доска и `bd`. Очередь может идти: ветку сдвигают, только
/// если её вершина прежняя.
fn undo(root: &Path, home: &Path, project: &Path, issue: &str, base: &str) -> Result<ExitCode> {
    let forest = Forest::new(bd::list(project)?);
    let id = forest.resolve(issue).with_context(|| format!("нет задачи {issue}"))?;
    let title = forest.get(id).map(|is| is.title.clone()).unwrap_or_default();
    let board = Board::open(root, project)?;
    // Отпечатка нет — за норму идёт то, что есть сейчас: команду дал сам человек. Подложенное
    // проверкой проекта уже не выполнится.
    let agreed = match board.note::<Prints>(GIT)? {
        Some(prints) => prints,
        None => work::git_prints(project)?,
    };
    let work = Work { project: project.to_owned(), into: base.to_owned(), base: None, agreed: Some(Arc::new(agreed)) };
    let mut spans: Vec<Span> = board.note(&revert::note(id))?.unwrap_or_default();
    let minutes = checks_of(home, project).task_minutes;
    let revert = Revert { work: &work, branch: base, issue: id, title: &title, logs: board.checks(id), minutes };
    let undock = |at: &Path| dock::clean(at, project).map(drop);
    let commit = match revert.run(&mut spans, &|text| println!("{text}"), &undock)? {
        Undo::Done { commit } => commit,
        Undo::Conflict { files } => {
            println!("{}", plain(&words::revert_conflict(base, &files)));
            return Ok(ExitCode::FAILURE);
        }
        Undo::Failed { code, tail } => {
            println!("{}", plain(&words::revert_failed(base, code, &tail, minutes)));
            return Ok(ExitCode::FAILURE);
        }
    };
    let said = words::reverted(base, &commit);
    println!("{id}: {said}");
    board.put(&revert::note(id), &spans).context("откат сделан, но не записан на доску")?;
    board.tell(Timestamp::now(), Some(id), &said)?;
    // Сначала метка: открытую без неё идущая очередь успела бы взять.
    bd::label(project, id, HUMAN_LABEL)
        .and_then(|()| if forest.get(id).is_some_and(Issue::closed) { bd::reopen(project, id) } else { Ok(()) })
        .and_then(|()| bd::comment(project, id, &words::revert_comment(base, &commit)))
        .with_context(|| format!("откат сделан, но задача {id} не открыта заново: {}", words::by_hand(id)))?;
    println!("{id}: снова открыта с меткой {HUMAN_LABEL}: очередь сама её не возьмёт");
    Ok(ExitCode::SUCCESS)
}

/// Убирает задачу из очереди или возвращает убранную; отвечает, что вышло.
fn drop_task(board: &Board, id: &str) -> Result<&'static str> {
    if board.running() {
        board.demand(&Demand::Drop { issue: id.to_owned() })?;
        return Ok("передано очереди");
    }
    let _lock = board.lock()?;
    let mut engine = Engine::new(board.queue()?.context("очереди нет")?);
    ensure!(engine.toggle_drop(id), "{id} сейчас делает агент");
    board.save(engine.queue())?;
    Ok(if engine.queue().dropped.contains(id) {
        "убрана из очереди"
    } else {
        "снова в очереди"
    })
}

fn in_background(project: &Path, board: &Board) -> Result<ExitCode> {
    if let Some((code, said)) = start_in_background(project, board)? {
        println!("{said}");
        return Ok(ExitCode::from(code));
    }
    println!("очередь идёт в фоне. Смотреть: bdvr, остановить: bdvr pause");
    Ok(ExitCode::SUCCESS)
}

/// Запускает `bdvr resume` отдельно от терминала и ждёт, пока он возьмёт очередь. Если он
/// сразу закончил, отдаёт его код и последние слова.
fn start_in_background(project: &Path, board: &Board) -> Result<Option<(u8, String)>> {
    let log = OpenOptions::new().create(true).append(true).open(board.log())?;
    let mut child = process::Command::new(std::env::current_exe()?)
        .arg("-C")
        .arg(project)
        .args(["resume", "--stay"])
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        // Своя группа: Ctrl+C в этом терминале очередь не тронет.
        .process_group(0)
        .spawn()
        .context("очередь не запустилась")?;
    // Замок виден и у процесса, который сейчас откажется, а первое чтение задач и сессий может
    // упасть и позже: ждём его выхода или первого слова в ленте.
    let since = Timestamp::now();
    let spoke = || board.events(None, 1).is_ok_and(|e| e.iter().any(|e| e.at >= since));
    for n in 0..DETACH_WAIT {
        if n >= 20 && spoke() {
            break;
        }
        thread::sleep(Duration::from_millis(100));
        if let Some(end) = child.try_wait()? {
            let said = fs::read_to_string(board.log()).unwrap_or_default();
            let code = end.code().and_then(|c| u8::try_from(c).ok()).unwrap_or(1);
            return Ok(Some((code, said.lines().last().unwrap_or("очередь ничего не сказала").to_owned())));
        }
    }
    Ok(None)
}

fn drive(mut engine: Engine, mut world: Real, how: &How, stay: bool) -> Result<ExitCode> {
    // Очередь могла стоять дни: за это время сменились стенд и зависимости.
    world.board.forget_proofs()?;
    world.save(engine.queue())?;
    if let Err(e) = world.close_landed(engine.queue()) {
        world.say(None, &format!("влитые, но не закрытые задачи не проверены: {e:#}"));
    }
    match world.sweep(None) {
        Ok(0) => {}
        Ok(gone) => world.say(None, &words::removed(gone)),
        Err(e) => world.say(None, &format!("законченные сессии не убраны из списка Claude: {e:#}")),
    }
    // Первый сигнал — доделать начатую проверку и выйти, второй — выйти сразу.
    for signal in [SIGINT, SIGTERM, SIGHUP] {
        signal_hook::flag::register_conditional_shutdown(signal, INTERRUPTED.into(), Arc::clone(&world.signal))?;
        signal_hook::flag::register(signal, Arc::clone(&world.signal))?;
    }
    let opt = Options {
        parallel: how.parallel.into(),
        ask: how.ask,
        alone: how.no_branch,
        pace: how.pace,
        week_limit: how.week_limit,
        cap: Cost { micros: u64::from(how.cap) * 1_000_000, tokens: u64::from(how.cap_tokens) * 1_000_000 },
        min_free: u64::from(how.min_free) * 1_000_000_000,
        fresh_above: how.fresh_above.map(|thousands| u64::from(thousands) * 1000),
        patience: how.patience,
        stay,
    };
    let outcome = match driver::run(&mut engine, &mut world, opt) {
        Ok(o) => o,
        Err(e) => {
            // Из фона об этом узнают только с доски.
            world.say(None, &format!("очередь упала: {e:#}"));
            // Проверка, оборванная между слиянием и закрытием, стоила бы ещё одной сессии.
            world.wind_down();
            return Err(e);
        }
    };
    show_queue(engine.queue(), true, &HashMap::new());
    Ok(match outcome {
        Outcome::Finished => {
            world.say(None, words::ALL_DONE);
            world.board.clear()?;
            ExitCode::SUCCESS
        }
        Outcome::Stopped => {
            world.wind_down();
            world.board.clear()?;
            ExitCode::SUCCESS
        }
        Outcome::Paused => {
            if stay && world.board.replaced() {
                world.say(None, words::LEFT_FOR_NEW);
            }
            ExitCode::from(WAITS)
        }
        Outcome::Interrupted => {
            world.wind_down();
            world.say(None, "очередь прервана; продолжить: bdvr resume");
            ExitCode::from(INTERRUPTED)
        }
    })
}

/// Перед первой сессией. Без своего скилла сессия начнётся, потратит деньги и ничего не сделает,
/// поэтому его нет вовсе — ошибка. Общая копия Claude Code важнее проектной [code.claude.com/docs/en/skills,
/// 23.12.2026]. Она на месте проектной или скилл отличается от вшитого — строка для ленты: очередь идёт
/// дальше, потому что человек мог сделать это нарочно. Чужую команду не проверяем:
/// она может быть встроенной в Claude Code.
fn skill_check(world: &Real) -> Result<Option<String>> {
    let Some(name) = light::own_skill(&world.prompt) else { return Ok(None) };
    let account = world.claude.account_dir();
    if light::has_command(&account, name) {
        return Ok(Some(words::skill_shared(name, &account)));
    }
    let file = setup::skill_file(name);
    let (now, branch) = match &world.work {
        Some(work) => {
            let from = work.source()?;
            (work.find(&from, &file)?, Some(from))
        }
        // Без веток сессия работает в самом проекте и видит незакоммиченное.
        None => (std::fs::read_to_string(world.claude.project.join(&file)).ok(), None),
    };
    let now = now.with_context(|| words::no_skill(name, branch.as_deref()))?;
    Ok(setup::skill_differs(name, &now).then(|| words::skill_drift(name)))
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
    let clashes = forest.clashes(&set);
    for row in set.0.iter().filter(|r| !r.closed) {
        let title = plain(forest.get(&row.id).map(|x| x.title.as_str()).unwrap_or_default());
        let why = forest.hold(&row.id).map(|h| format!("  — {}", words::hold(&h))).unwrap_or_default();
        let size = forest.get(&row.id).and_then(words::sizing);
        let size = size.map(|said| format!("  — {said}")).unwrap_or_default();
        let shared = clashes.get(&row.id).map(|h| format!("  — {} (при --parallel от 2)", words::hold(h)));
        let shared = shared.unwrap_or_default();
        println!("{} {}  {title}{why}{shared}{size}", if row.ready { "▶" } else { "⊘" }, row.id);
    }
    for line in put_off(forest, target) {
        println!("{line}");
    }
    println!("закрыто {} из {}", set.closed(), set.0.len());
    Ok(())
}

fn check_cmd(root: &Path, project: &Path, target: &TargetArgs, json: bool) -> Result<ExitCode> {
    let forest = Forest::new(bd::list(project)?);
    // Доска одна на проект, из какой бы рабочей копии ни звали.
    let taken = taken_by_queue(&Board::open(root, &work::main_folder(project))?)?;
    let tracked = places::tracked(project);
    let problems = check::check(&forest, &target.resolve(&forest)?, &taken, &tracked).context("нет такой цели")?;
    let ok = !problems.iter().any(|p| p.kind.error());
    if json {
        let listed: Vec<_> = problems
            .iter()
            .map(|p| {
                let level = if p.kind.error() { "error" } else { "warning" };
                let message = words::lack(p.kind).0;
                let mut listed = serde_json::json!({"kind": p.kind, "level": level, "ids": p.ids, "message": message});
                if let Some(path) = &p.path {
                    listed["path"] = path.as_str().into();
                }
                if let (Some(reason), [keep, other]) = (&p.reason, &p.ids[..]) {
                    listed["reason"] = words::pair_reason(keep, other, reason).into();
                    listed["command"] = words::merge_preview(keep, other).into();
                }
                listed
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&serde_json::json!({"ok": ok, "problems": listed}))?);
    } else {
        for p in &problems {
            println!("{}", plain(&words::problem(p)));
        }
        println!("{}", words::verdict(ok));
    }
    Ok(if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

fn show_clashes(forest: &Forest, target: &Target) {
    let set = forest.set(target).unwrap_or_default();
    let clashes = forest.clashes(&set);
    for row in &set.0 {
        if let Some(hold) = clashes.get(&row.id) {
            println!("⊘ {}  — {}", row.id, words::hold(hold));
        }
    }
}

/// Открытые задачи цели, в которых критериев больше, чем на одну сессию.
fn oversized<'a>(forest: &'a Forest, target: &Target) -> Vec<(&'a str, usize)> {
    let rows = forest.set(target).map(|s| s.0).unwrap_or_default();
    let tasks = rows.iter().filter_map(|r| forest.get(&r.id));
    tasks.filter_map(|is| Some((is.id.as_str(), rate::oversized(is)?))).collect()
}

/// Отложенное в эпике или группе: в наборе его нет, а без этих строк молчание читалось бы как
/// «всё готово». У всего проекта отложенного бывает много, и оно ему не мешает.
fn put_off(forest: &Forest, target: &Target) -> Vec<String> {
    let mut out: Vec<String> = match target {
        Target::Epic(top) => deferred_epic(forest, top).into_iter().collect(),
        Target::Group(_) => Vec::new(),
        Target::Project => return Vec::new(),
    };
    for id in forest.put_off(target) {
        let why = forest.hold(id).map(|h| words::hold(&h)).unwrap_or_default();
        let title = plain(forest.get(id).map(|x| x.title.as_str()).unwrap_or_default());
        out.push(format!("‖ {id}  {title}  — {why}"));
    }
    out
}

/// Эпик отложен сам или вместе с тем, в чём лежит: очередь не возьмёт ничего из него.
fn deferred_epic(forest: &Forest, top: &str) -> Option<String> {
    let h = forest.hold(top)?;
    let whose = match &h {
        Hold::Deferred(whose) => whose,
        // `bd undefer` вернул бы её без чужой работы: слияние доделывает сама команда.
        Hold::Merging(..) => return Some(format!("{top}: {}", words::hold(&h))),
        _ => return None,
    };
    let back = whose.as_deref().unwrap_or(top);
    Some(format!("{top}: {} — очередь не возьмёт из него ничего. Вернуть: bd undefer {back}", words::hold(&h)))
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
    if let Some(report) = issue.map(|id| handed_in(board, id)).transpose()?.flatten() {
        println!("\nАгент в конце: {}", plain(&report.text()));
    } else if let Some(run) =
        board.runs(Timestamp::UNIX_EPOCH)?.iter().rfind(|r| Some(r.issue.as_str()) == issue && !r.side())
        && !run.total.report.is_empty()
    {
        println!("\nАгент в конце: {}", plain(&run.total.report));
    }
    Ok(())
}

fn show_flaky(board: &Board) -> Result<()> {
    let all = board.flaky()?;
    if all.is_empty() {
        println!("нестабильных проверок не было");
    }
    for f in all {
        println!("{}  {}", f.at.to_zoned_datetime(TimeZone::system()).strftime("%d.%m %H:%M"), f.issue);
        f.tail.lines().for_each(|l| println!("    {}", plain(l)));
    }
    Ok(())
}

/// Сессии задачи или всех задач. Итог обновляется из журнала, если сессия не закончена или разбора
/// у неё ещё нет.
fn spent(board: &Board, claude: &Claude, issue: Option<&str>) -> Result<Vec<Run>> {
    let runs = || -> Result<Vec<Run>> {
        let mut all = board.runs(Timestamp::UNIX_EPOCH)?;
        all.retain(|r| issue.is_none_or(|i| r.issue == i));
        Ok(all)
    };
    // Разбор без токенов, ходов или назначений записан прежней версией.
    let stale = |r: &&Run| {
        let s = &r.total.study;
        !r.side() && (r.ended.is_none() || s.all.tokens == 0 || s.turns.is_empty() || s.purposes.is_empty())
    };
    for r in runs()?.iter().filter(stale) {
        measure(board, claude, &r.session, None)?;
    }
    runs()
}

/// На что ушли запросы каждой сессии задачи.
fn show_study(board: &Board, claude: &Claude, issue: &str) -> Result<()> {
    let runs = spent(board, claude, Some(issue))?;
    ensure!(!runs.is_empty(), "{issue}: сессий из очереди не было");
    let going = going(board.queue()?.as_ref(), &runs, issue);
    let sum: Sum = runs.iter().collect();
    println!("{}", words::summary(issue, took(&sum, going), &sum));
    for r in runs.iter().filter(|r| !r.side()) {
        println!("сессия {} · {} · {}", r.session, plain(&r.total.model), words::amount(&r.total.spend));
        for line in words::study(&r.total) {
            println!("  {}", plain(&line));
        }
    }
    let looks: Vec<_> = runs.iter().filter(|r| r.review()).collect();
    if !looks.is_empty() {
        let all: Sum = looks.iter().copied().collect();
        println!("ревью: {}, {}", looks.len(), words::amount(&all.spend));
    }
    for e in board.events(Some(issue), u32::MAX)? {
        if let Some(why) = e.text.strip_prefix(words::RETURNED) {
            println!("возврат от очереди: {}", plain(why.lines().next().unwrap_or_default()));
        }
    }
    Ok(())
}

/// Задачу ещё делают. Сессию забытой очереди никто не закрыл, но и ждать её нечего.
fn going(queue: Option<&Queue>, runs: &[Run], issue: &str) -> bool {
    queue.is_some_and(|q| q.job(issue).is_some() || q.parked(issue).is_some())
        && runs.iter().any(|r| r.issue == issue && !r.side() && r.ended.is_none())
}

/// Время задачи: у идущей — до этой минуты; `None` — конец неизвестен.
fn took(sum: &Sum, going: bool) -> Option<SignedDuration> {
    let to = if going { Some(Timestamp::now()) } else { sum.to };
    Some(to?.duration_since(sum.from?))
}

/// Расход задач: строка на задачу и итог.
fn show_spend(board: &Board, claude: &Claude) -> Result<()> {
    let runs = spent(board, claude, None)?;
    let queue = board.queue()?;
    let mut issues: Vec<&str> = Vec::new();
    for r in &runs {
        if !issues.contains(&r.issue.as_str()) {
            issues.push(&r.issue);
        }
    }
    let mut rows = Vec::new();
    let mut time = SignedDuration::ZERO;
    for issue in issues {
        let own = || runs.iter().filter(|r| r.issue == issue);
        let sum: Sum = own().collect();
        let going = going(queue.as_ref(), &runs, issue);
        let took = took(&sum, going);
        time += took.unwrap_or_default();
        let mut models: Vec<String> = Vec::new();
        for r in own().filter(|r| !r.side() && !r.total.model.is_empty()) {
            let model = plain(&r.total.model);
            if !models.contains(&model) {
                models.push(model);
            }
        }
        // У оценки задачи своей нет: одна сессия на все.
        let rating = own().all(Run::rating);
        let name = if rating { "оценка задач" } else { issue };
        let model = match models.join(", ") {
            none if none.is_empty() && own().any(|r| !r.side()) => "журнала нет".into(),
            all => all,
        };
        rows.push(words::row(name, took, going, &sum, &model));
    }
    let all: Sum = runs.iter().collect();
    println!("{}", words::table_head());
    for row in rows {
        println!("{row}");
    }
    println!("{}", words::row("всего", Some(time), false, &all, &format!("сессий {}", runs.len())));
    println!();
    for line in words::levels(&summary::by_level(board)?) {
        println!("{line}");
    }
    let parts = [
        words::returns(&summary::returns(board)?),
        words::models(&summary::by_model(board)?),
        words::purposes(&summary::by_purpose(board)?),
    ];
    for part in parts.iter().filter(|p| !p.is_empty()) {
        println!();
        part.iter().for_each(|line| println!("{}", plain(line)));
    }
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

fn show_sessions(board: &Board, home: &Path, project: PathBuf, json: bool) -> Result<()> {
    let issues = bd::list(&project)?;
    let queue = board.queue()?;
    let runs = board.runs(Timestamp::UNIX_EPOCH)?;
    let started = runs.into_iter().filter(|r| !r.side()).map(|r| (r.session, r.issue)).collect();
    let account = claude::account_from_env(home);
    let claude = Claude { account, home: home.to_owned(), project, in_place: false, marks: None };
    let known = sessions::Known { issues: &issues, queue: queue.as_ref(), started, marks: board.dir() };
    // Не прочитались комментарии — о вопросе не знаем: сессия остаётся «закончила».
    let asked = |id: &str| matches!(bd::question(&claude.project, id), Ok(Some(_)));
    let all = sessions::overview(&claude, &known, Timestamp::now(), asked);
    println!("{}", if json { serde_json::to_string_pretty(&all)? } else { plain(&words::sessions(&all)) });
    Ok(())
}

/// `status --json`: очередь с доски и то, чего на доске нет.
#[derive(serde::Serialize)]
struct Said<'a> {
    #[serde(flatten)]
    queue: &'a Queue,
    outdated: bool,
    delayed: Vec<Delay>,
}

/// Строка о каждой задаче в работе: сколько идёт, что делается и когда агент писал в журнал.
fn live(board: &Board, claude: &Claude, q: &Queue) -> Result<HashMap<String, String>> {
    let now = Timestamp::now();
    let runs = board.runs(Timestamp::UNIX_EPOCH)?;
    let sleeps: Vec<Sleep> = board.note(spans::SLEEPS)?.unwrap_or_default();
    let running = board.running();
    let mut out = HashMap::new();
    for job in &q.jobs {
        let mut journal = Journal::default();
        let full = job.session.as_deref().and_then(|s| claude.full_id(s));
        let pulse = full.and_then(|full| {
            journal.read(&claude.account_dir(), &full);
            journal.pulse_after(stop::read(board.dir(), &full).as_ref())
        });
        let own = runs.iter().filter(|r| r.issue == job.issue && !r.side());
        let from = own.map(|r| r.started).min().unwrap_or(job.since);
        let marks: Vec<Mark> = board.note(&spans::note(&job.issue))?.unwrap_or_default();
        let asleep = spans::asleep(&sleeps, from, now);
        let quiet = journal.active().map(|at| now.duration_since(at) - spans::asleep(&sleeps, at, now));
        let said = words::live(&words::Live {
            time: now.duration_since(from) - asleep - spans::split(&marks, &sleeps, from, now).closed,
            asleep,
            phase: marks.last().filter(|_| running).map(|m| m.phase),
            quiet,
            handed: pulse.as_ref().is_some_and(|p| p.ready),
            ended: pulse.as_ref().is_some_and(|p| p.ended),
            doing: &plain(journal.doing()),
        });
        out.insert(job.issue.clone(), said);
    }
    Ok(out)
}

fn show_queue(q: &Queue, running: bool, live: &HashMap<String, String>) {
    for p in &q.parked {
        println!("{}: {}", p.issue, plain(&words::parked(p)));
    }
    for j in &q.jobs {
        let state = if j.stopped { "остановлена" } else { "в работе" };
        let more = live.get(&j.issue).map(|l| format!(" · {l}")).unwrap_or_default();
        println!("{}: {state}, сессия {}{more}", j.issue, j.session.as_deref().unwrap_or("—"));
    }
    if !q.done.is_empty() {
        println!("сделано: {}", q.done.join(", "));
    }
    match &q.pause {
        None if running => {}
        Some(why @ Pause::Budget { .. }) => println!("{}", words::pause(why)),
        _ if !running && q.moving() => println!("{}. Продолжить: bdvr resume", words::NOBODY),
        None => println!("{}. Продолжить: bdvr resume", words::NOBODY),
        Some(why) if q.moving() => println!("новых задач не берёт, начатые доводит: {}", words::pause(why)),
        Some(why) => println!("очередь стоит: {}", words::pause(why)),
    }
}

fn wait(board: &Board, timeout: Option<u32>) -> Result<ExitCode> {
    let since = Timestamp::now();
    let deadline = timeout.map(|minutes| Instant::now() + Duration::from_secs(u64::from(minutes) * 60));
    let mut seen = false;
    // Что ждало человека в прошлый раз.
    let mut before = None;
    loop {
        let Some(queue) = board.queue()? else {
            ensure!(seen, "очереди нет");
            let done = board.events(None, LOG)?.iter().any(|e| e.at >= since && e.text == words::ALL_DONE);
            ensure!(done, "очереди нет: её забыли раньше, чем она всё сделала");
            println!("{}", words::ALL_DONE);
            return Ok(ExitCode::SUCCESS);
        };
        seen = true;
        let demands: Vec<Demand> = board.demands()?.into_iter().map(|(_, d)| d).collect();
        let told: HashSet<&str> = demands
            .iter()
            .filter_map(|d| match d {
                Demand::Retry { issue } | Demand::Check { issue } | Demand::Drop { issue } => Some(issue.as_str()),
                Demand::Answer { issue, .. } => Some(issue.as_str()),
                Demand::Pause | Demand::Resume { .. } | Demand::Stop => None,
            })
            .collect();
        let led = board.running();
        let mut needs = queue.needs(led, &told);
        // Эти поручения очередь вот-вот прочтёт и пойдёт дальше или забудется.
        if led && demands.iter().any(|d| matches!(d, Demand::Resume { .. } | Demand::Stop)) {
            (needs.stands, needs.tasks) = (false, Vec::new());
        }
        let last = board.events(None, 1)?.pop().map(|e| e.text);
        let late = deadline.is_some_and(|d| Instant::now() >= d);
        let now = (needs.stands || !needs.tasks.is_empty())
            .then(|| words::waited(&needs.tasks, needs.stands, queue.pause.as_ref(), last.as_deref()));
        if let Some(said) = &now
            && (late || before == now)
        {
            println!("{}", plain(said));
            return Ok(ExitCode::from(WAITS));
        }
        if late {
            let working: Vec<&str> = queue.jobs.iter().map(|j| j.issue.as_str()).collect();
            println!("{}", plain(&words::still_going(&working, queue.done.len(), last.as_deref())));
            return Ok(ExitCode::from(STILL_GOING));
        }
        before = now;
        thread::sleep(WAIT_EVERY);
    }
}

/// Сколько лимита потрачено и сколько его прошло по времени.
fn show_limits(board: &Board) -> Result<()> {
    let Some((at, limits)) = board.note::<(Timestamp, Limits)>(LIMITS)? else { return Ok(()) };
    let now = Timestamp::now();
    let age = now.duration_since(at);
    let old = if age >= STALE { format!(", {}", words::stale(age)) } else { String::new() };
    let week_limit = board.note::<How>(how::KEY)?.map_or(bdvr::settings::WEEK_LIMIT, |how| how.week_limit);
    for w in limits.0.iter().filter(|w| w.resets > now) {
        let limit =
            if w.span == bdvr::pace::Span::Week { format!(", предел {week_limit}%") } else { String::new() };
        println!(
            "лимит «{}»: {:.0}% потрачено{limit}, {:.0}% времени прошло, сброс {} (на {}){old}",
            w.name(),
            w.used,
            w.line(now),
            words::clock(w.resets),
            words::clock(at)
        );
    }
    Ok(())
}

/// Что приходит из потока проверки.
enum News {
    Said {
        issue: Option<String>,
        text: String,
    },
    /// Во что обошлось ревью.
    Reviewed {
        name: String,
        spend: Spend,
    },
    Done {
        issue: String,
        result: Result<(), Flaw>,
    },
    /// Прогон и ревью всего сделанного закончились.
    Whole(Result<Whole>),
}

/// Прогон, ревью и слияние всего сделанного.
#[derive(Default)]
enum Final {
    #[default]
    Ahead,
    Goes,
    /// С вершиной общей ветки, на которой он шёл: `None` — её не прочесть, тогда верим ответу.
    Over(Result<Whole>, Option<String>),
    /// Ревью помешал лимит или сбой: начать снова в это время.
    Later(Timestamp),
}

/// Кладёт закрытые задачи в набор для сравнения. Исходный коммит — с которого их влила очередь.
fn bench_add(bench: &Bench, board: &Board, checks: &Path, ids: &[String]) -> Result<ExitCode> {
    let forest = Forest::new(bd::list(&bench.claude.project)?);
    let mut code = ExitCode::SUCCESS;
    for id in ids {
        let id = forest.resolve(id).with_context(|| format!("нет задачи {id}"))?;
        let is = forest.get(id).with_context(|| format!("нет задачи {id}"))?;
        let added = (|| {
            ensure!(is.closed(), "{id}: ещё не сделана");
            let spans: Vec<Span> = board.note(&revert::note(id))?.unwrap_or_default();
            let first = spans.first().with_context(|| format!("{id}: на доске нет границ её работы"))?;
            bench.add(is, &first.from, checks)
        })();
        match added {
            Ok(n) => println!("{id}: в наборе, проверок {n}"),
            Err(e) => {
                println!("{}", plain(&format!("{e:#}")));
                code = ExitCode::FAILURE;
            }
        }
    }
    Ok(code)
}

/// Уборка: скрипт находит места, модель выбирает, задачи ждут человека.
fn tidy_up(board: &Board, claude: &Claude, say: &dyn Fn(&str)) -> Result<()> {
    let issues = bd::list(&claude.project)?;
    let working: Vec<String> = board.queue()?.iter().flat_map(|q| &q.jobs).map(|j| j.issue.clone()).collect();
    let spots = tidy::fresh(tidy::scan(&claude.project), &issues, &working);
    let defects = tidy::defects(board)?;
    if spots.is_empty() && defects.is_empty() {
        say(words::TIDY_NOTHING);
        return Ok(());
    }
    let mark = format!("{:x}", Timestamp::now().as_nanosecond());
    let Reply { answer, spend, .. } = claude.ask(&Question {
        prompt: tidy::prompt(&spots, &defects, &mark),
        schema: tidy::SCHEMA,
        model: tidy::MODEL,
        effort: tidy::EFFORT,
        stranger: Some((&claude.project, tidy::BUDGET)),
    })?;
    board.reviewed("уборка", spend, Timestamp::now())?;
    say(&format!("уборка: {}", words::amount(&spend)));
    let chores = tidy::choose(answer.map_err(|e| anyhow!("{e}"))?, &spots, &defects)?;
    let mut ids = Vec::new();
    for chore in &chores {
        let id = bd::found(&claude.project, None, &chore.title, &chore.text)?;
        bd::label(&claude.project, &id, &format!("{GROUP_PREFIX}{}", tidy::GROUP))?;
        let used: Vec<_> = chore.defects.iter().map(|i| &defects[*i]).collect();
        tidy::ruled(board, &used)?;
        say(&format!("заведена {id}: {}", chore.title));
        ids.push(id);
    }
    say(&if ids.is_empty() { words::TIDY_NONE.to_owned() } else { words::tidied(&ids) });
    Ok(())
}

/// Срок по часам; в отладочной сборке, которую гоняют тесты, — вчетверо короче. Меньше нельзя: под
/// нагрузкой поддельная сессия не успела бы отметить конец хода.
fn brief(d: SignedDuration) -> SignedDuration {
    if cfg!(debug_assertions) { d / 4 } else { d }
}

fn close_task(project: &Path, issue: &str) -> Result<()> {
    let mut closed = bd::close(project, issue);
    for _ in 0..CLOSE_TRIES {
        if closed.is_ok() {
            break;
        }
        // Базу на мгновение могла занять другая сессия.
        thread::sleep(brief(SignedDuration::from_secs(2)).unsigned_abs());
        closed = bd::close(project, issue);
    }
    closed
}

/// Дописывает тем, кто ждал задачу, что она сделала и где; отдаёт, кому дописал. Повтор не
/// дублирует записку.
fn hand_over(project: &Path, board: &Board, issue: &str, report: &str) -> Result<Vec<String>> {
    let forest = Forest::new(bd::list(project)?);
    let title = forest.get(issue).map(|x| x.title.clone()).unwrap_or_default();
    let Some(note) = handoff::note(issue, &title, report, &board.touched(issue)) else { return Ok(Vec::new()) };
    let mut told = Vec::new();
    for heir in handoff::heirs(&forest, issue) {
        if forest.get(heir).is_some_and(|x| x.notes.contains(&handoff::mark(issue))) {
            continue;
        }
        bd::append_notes(project, heir, &note)?;
        told.push(heir.to_owned());
    }
    Ok(told)
}

/// Руки проверки, которая идёт в своём потоке.
struct Hands {
    claude: Claude,
    /// Задача; у конца группы её нет.
    issue: Option<String>,
    /// Имя задачи, эпика или группы — для записей о расходе и прошедших проверках.
    name: String,
    news: Sender<News>,
    /// Своя связь с доской: записи о прошедших проверках нужны прямо посреди проверки.
    board: Arc<Mutex<Board>>,
    /// В чьих пределах прошедшую проверку не повторяют.
    epic: String,
    /// Общая ветка; пусто — её нет.
    into: String,
}

impl Hands {
    /// Заводит отложенную задачу о проверке, которая мигнула в третий раз. Доска всё это время
    /// занята: иначе две проверки, упавшие разом, завели бы по задаче.
    fn unstable(&self, board: &Board) -> Result<()> {
        let all = board.flaky()?;
        if flaky::repeated(&all, |_| None).is_none() {
            return Ok(());
        }
        let forest = Forest::new(bd::list(&self.claude.project)?);
        // После закрытой задачи счёт начинается заново.
        let since = |key: &str| {
            let id = board.note::<String>(&flaky::note(key)).ok().flatten()?;
            // Удалённую человек, значит, заводить не хотел.
            let closed = forest.get(&id).filter(|is| is.closed()).and_then(|is| is.closed_at);
            Some(closed.unwrap_or(Timestamp::MAX))
        };
        let Some(repeat) = flaky::repeated(&all, since) else { return Ok(()) };
        let (title, text) = words::unstable_task(&repeat);
        let id = bd::found(&self.claude.project, self.issue.as_deref(), &title, &text)?;
        board.put(&flaky::note(&repeat.key), &id)?;
        self.say(&format!("проверка мигнула уже раз: {}. Отложена в {id}: {title}", repeat.seen.len()));
        Ok(())
    }
}

impl Outside for Hands {
    fn say(&self, text: &str) {
        // Очередь уже закрылась — сказать некому.
        let _ = self.news.send(News::Said { issue: self.issue.clone(), text: text.to_owned() });
    }

    fn close(&self, issue: &str) -> Result<()> {
        close_task(&self.claude.project, issue)
    }

    fn undock(&self, copy: &Path) -> Result<Vec<String>> {
        dock::clean(copy, &self.claude.project)
    }

    fn review(&self, look: &Look) -> Result<Seen, Blind> {
        // Из переписки нужны решения: остальное в комментариях — рассказ автора о своей работе.
        let said = |is: &Issue| {
            let all = bd::comments(&self.claude.project, &is.id).unwrap_or_default();
            all.into_iter().filter(|c| bd::decides(c)).collect()
        };
        // Время до наносекунды заранее не угадать, а больше от этого слова ничего не нужно.
        let mark = format!("{:x}", Timestamp::now().as_nanosecond());
        let board = || self.board.lock().unwrap_or_else(PoisonError::into_inner);
        let tight = review::tight(&self.name);
        // Прошлому ревью этой работы предела не хватило, а человек вернул очередь: это согласие на полный.
        let limit = match board().note::<bool>(&tight) {
            Ok(Some(true)) => look.rules.budget,
            _ => review::budget(&look.diff, look.rules),
        };
        let question = Question {
            prompt: review::prompt(look, said, &mark),
            schema: review::SCHEMA,
            model: &look.rules.model,
            effort: if look.fixes.is_some() { &look.rules.fixes_effort } else { &look.rules.effort },
            stranger: Some((look.copy, &limit.to_string())),
        };
        // Без ответа неизвестно, сколько потрачено: сам по себе такой запрос не повторяется.
        let lost = |e: anyhow::Error| Blind::Lost(format!("{e:#}"));
        let Reply { answer, spend, lasting } = self.claude.ask(&question).map_err(lost)?;
        let cost = dollars(spend.micros);
        let _ = self.news.send(News::Reviewed { name: self.name.clone(), spend });
        match answer {
            Ok(answer) => {
                let found = review::parse(answer).map_err(lost)?;
                let board = board();
                let _ = board.put(&tight, &false);
                if let Err(e) = tidy::remember(&board, &self.name, &found.findings, Timestamp::now()) {
                    self.say(&format!("находки ревью не записаны для уборки: {e:#}"));
                }
                Ok(Seen { found, cost })
            }
            // Лимит и сбой проходят сами, а потраченное впустую повторять без человека нельзя.
            Err(error) if !lasting && cost == 0.0 || error.contains("resets ") => Err(Blind::Later(error)),
            Err(_) if limit < look.rules.budget && cost >= f64::from(limit) * 0.9 => {
                let saved = board().put(&tight, &true);
                Err(Blind::Lost(words::review_tight(limit, saved.ok().map(|()| look.rules.budget))))
            }
            Err(error) => Err(Blind::Lost(error)),
        }
    }

    fn found(&self, f: &Finding) -> Result<String> {
        let text = words::old_defect(f);
        bd::found(&self.claude.project, self.issue.as_deref(), &words::title(&f.what), &text)
    }

    // Не прочиталось или не записалось — проверка просто запустится ещё раз.
    fn proven(&self, proof: &Proof) -> Option<String> {
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        board.proven(&self.epic, proof).ok().flatten()
    }

    fn prove(&self, proof: &Proof, passed: bool) {
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = board.prove(&self.epic, proof, &self.name, passed);
    }

    fn flaky(&self, tail: &str) {
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        let one = Flaky { at: Timestamp::now(), issue: self.name.clone(), tail: tail.to_owned() };
        if let Err(e) = board.add_flaky(&one).and_then(|()| self.unstable(&board)) {
            self.say(&format!("нестабильная проверка не записана: {e:#}"));
        }
    }

    fn flakes(&self) -> Vec<Flaky> {
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        board.flaky().unwrap_or_default()
    }

    fn reseal(&self, prints: &Prints) {
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        // Не записалось — очередь спросит о тех же проверках ещё раз.
        if let Err(e) = board.put(&sealed_note(&self.name), &Some(prints)) {
            self.say(&format!("отпечатки проверок не записаны: {e:#}"));
        }
    }

    fn reseal_git(&self, prints: &Prints) {
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        if let Err(e) = board.put(GIT, prints) {
            self.say(&format!("отпечатки .git не записаны: {e:#}"));
        }
    }

    fn forwarded(&self, range: Range) {
        let mut ranges = self.ranges();
        ranges.push(range.clone());
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(issue) = &self.issue {
            let key = revert::note(issue);
            let spans = board.note::<Vec<Span>>(&key).map(Option::unwrap_or_default);
            let saved = spans.and_then(|mut spans| {
                spans.push(Span { from: range.0, to: range.1, undone: None });
                board.put(&key, &spans)
            });
            if let Err(e) = saved {
                self.say(&format!("границы её работы не записаны, bdvr revert её не откатит: {e:#}"));
            }
        }
        // Не записалось — очередь лишний раз спросит о хуках из этого слияния.
        if let Err(e) = board.put(&forwarded_note(&self.into), &ranges) {
            self.say(&format!("влитое не записано: {e:#}"));
        }
    }

    fn landed(&self, base: &str, range: Range) {
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        let one = digest::Landed { at: Timestamp::now(), name: self.name.clone(), base: base.to_owned(), range };
        if let Err(e) = digest::landed(&board, one) {
            self.say(&format!("слияние не записано для сводки: {e:#}"));
        }
    }

    fn accepted(&self, lines: &[String], at: &str) -> Result<()> {
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        let key = ending::accepted_note(&self.name);
        // Открытая заново задача приносит новые строки к прежним, ещё не просмотренным.
        // Не записанное ревью не увидит: ошибка останавливает слияние.
        let mut all: Vec<(String, String)> = board.note(&key)?.unwrap_or_default();
        for line in lines {
            let record = (at.to_owned(), line.clone());
            if !all.contains(&record) {
                all.push(record);
            }
        }
        board.put(&key, &all)?;
        Ok(())
    }

    fn overlapped(&self, files: &str, at: &str) -> Result<()> {
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        let key = ending::overlap_note(&self.name);
        let mut all: Vec<(String, String)> = board.note(&key)?.unwrap_or_default();
        let record = (at.to_owned(), files.to_owned());
        if !all.contains(&record) {
            all.push(record);
            board.put(&key, &all)?;
        }
        Ok(())
    }

    fn look(&self, places: &[Place], range: Range) {
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        let one = digest::Look { at: Timestamp::now(), name: self.name.clone(), places: places.to_vec(), range };
        if let Err(e) = digest::look(&board, one) {
            self.say(&format!("что прочесть, не записано для сводки: {e:#}"));
        }
    }

    fn ranges(&self) -> Vec<Range> {
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        board.note(&forwarded_note(&self.into)).ok().flatten().unwrap_or_default()
    }
}

/// Настоящий мир: bd, claude и диск.
struct Real {
    claude: Claude,
    board: Board,
    proofs: Arc<Mutex<Board>>,
    target: Target,
    prompt: String,
    rule: String,
    /// Модель, которую назвал человек.
    model: Option<String>,
    /// `run --effort`: уровень всех сессий; `None` — по настройкам уровней.
    effort: Option<String>,
    /// `run --advisor`.
    advisor: Option<String>,
    /// Что Claude Code уже ответил о советниках: принимает ли.
    advisors: HashMap<String, bool>,
    /// Настройки выбора по сложности.
    picks: Picks,
    /// Оценить сложность не вышло: второй раз не спрашиваем.
    unrated: bool,
    /// Оценки, полученные после последнего чтения задач: в прочитанном меток ещё нет.
    rated: HashMap<String, Rated>,
    /// Журналы сессий с их полными id.
    journals: HashMap<String, (String, Journal)>,
    /// Цена каждой сессии, уже записанная на доску.
    priced: HashMap<String, (u64, u64)>,
    /// `run --quiet`: не звать человека уведомлениями.
    quiet: bool,
    /// `caffeinate`, пока есть работа.
    awake: Option<Child>,
    /// `None` — общей ветки нет.
    work: Option<Work>,
    /// Какие изменённые настройки git уже назвали: повторять на каждой задаче незачем.
    told_git: Option<String>,
    /// Папка приёмочных проверок.
    accept: PathBuf,
    /// Чьи проверки сейчас идут.
    checking: HashSet<String>,
    /// Их разрешения вливать.
    gates: HashMap<String, Arc<Gate>>,
    /// Проверки идут по одной: каждая вливает в общую ветку и занимает компьютер целиком.
    turn: Arc<Mutex<()>>,
    news: (Sender<News>, Receiver<News>),
    whole: Final,
    /// Сколько раз подряд ревью помешал лимит или сбой.
    blind: usize,
    /// Останавливает полный прогон.
    halt: Arc<AtomicBool>,
    /// Пришёл SIGINT, SIGTERM или SIGHUP.
    signal: Arc<AtomicBool>,
}

impl Real {
    fn new(project: &Path, home: &Path, board: Board, how: &How, target: &Target) -> Result<Self> {
        let into = match (how.no_branch, &how.branch, target) {
            (true, ..) => None,
            (_, Some(b), _) => Some(b.clone()),
            (_, _, Target::Epic(name) | Target::Group(name)) => Some(rules::integration_branch(name)),
            (_, _, Target::Project) => bail!("для всех задач проекта назовите ветку: --branch ИМЯ или --no-branch"),
        };
        // Группа — не целое: её ветка остаётся человеку.
        let base = match (&how.base, target) {
            (_, Target::Group(_) | Target::Project) => None,
            (Some(named), _) => Some(named.clone()),
            (None, _) => Some(setup::BASE.to_owned()),
        };
        let mut work = into.clone().map(|into| Work { project: project.to_owned(), into, base, agreed: None });
        if let Some(w) = &mut work
            && let Some(base) = &w.base
            && !w.has(base)?
        {
            ensure!(how.base.is_none(), "нет ветки {base}");
            w.base = None;
        }
        ensure!(
            work.as_ref().is_none_or(|w| w.base.as_ref() != Some(&w.into)),
            "общая и основная ветка — одна и та же"
        );
        if let Some(w) = &mut work {
            w.agreed = board.note::<Prints>(GIT)?.map(Arc::new);
        }
        ensure!(how.prompt.contains("{id}"), "в --prompt нет {{id}}: сессия не узнает свою задачу");
        Ok(Self {
            proofs: Arc::new(Mutex::new(board.twin()?)),
            claude: Claude {
                account: claude::account_from_env(home),
                home: home.to_owned(),
                project: project.to_owned(),
                in_place: how.no_branch,
                marks: Some(board.dir().to_owned()),
            },
            board,
            target: target.clone(),
            prompt: how.prompt.clone(),
            rule: rules::session(project, into.as_deref(), how.cap),
            model: how.model.clone(),
            effort: how.effort.clone(),
            advisor: how.advisor.clone(),
            advisors: HashMap::new(),
            picks: how.picks.clone(),
            unrated: false,
            rated: HashMap::new(),
            journals: HashMap::new(),
            priced: HashMap::new(),
            quiet: how.quiet,
            awake: None,
            work,
            told_git: None,
            accept: accept::root(home),
            checking: HashSet::new(),
            gates: HashMap::new(),
            turn: Arc::default(),
            news: mpsc::channel(),
            whole: Final::default(),
            blind: 0,
            halt: Arc::default(),
            signal: Arc::default(),
        })
    }

    /// Всё, что сделано под этой целью. Прочитано заново: метки и задачи могли смениться.
    fn ending(&self, mut work: Work) -> Result<Ending> {
        // С доски: согласие последней задачи записал её поток.
        work.agreed = Some(Arc::new(self.board.note::<Prints>(GIT)?.unwrap_or_default()));
        let forest = Forest::new(bd::list(&self.claude.project)?);
        let spec = match &self.target {
            Target::Epic(id) => Some(forest.get(id).cloned().context("эпика больше нет")?),
            Target::Group(_) | Target::Project => None,
        };
        let name = self.target.name().to_owned();
        let rows = forest.set(&self.target).map(|s| s.0).unwrap_or_default();
        let tasks: Vec<Issue> = rows.iter().filter(|r| r.closed).filter_map(|r| forest.get(&r.id)).cloned().collect();
        let mut risky = Vec::new();
        for is in tasks.iter().filter(|is| rate::risky(is) || self.was_risky(&is.id)) {
            let why = words::risky_task(&is.id, &is.title);
            let code = self.board.touched(&is.id).into_iter().filter(|f| study::is_code(f));
            risky.extend(code.take(RISKY_FILES).map(|place| Place { place, why: why.clone() }));
        }
        // Из записи доски: `resume --no-review` мог сказать это уже идущей очереди.
        let how = self.board.note::<How>(how::KEY)?.unwrap_or_default();
        let (unseen, review, minutes) = (how.no_review, how.review, how.checks.final_minutes);
        let accept_changes = how.accept_changes;
        let logs = self.board.checks(&name);
        let (mut accepted, mut overlapped) = (Vec::new(), Vec::new());
        for is in &tasks {
            let lines: Vec<(String, String)> = self.board.note(&ending::accepted_note(&is.id))?.unwrap_or_default();
            accepted.extend(lines.into_iter().map(|(at, line)| (at, format!("{}: {line}", is.id))));
            let files: Vec<(String, String)> = self.board.note(&ending::overlap_note(&is.id))?.unwrap_or_default();
            overlapped.extend(files.into_iter().map(|(at, line)| (at, format!("{}: {line}", is.id))));
        }
        let stop = self.halt.clone();
        Ok(Ending {
            work,
            name,
            spec,
            tasks,
            risky,
            accepted,
            overlapped,
            accept_changes,
            unseen,
            review,
            minutes,
            logs,
            stop,
        })
    }

    fn start_whole(&mut self, work: Work) -> Result<End> {
        let ending = self.ending(work)?;
        // bd закрывает эпик сам, вместе с последней задачей, а он ещё не проверен. Цель из одной
        // задачи закрыла сама очередь, влив её: открытую снова она взяла бы второй раз.
        if let Some(spec) = &ending.spec
            && spec.closed()
            && !Forest::new(bd::list(&self.claude.project)?).children(&spec.id).is_empty()
        {
            bd::reopen(&self.claude.project, &spec.id)?;
        }
        if let Some(spec) = &ending.spec {
            digest::titled(&self.board, &spec.id, &spec.title)?;
        }
        let news = self.news.0.clone();
        let hands = Hands {
            claude: self.claude.clone(),
            issue: ending.spec.as_ref().map(|s| s.id.clone()),
            name: ending.name.clone(),
            news: news.clone(),
            board: Arc::clone(&self.proofs),
            epic: ending.name.clone(),
            into: ending.work.into.clone(),
        };
        thread::spawn(move || {
            let run = panic::catch_unwind(AssertUnwindSafe(|| ending.run(&hands)));
            let _ = news.send(News::Whole(run.unwrap_or_else(|_| Err(anyhow!("проверка целого упала сама")))));
        });
        self.whole = Final::Goes;
        Ok(End::Running)
    }

    /// Очередь забывают. Идущий полный прогон уберёт за собой стенд и папку, а начатую проверку
    /// задачи доводим до конца: между слиянием и закрытием работа осталась бы влитой в открытой
    /// задаче до следующего запуска (`close_landed`), а люди всё это время считали бы её несделанной.
    fn wind_down(&mut self) {
        if matches!(self.whole, Final::Goes) {
            self.halt.store(true, Ordering::SeqCst);
            self.say(None, "останавливаю полный прогон");
        }
        // Без разрешения они ничего не влили, а дать его уже некому: сданную работу возьмёт
        // следующая очередь.
        self.gates.values().for_each(|g| g.drop_check());
        let merging = |id: &&String| self.gates.get(*id).is_none_or(|g| g.wait().is_some());
        let mut ids: Vec<_> = self.checking.iter().filter(merging).cloned().collect();
        if !ids.is_empty() {
            ids.sort();
            self.say(None, &format!("жду конца проверки {}: она вливает работу", ids.join(", ")));
        }
        let until = Instant::now() + HALT_WAIT;
        while !self.checking.is_empty() || matches!(self.whole, Final::Goes) {
            let Some(left) = until.checked_duration_since(Instant::now()) else { break };
            match self.news.1.recv_timeout(left) {
                Ok(News::Whole(result)) => {
                    self.whole = Final::Ahead;
                    // Успело влиться — закрыть: иначе код уже в основной ветке, а эпик открыт.
                    let done = matches!(result, Ok(Whole::Passed));
                    let closed = if done { self.finish_whole(Whole::Passed).map(drop) } else { Ok(()) };
                    match closed {
                        Err(e) => self.say(None, &format!("{e:#}")),
                        Ok(()) if !done => self.say(None, "полный прогон остановлен"),
                        Ok(()) => {}
                    }
                }
                Ok(News::Done { issue, result }) => {
                    self.checking.remove(&issue);
                    let how = result.map_or_else(|f| format!("не влита: {}", words::flaw(&f)), |()| "влита".into());
                    self.say(Some(&issue), &how);
                }
                Ok(News::Said { issue, text }) => self.say(issue.as_deref(), &text),
                Ok(News::Reviewed { name, spend }) => {
                    let _ = self.board.reviewed(&name, spend, Timestamp::now());
                }
                Err(_) => break,
            }
        }
        if !self.checking.is_empty() || matches!(self.whole, Final::Goes) {
            self.say(None, "проверки не кончились в срок: очередь выходит без них");
        }
    }

    /// Убирает из списка Claude законченные сессии сделанной задачи `issue`, а без неё — всех
    /// закрытых; возвращает, сколько убрано.
    fn sweep(&mut self, issue: Option<&str>) -> Result<usize> {
        let runs = self.board.runs(Timestamp::UNIX_EPOCH)?;
        let own = runs.into_iter().filter(|r| !r.side() && issue.is_none_or(|i| r.issue == i));
        let board: HashMap<String, String> = own.map(|r| (r.session, r.issue)).collect();
        if board.is_empty() {
            return Ok(0);
        }
        let closed = match issue {
            Some(issue) => HashSet::from([issue.to_owned()]),
            None => bd::list(&self.claude.project)?.into_iter().filter(Issue::closed).map(|is| is.id).collect(),
        };
        let listed = self.claude.listed()?;
        let (mut gone, mut refused) = (0, Vec::new());
        for session in sessions::unneeded(&listed, &board, &closed) {
            // Сначала расход и разбор — на доску: после уборки за ними никто не придёт.
            measure(&self.board, &self.claude, session, None)?;
            self.journals.remove(session);
            match self.claude.rm(session) {
                Ok(()) => gone += 1,
                Err(e) => refused.push(format!("{session}: {e:#}")),
            }
        }
        if let Some(first) = refused.first() {
            self.say(issue, &words::not_removed(refused.len(), first));
        }
        Ok(gone)
    }

    /// Очередь убили между слиянием и закрытием: влитая задача закрывается без новой сессии.
    fn close_landed(&mut self, queue: &Queue) -> Result<()> {
        let Some(work) = self.work.clone() else { return Ok(()) };
        let forest = Forest::new(bd::list(&self.claude.project)?);
        let Some(set) = forest.set(&queue.target) else { return Ok(()) };
        for row in set.0.iter().filter(|r| !r.closed && !queue.dropped.contains(&r.id)) {
            let id = row.id.as_str();
            let human = forest.get(id).is_some_and(|x| x.labels.iter().any(|l| l == HUMAN_LABEL));
            match work.delivered(id) {
                Ok(true) if !human => {}
                Ok(_) => continue,
                Err(e) => {
                    self.say(Some(id), &format!("не проверить, влита ли: {e:#}"));
                    continue;
                }
            }
            self.say(Some(id), "уже влита: закрываю");
            if let Err(e) = close_task(&self.claude.project, id) {
                self.say(Some(id), &format!("{e:#}"));
                continue;
            }
            bdvr::finish::forget(&self.board.checks(id));
            // Задачу, чью сессию очередь помнит, доведёт движок, как любую закрытую.
            let jobs = queue.jobs.iter().map(|j| (&j.issue, &j.session));
            let held = jobs.chain(queue.parked.iter().map(|p| (&p.issue, &p.session)));
            if !held.into_iter().any(|(issue, session)| issue == id && session.is_some()) {
                self.done(id, None)?;
            }
        }
        Ok(())
    }

    /// Всё, что следует за закрытием: строка «сделана», уборка и записка следующей задаче.
    /// Без `session` — очередь её не помнит, и отчёт берётся у последней сессии задачи.
    fn done(&mut self, issue: &str, session: Option<&str>) -> Result<()> {
        // Откроют задачу снова — это будет другая работа, и проверки запомнятся заново.
        self.board.put(&sealed_note(issue), &None::<Prints>)?;
        summary::resumed(&self.board, issue, Timestamp::now())?;
        let runs = self.board.runs(Timestamp::UNIX_EPOCH)?;
        // Вместе с прежними сессиями: столько стоила задача.
        let own: Vec<_> = runs.iter().filter(|r| r.issue == issue).collect();
        // Откроют её снова — прежнее READY будет уже не о ней.
        for r in own.iter().filter(|r| !r.side() && r.ended.is_none()) {
            self.board.measured(&r.session, &r.total, Some(Timestamp::now()))?;
        }
        // Задачу без сессий слили не мы: говорить, чего она стоила, не о чем.
        if session.is_some() || !own.is_empty() {
            let sum: Sum = own.iter().copied().collect();
            let now = Timestamp::now();
            let marks: Vec<Mark> = self.board.note(&spans::note(issue))?.unwrap_or_default();
            let sleeps: Vec<Sleep> = self.board.note(spans::SLEEPS)?.unwrap_or_default();
            let split = sum.from.map(|from| spans::split(&marks, &sleeps, from, now));
            let time = sum.from.zip(split).map(|(from, s)| now.duration_since(from) - s.asleep - s.closed);
            let went = words::went(time.unwrap_or_default(), split.as_ref().filter(|_| !marks.is_empty()));
            self.say(Some(issue), &(words::done(time, &sum) + &went));
            // Откроют задачу снова — промежуток до этого не работа агента.
            self.phase(issue, now, Phase::Closed);
        }
        let last = own.iter().rfind(|r| session.map_or(!r.total.report.is_empty(), |s| r.session == s));
        let said = last.map(|r| r.total.report.clone()).unwrap_or_default();
        let report = handed_in(&self.board, issue)?.map_or(said, |r| r.text());
        // Очередь убили между закрытием задачи и уборкой: влитое убирается сейчас.
        if let Some(w) = self.work.clone().filter(|w| w.dir(issue).exists() && w.landed(issue).unwrap_or(false)) {
            let copy = w.dir(issue);
            if let Ok(names) = dock::clean(&copy, &self.claude.project)
                && !names.is_empty()
            {
                self.say(Some(issue), &format!("убран Docker задачи: {}", names.join(", ")));
            }
            let said = RefCell::new(Vec::new());
            let tidied = w.tidy(issue, &|text| said.borrow_mut().push(text.to_owned()));
            said.into_inner().iter().for_each(|text| self.say(Some(issue), text));
            match tidied {
                Ok(()) => self.say(Some(issue), "рабочая копия влитой задачи осталась после перерыва: убрана"),
                Err(e) => self.say(Some(issue), &format!("рабочая копия осталась: {e:#}")),
            }
        }
        match hand_over(&self.claude.project, &self.board, issue, &report) {
            Ok(told) if told.is_empty() => {}
            Ok(told) => self.say(Some(issue), &format!("записка дописана: {}", told.join(", "))),
            Err(e) => self.say(Some(issue), &format!("записка следующей задаче не дописана: {e:#}")),
        }
        Ok(())
    }

    /// Закрывает готовое, а о том, что исправит агент, заводит задачу: её возьмёт эта же очередь.
    fn finish_whole(&mut self, whole: Whole) -> Result<End> {
        let work = self.work.clone().context("общей ветки нет")?;
        let ending = self.ending(work)?;
        let note = whole_note(&ending.name);
        let log = ending.log().display().to_string();
        if !matches!(whole, Whole::Blind(_)) {
            self.blind = 0;
        }
        let (title, text) = match whole {
            Whole::Passed => {
                self.board.put(&note, &0)?;
                if let Some(spec) = &ending.spec {
                    self.close_epic(&spec.id)?;
                }
                let tidied = ending.spec.is_some() && tidy::due(&self.board)?;
                if ending.work.base.is_none() {
                    self.say(None, &format!("готовое — в ветке {}", ending.work.into));
                }
                // Влитое и просмотренное следующему ревью этой цели не показывают.
                for is in &ending.tasks {
                    self.board.put(&ending::accepted_note(&is.id), &Vec::<(String, String)>::new())?;
                    self.board.put(&ending::overlap_note(&is.id), &Vec::<(String, String)>::new())?;
                }
                if let Err(e) = ending.tidy() {
                    self.say(None, &format!("ветка {} осталась: {e:#}", ending.work.into));
                }
                // Работа уже влита: неудачная уборка ей не мешает.
                if tidied {
                    let said = RefCell::new(Vec::new());
                    let run = tidy_up(&self.board, &self.claude, &|text| said.borrow_mut().push(text.to_owned()));
                    said.into_inner().iter().for_each(|text| self.say(None, text));
                    if let Err(e) = run {
                        self.say(None, &format!("уборка не вышла: {e:#}"));
                    }
                }
                return Ok(End::Done);
            }
            Whole::Late { minutes } => {
                let late = words::late(minutes, "checks.final_minutes");
                return Ok(End::Stuck(format!("полный прогон {late}. Вывод: {log}")));
            }
            Whole::Read { places, code } => {
                ending.shown(code)?;
                let base = ending.work.base.as_deref().unwrap_or(setup::BASE);
                return Ok(End::Stuck(words::read_first(&places, base, &ending.work.into)));
            }
            Whole::Git { what, mark } => {
                ending.settled(mark)?;
                return Ok(End::Stuck(words::git_changed_whole(&what)));
            }
            Whole::Blind(Blind::Lost(error)) => return Ok(End::Stuck(words::review_lost(&error))),
            Whole::Blind(Blind::Later(error)) => {
                let at = ending::again(&error, self.blind, Timestamp::now());
                self.blind += 1;
                self.whole = Final::Later(at);
                self.say(None, &format!("ревью не вышло ({error}), повторю в {}", words::clock(at)));
                return Ok(End::Running);
            }
            Whole::Defects { findings, last: true } => {
                return Ok(End::Stuck(words::review_stuck(&findings, ending.review.rounds)));
            }
            // У ревью свой счёт кругов.
            Whole::Defects { findings, last: false } => {
                let (title, text) = words::defects(&findings);
                return self.open_task(&title, &text);
            }
            Whole::Conflict { base, files } => words::conflict(&base, &files),
            Whole::Failed { code } => ("Полный прогон не проходит".into(), words::whole(code, &log)),
        };
        let tries = self.board.note::<u32>(&note)?.unwrap_or(0);
        if tries >= WHOLE_TRIES {
            // Человек вернёт очередь, когда разберётся: счёт начинается заново.
            self.board.put(&note, &0)?;
            return Ok(End::Stuck(format!("и после исправлений не выходит: {title}. Вывод прогона: {log}")));
        }
        let end = self.open_task(&title, &text)?;
        self.board.put(&note, &(tries + 1))?;
        Ok(end)
    }

    fn open_task(&mut self, title: &str, text: &str) -> Result<End> {
        let id = bd::add(&self.claude.project, &self.target, title, text)?;
        self.say(None, &format!("заведена {id}: {title}"));
        Ok(End::More)
    }

    fn close_epic(&mut self, epic: &str) -> Result<()> {
        let forest = Forest::new(bd::list(&self.claude.project)?);
        let open = forest.open_in(epic);
        if forest.get(epic).is_some_and(Issue::closed) {
            self.say(Some(epic), "проверен целиком и закрыт");
        } else if !open.is_empty() {
            self.say(
                Some(epic),
                &format!("проверен целиком, но остаётся открытым: в нём не закрыты {}", open.join(", ")),
            );
        } else {
            bd::close(&self.claude.project, epic)?;
            self.say(Some(epic), "проверен целиком и закрыт");
        }
        Ok(())
    }

    /// С какой сложностью задачу запускали.
    fn begun(&self, issue: &str) -> Option<Level> {
        self.board.note::<Option<Level>>(&rate::level_note(issue)).ok().flatten().flatten()
    }

    /// Не прочиталось — ошибка, а не «сверять не с чем».
    fn sealed(&self, issue: &str) -> Result<Option<Prints>> {
        Ok(self.board.note::<Option<Prints>>(&sealed_note(issue))?.flatten())
    }

    /// Общая ветка вместе с согласованными настройками git: их меняют и согласия в соседнем потоке.
    fn renew(&mut self) -> Result<()> {
        if let Some(work) = &mut self.work {
            work.agreed = self.board.note::<Prints>(GIT)?.map(Arc::new);
        }
        Ok(())
    }

    /// Запоминает настройки git, если их ещё не запоминали, а изменённые называет: задача пойдёт,
    /// но перед слиянием спросят о них.
    fn seal_git(&mut self, issue: &str) -> Result<()> {
        let now = work::git_prints(&self.claude.project);
        // Без общей ветки проект может быть и не репозиторием: сверять нечего.
        let now = match (&self.work, now) {
            (None, Err(_)) => return Ok(()),
            (_, now) => now?,
        };
        let Some(sealed) = self.board.note::<Prints>(GIT)? else {
            self.board.put(GIT, &now)?;
            return self.renew();
        };
        self.renew()?;
        let into = self.work.as_ref().map(|w| w.into.clone()).unwrap_or_default();
        let ranges: Vec<Range> = self.board.note(&forwarded_note(&into))?.unwrap_or_default();
        let known = |_: &str| false;
        let Err(flaw) = bdvr::finish::compare_git(self.work.as_ref(), &sealed, &now, &known, &ranges) else {
            return Ok(());
        };
        let what = words::flaw(&flaw);
        if self.told_git.as_ref() != Some(&what) {
            self.say(Some(issue), &words::git_changed_early(&what));
            self.told_git = Some(what);
        }
        Ok(())
    }

    fn was_risky(&self, issue: &str) -> bool {
        self.board.note::<String>(&rate::risk_note(issue)).ok().flatten().is_some_and(|risk| risk != "low")
    }

    /// Что названо при запуске для всех задач сразу.
    fn asked(&self) -> rate::Asked<'_> {
        rate::Asked { model: self.model.as_deref(), effort: self.effort.as_deref(), advisor: self.advisor.as_deref() }
    }

    /// Первое сообщение сессии. Свой скилл получает и файлы, если задача их не называет; чужой
    /// команде лишняя строка может помешать.
    fn prompt(&self, is: &Issue) -> String {
        let prompt = self.prompt.replace("{id}", &is.id);
        // В копии задачи — код её ветки; до запуска копии ещё нет.
        let copy = self.work.as_ref().map(|w| w.dir(&is.id)).filter(|dir| dir.exists());
        let at = copy.as_deref().unwrap_or(&self.claude.project);
        if light::own_skill(&prompt).is_none() {
            return prompt;
        }
        let files = self.attached(is).message(at, &self.excerpts(&is.id));
        let files = files.or_else(|| places::hint(&places::find(at, is)));
        files.map_or(prompt.clone(), |files| format!("{prompt}\n\n{files}"))
    }

    /// Куски больших файлов задачи: вне рабочей копии, чтобы не попали в коммит.
    fn excerpts(&self, issue: &str) -> PathBuf {
        self.board.dir().join("excerpts").join(format!("{}.md", rules::task_branch(issue)))
    }

    /// Файлы, которые уйдут с первым сообщением.
    fn attached(&self, is: &Issue) -> places::Attached {
        let copy = self.work.as_ref().map(|w| w.dir(&is.id)).filter(|dir| dir.exists());
        let at = copy.as_deref().unwrap_or(&self.claude.project);
        places::attach(at, is, &light::closed(&self.claude.home, &self.accept))
    }

    /// Узнаёт сложность и риск задачи `issue` и заодно остальных неоценённых задач очереди: одна
    /// короткая сессия читает, метки ставим мы. Что поставил человек, не меняем.
    fn rate(&mut self, issue: &str) -> Result<Rated> {
        let all = bd::list(&self.claude.project)?;
        let forest = Forest::new(all);
        let set = forest.set(&self.target).map(|s| s.0).unwrap_or_default();
        let mut tasks: Vec<&Issue> = set
            .iter()
            .filter(|r| !r.closed)
            .filter_map(|r| forest.get(&r.id))
            .filter(|is| Level::of(is).is_none() && !is.labels.iter().any(|l| l == HUMAN_LABEL))
            .collect();
        tasks.sort_by_key(|is| is.id != issue);
        tasks.truncate(rate::BATCH);
        let question = Question {
            prompt: rate::prompt(&tasks),
            schema: rate::SCHEMA,
            model: &self.picks.rater,
            effort: rate::EFFORT,
            stranger: None,
        };
        let Reply { answer, spend, .. } = self.claude.ask(&question)?;
        let answer = answer.map_err(|e| anyhow!("оценка сложности: {e}"))?;
        let rated = rate::parse(answer, &tasks)?;
        let mut risky = Vec::new();
        for (is, new) in tasks.iter().filter_map(|is| Some((is, rated.get(&is.id)?))) {
            bd::label(&self.claude.project, &is.id, &new.level.label())?;
            if new.risky && !rate::risky(is) {
                bd::label(&self.claude.project, &is.id, rate::RISK)?;
                risky.push(is.id.as_str());
            }
        }
        let risky =
            if risky.is_empty() { String::new() } else { format!(", рискованные: {}", risky.join(", ")) };
        self.say(None, &format!("задачи оценены: {}{risky}, ${:.2}", rated.len(), dollars(spend.micros)));
        if let Err(e) = self.board.rated(spend, Timestamp::now()) {
            self.say(None, &format!("цена оценки не записана: {e:#}"));
        }
        self.rated.extend(rated.iter().filter(|(id, _)| *id != issue).map(|(id, r)| (id.clone(), *r)));
        rated.get(issue).copied().with_context(|| format!("оценка сложности: о {issue} ничего не сказано"))
    }

    /// Запускает сессию задачи в её рабочей копии; начатую копию берёт как есть.
    fn start(&mut self, is: &Issue, level: Option<Level>, why: Option<&str>) -> Result<String> {
        let model = self.picks.model(self.model.as_deref(), level).map(str::to_owned);
        // До подготовки копии: создавая её, git уже запускает фильтры.
        self.seal_git(&is.id)?;
        if let Some(work) = &self.work {
            let lines = work.start(&is.id).context("рабочая копия задачи не создана")?;
            lines.iter().for_each(|line| self.say(Some(&is.id), line));
        }
        digest::titled(&self.board, &is.id, &is.title)?;
        // Копия уже есть: файлы для сообщения берутся из неё, а не из папки человека.
        let prompt = self.prompt(is);
        // Пробный запуск сюда не доходит: он только называет строки.
        if let Some(excerpts) = self.attached(is).excerpts().filter(|_| light::own_skill(&prompt).is_some()) {
            let at = self.excerpts(&is.id);
            let written = at.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| fs::write(&at, excerpts));
            written.with_context(|| format!("не записать {}", at.display()))?;
        }
        let prompt = why.map_or(prompt.clone(), |why| format!("{prompt}\n\n{why}"));
        let effort = self.picks.effort(self.effort.as_deref(), level).map(str::to_owned);
        // До запуска: сессия ещё не дотянулась. Повторный запуск запомненного не заменяет — проверки
        // могла поправить прежняя сессия.
        if self.sealed(&is.id)?.is_none() {
            let checks = accept::list(&self.accept, &self.claude.project, &is.id)?;
            self.board.put(&sealed_note(&is.id), &Some(accept::prints(&checks)))?;
        }
        let mut advisor = self.picks.advisor(self.advisor.as_deref(), level, model.as_deref()).map(str::to_owned);
        if let Some(asked) = advisor.clone() {
            let taken = match self.advisors.get(&asked) {
                Some(taken) => *taken,
                None => {
                    let why = self.claude.refuses_advisor(&asked)?;
                    if let Some(why) = &why {
                        self.say(Some(&is.id), &words::no_advisor(why));
                    }
                    self.advisors.insert(asked, why.is_none());
                    why.is_none()
                }
            };
            if !taken {
                advisor = None;
            }
        }
        self.claude.launch(is, &prompt, &self.rule, model.as_deref(), effort.as_deref(), advisor.as_deref())
    }

    fn show_first(&self, forest: &Forest, target: &Target) -> Result<ExitCode> {
        let set = forest.set(target).context("нет такой цели")?;
        for is in set.0.iter().filter_map(|r| forest.get(&r.id)) {
            if let Some(said) = words::sizing(is) {
                println!("{}: {said}", is.id);
            }
        }
        // Задачу без критериев очередь отложит, а начнёт со следующей.
        let bare = |id: &str| forest.get(id).is_some_and(rate::unspecified);
        let Some(is) = set.without(bare).next().and_then(|id| forest.get(id)) else {
            println!("готовых задач нет");
            for line in put_off(forest, target) {
                println!("{line}");
            }
            for row in set.0.iter().filter(|r| !r.closed) {
                let why = forest.hold(&row.id).map(|h| words::hold(&h)).unwrap_or_default();
                println!("⊘ {}  — {why}", row.id);
            }
            return Ok(ExitCode::from(WAITS));
        };
        let plan = self.picks.plan(self.asked(), Level::of(is));
        let [model, effort, advisor] = [plan.model, plan.effort, plan.advisor].map(Option::flatten);
        let cmd = self.claude.launch_cmd(is, &self.prompt(is), &self.rule, model, effort, advisor)?;
        println!("{}", cmd.program);
        for a in &cmd.args {
            println!("  {a}");
        }
        let attached = self.attached(is);
        let sends = !attached.files.is_empty() || !attached.parts.is_empty();
        if light::own_skill(&self.prompt).is_some() && sends {
            println!("{}", words::attached(&attached.files, &attached.parts));
        }
        println!("{}", words::passed(&environ::passed(&cmd.command())));
        for is in set.0.iter().filter(|r| !r.closed).filter_map(|r| forest.get(&r.id)) {
            let unrated = !self.picks.rating && Level::of(is).is_none();
            println!("{}", words::planned(&is.id, self.picks.plan(self.asked(), Level::of(is)), unrated));
        }
        Ok(ExitCode::SUCCESS)
    }
}

impl World for Real {
    fn now(&self) -> Timestamp {
        Timestamp::now()
    }

    fn uptime(&self) -> Duration {
        // `Instant` во сне не идёт [замер 23.12.2026: macOS, `CLOCK_UPTIME_RAW`].
        static FROM: LazyLock<Instant> = LazyLock::new(Instant::now);
        FROM.elapsed()
    }

    fn sleep(&mut self, d: Duration) {
        // Тесты гоняют отладочную сборку, а почти всё их время уходило на это ожидание.
        std::thread::sleep(if cfg!(debug_assertions) { d / 10 } else { d });
    }

    fn brief(&self, d: SignedDuration) -> SignedDuration {
        brief(d)
    }

    fn tasks(&mut self) -> Result<Vec<Issue>> {
        let tasks = bd::list(&self.claude.project)?;
        // Метки оценки теперь в списке, а человек мог их и снять.
        self.rated.clear();
        Ok(tasks)
    }

    fn start_dolt(&mut self) -> Result<()> {
        bd::start_dolt(&self.claude.project)
    }

    fn agents(&mut self) -> Result<Vec<Agent>> {
        self.claude.agents()
    }

    fn size(&mut self, is: &Issue) {
        if Level::of(is).is_some() || self.unrated || !self.picks.rating || self.rated.contains_key(&is.id) {
            return;
        }
        match self.rate(&is.id) {
            Ok(rated) => {
                self.rated.insert(is.id.clone(), rated);
            }
            Err(e) => {
                self.unrated = true;
                self.say(None, &format!("{e:#}. {}", words::UNRATED));
            }
        }
    }

    fn launch(&mut self, is: &Issue) -> Result<String> {
        let (mut level, mut risky) = (Level::of(is), rate::risky(is));
        self.size(is);
        if let Some(rated) = self.rated.remove(&is.id) {
            level = level.or(Some(rated.level));
            risky |= rated.risky;
        }
        // Оценить не вышло — считаем обычной, а не отдаём модели аккаунта, которая бывает самой дорогой.
        if self.unrated || !self.picks.rating {
            level = level.or(Some(Level::Medium));
        }
        // Записанное только растёт, даже у открытой заново: метки мог поменять агент.
        self.board.put(&rate::level_note(&is.id), &level.max(self.begun(&is.id)))?;
        if risky {
            self.board.put(&rate::risk_note(&is.id), &"high")?;
        }
        self.start(is, level, None)
    }

    fn renew(&mut self, is: &Issue, old: &str, words: &Words, flaw: Option<&Flaw>) -> Result<String> {
        let tips = self.work.as_ref().map(|w| w.tips(&is.id)).transpose()?;
        let range = tips.as_ref().map(|t| (t.into.as_str(), t.task.as_str()));
        // Журнал мог ещё не читаться; после `retire` его уже не будет.
        self.pulse(old);
        let ready = |r: Report| r.status == report::Status::Ready;
        let handed = self.journals.get(old).is_some_and(|(_, journal)| journal.handed())
            || handed_in(&self.board, &is.id)?.is_some_and(ready);
        let why = words::renew(&is.id, range, words, flaw, handed);
        // Метку мог снять агент: новая сессия не слабее прежней.
        let level = Level::of(is).max(self.begun(&is.id));
        // Две сессии правили бы одну рабочую копию: новая — только после конца прежней.
        self.retire(old)?;
        // Для неё задача кончилась: дальше считается новая.
        measure(&self.board, &self.claude, old, Some(Timestamp::now()))?;
        self.start(is, level, Some(&why))
    }

    fn landed(&mut self, issue: &str) -> Result<bool> {
        // Проверка ещё идёт: задачу она уже закрыла, а ветку, может, уже убрала. Чем кончилось —
        // скажет сама.
        if self.checking.contains(issue) {
            return Ok(true);
        }
        self.work.as_ref().map_or(Ok(true), |w| w.landed(issue))
    }

    fn merge(&mut self, issue: &str, stirred: bool) {
        if let Some(gate) = self.gates.get(issue) {
            gate.open(stirred);
        }
    }

    fn drop_check(&mut self, issue: &str) {
        if let Some(gate) = self.gates.get(issue) {
            gate.drop_check();
        }
    }

    fn changed(&mut self, issue: &str) -> Result<bool> {
        let Some(seen) = self.gates.get(issue).and_then(|g| g.seen()) else { return Ok(false) };
        let Some(work) = &self.work else { return Ok(false) };
        // Как у самой проверки: иначе фильтры, на которые человек согласился недавно, молчали бы и
        // файлы под ними казались бы изменёнными.
        let agreed = self.board.note::<Prints>(GIT)?.map(Arc::new);
        Work { agreed, ..work.clone() }.moved(issue, &seen)
    }

    fn check(&mut self, is: &Issue, agreed: Vec<String>, hold: bool) {
        if !self.checking.insert(is.id.clone()) {
            return;
        }
        let gate = Arc::new(if hold { Gate::shut() } else { Gate::default() });
        self.gates.insert(is.id.clone(), Arc::clone(&gate));
        // Не прочиталось — не вливать: иначе сверять было бы не с чем. Сроки — из записи доски:
        // `resume` мог поменять их у идущей очереди.
        let prints = self.sealed(&is.id).and_then(|sealed| {
            let how = self.board.note::<How>(how::KEY)?.unwrap_or_default();
            Ok((sealed, how.checks.into(), how.accepts()))
        });
        let (sealed, times, accept_changes) = match prints {
            Ok(prints) => prints,
            Err(e) => {
                let flaw = Flaw::Failed { error: format!("{e:#}") };
                let _ = self.news.0.send(News::Done { issue: is.id.clone(), result: Err(flaw) });
                return;
            }
        };
        let mut finish = Finish {
            project: self.claude.project.clone(),
            work: self.work.clone(),
            issue: is.id.clone(),
            accept: self.accept.clone(),
            logs: self.board.checks(&is.id),
            agreed,
            accept_changes,
            sealed,
            git: None,
            times,
            gate,
        };
        let (turn, news) = (Arc::clone(&self.turn), self.news.0.clone());
        let epic = if is.parent.is_empty() { &is.id } else { &is.parent }.clone();
        let proofs = Arc::clone(&self.proofs);
        let into = self.work.as_ref().map(|w| w.into.clone()).unwrap_or_default();
        let hands = Hands {
            claude: self.claude.clone(),
            issue: Some(is.id.clone()),
            name: is.id.clone(),
            news: news.clone(),
            board: proofs,
            epic,
            into,
        };
        thread::spawn(move || {
            // Поток другой проверки мог упасть: её беда — не наша.
            let wait_turn = || turn.lock().unwrap_or_else(PoisonError::into_inner);
            // Только со своей очередью: пока её ждали, человек мог согласиться на новые в соседней задаче.
            let prints = || hands.board.lock().unwrap_or_else(PoisonError::into_inner).note::<Prints>(GIT);
            let mut ahead = None;
            if finish.gate.is_shut() && finish.starts_early() {
                let _turn = wait_turn();
                // Не прочитались или их нет — скажет об этом само слияние.
                if let Ok(Some(git)) = prints() {
                    finish.git = Some(git);
                    let early = panic::catch_unwind(AssertUnwindSafe(|| finish.ahead(&hands)));
                    ahead = early.unwrap_or_default();
                }
            }
            // Разрешения ждут, не занимая очереди: соседней задаче она нужна сейчас.
            finish.gate.wait();
            let _turn = wait_turn();
            let git = prints();
            let run = panic::catch_unwind(AssertUnwindSafe(|| {
                // Запись снимают, начиная задачу. Нет её — сверять не с чем, и решает человек.
                if finish.work.is_some() && git.as_ref().is_ok_and(Option::is_none) {
                    hands.say(words::GIT_UNSEALED);
                }
                finish.git = git?.or_else(|| finish.work.is_some().then(Prints::new));
                finish.run(ahead, &hands)
            }));
            let result =
                run.unwrap_or_else(|_| Err(Flaw::Failed { error: "проверка упала сама".into() }));
            let _ = news.send(News::Done { issue: finish.issue, result });
        });
    }

    fn checked(&mut self) -> Vec<(String, Result<(), Flaw>)> {
        let mut done = Vec::new();
        while let Ok(news) = self.news.1.try_recv() {
            match news {
                News::Said { issue, text } => self.say(issue.as_deref(), &text),
                News::Reviewed { name, spend } => {
                    if let Err(e) = self.board.reviewed(&name, spend, Timestamp::now()) {
                        self.say(None, &format!("{e:#}"));
                    }
                }
                News::Whole(result) => {
                    // Прогон отвечает о вершине на свой конец, а она та же, что сейчас.
                    let tip = self.work.as_ref().and_then(|w| w.tip().ok());
                    self.whole = Final::Over(result, tip);
                }
                News::Done { issue, result } => {
                    self.checking.remove(&issue);
                    self.gates.remove(&issue);
                    done.push((issue, result));
                }
            }
        }
        done
    }

    fn end(&mut self) -> End {
        // Без общей ветки целое — это папка человека: проверка и ревью в ней за ним.
        let Some(work) = self.work.clone() else { return End::Done };
        let next = match std::mem::take(&mut self.whole) {
            Final::Ahead => self.start_whole(work),
            Final::Goes => {
                self.whole = Final::Goes;
                Ok(End::Running)
            }
            Final::Later(at) if Timestamp::now() < at => {
                self.whole = Final::Later(at);
                Ok(End::Running)
            }
            Final::Later(_) => self.start_whole(work),
            // Пока он шёл, влили ещё задачу: его ответ — о прежнем коде.
            Final::Over(_, tip) if tip.is_some() && work.tip().ok() != tip => {
                self.say(None, "после полного прогона общую ветку сдвинули: проверяю заново");
                self.start_whole(work)
            }
            Final::Over(whole, _) => whole.and_then(|w| self.finish_whole(w)),
        };
        next.unwrap_or_else(|e| End::Stuck(format!("{e:#}")))
    }

    fn model(&self, is: &Issue) -> Option<String> {
        let rated = || self.rated.get(&is.id).map(|r| r.level).or(self.unrated.then_some(Level::Medium));
        self.picks.model(self.model.as_deref(), self.picks.level(is).or_else(rated)).map(str::to_owned)
    }

    fn wake(&mut self, issue: &str, session: &str, words: &Words) -> Result<String> {
        self.claude.wake(session, &words::wake(issue, words))
    }

    fn started(&mut self, issue: &str, session: &str) -> Result<()> {
        self.board.started(session, issue, Timestamp::now())
    }

    fn former(&mut self, since: Timestamp) -> Result<HashMap<String, (String, Timestamp)>> {
        let runs = self.board.runs(Timestamp::UNIX_EPOCH)?;
        let mut last = HashMap::new();
        for r in runs.into_iter().filter(|r| !r.side()) {
            last.insert(r.issue.clone(), r);
        }
        // Рабочую копию убирают после слияния: без неё сдавать нечего.
        let left = |issue: &str| self.work.as_ref().is_none_or(|w| w.dir(issue).exists());
        let open = last.into_values().filter(|r| r.ended.is_none() && r.started < since && left(&r.issue));
        Ok(open.map(|r| (r.issue, (r.session, r.started))).collect())
    }

    fn pulse(&mut self, session: &str) -> Option<Pulse> {
        if !self.journals.contains_key(session) {
            let full = self.claude.full_id(session)?;
            self.journals.insert(session.to_owned(), (full, Journal::default()));
        }
        let (full, journal) = self.journals.get_mut(session)?;
        journal.read(&self.claude.account_dir(), full);
        let pulse = journal.pulse_after(stop::read(self.board.dir(), full).as_ref())?;
        // Пределы расходов считаются по доске, а итог сессии записывается только в её конце.
        // Ключ — обе цены: у модели не из прайса `micros` всегда ноль, а растёт `guessed`.
        let cost = (pulse.micros, pulse.guessed);
        if self.priced.get(session) != Some(&cost)
            && self.board.measured(session, &Total::from(&*journal), None).is_ok()
        {
            self.priced.insert(session.to_owned(), cost);
        }
        Some(pulse)
    }

    fn spent(&mut self, since: Timestamp) -> Result<u64> {
        self.board.spent(since)
    }

    fn costs(&mut self) -> Result<HashMap<String, Vec<(String, Cost)>>> {
        self.board.costs()
    }

    fn delays(&mut self, delays: &[Delay]) -> Result<()> {
        self.board.save_delays(delays)
    }

    fn limits(&mut self) -> Result<Limits> {
        let now = Timestamp::now();
        let limits = self.claude.limits(now)?;
        self.board.put(LIMITS, &(now, &limits))?;
        Ok(limits)
    }

    fn question(&mut self, issue: &str) -> Result<Option<String>> {
        bd::question(&self.claude.project, issue)
    }

    fn report(&mut self, issue: &str) -> Option<Report> {
        // Не прочиталось — остаётся слово READY в журнале.
        self.board.note(&report::note(issue)).ok().flatten()
    }

    fn answer(&mut self, issue: &str, text: &str) -> Result<()> {
        bd::answer(&self.claude.project, issue, text)
    }

    fn demands(&mut self) -> Result<Vec<(i64, Demand)>> {
        self.board.demands()
    }

    fn settle(&mut self, demand: i64) -> Result<()> {
        self.board.settle(demand)
    }

    fn finished(&mut self, issue: &str, session: &str) -> Result<()> {
        measure(&self.board, &self.claude, session, Some(Timestamp::now()))?;
        self.done(issue, Some(session))
    }

    fn retire(&mut self, session: &str) -> Result<()> {
        measure(&self.board, &self.claude, session, None)?;
        self.journals.remove(session);
        self.claude.stop(session)
    }

    fn forget(&mut self, issue: &str) -> Result<()> {
        self.sweep(Some(issue)).map(drop)
    }

    fn interrupted(&self) -> bool {
        self.signal.load(Ordering::SeqCst)
    }

    fn replaced(&self) -> bool {
        self.board.replaced()
    }

    fn keep_awake(&mut self, on: bool) {
        if on && self.awake.is_none() {
            // -w: закончится вместе с нами, даже если нас убьют. Не запустился — просто уснём.
            let pid = process::id().to_string();
            self.awake = process::Command::new("caffeinate").args(["-i", "-w", &pid]).stdin(Stdio::null()).spawn().ok();
        } else if !on && let Some(mut child) = self.awake.take() {
            // Мог закончиться и сам.
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn guarded(&mut self, agent: &Agent) -> Result<bool> {
        // Без процесса сессии нет и проверки.
        agent.pid.map_or(Ok(false), |pid| proc::under(pid, light::GUARD))
    }

    fn running(&mut self, agent: &Agent) -> Result<bool> {
        let pid = agent.pid.context("у занятой сессии нет процесса")?;
        proc::under(pid, claude::COMMAND_MARK)
    }

    fn overloaded(&mut self) -> bool {
        machine::overloaded()
    }

    fn free_space(&mut self) -> Option<u64> {
        self.work.as_ref().and_then(|_| machine::free(&self.claude.project))
    }

    fn save(&mut self, queue: &Queue) -> Result<()> {
        summary::track(&self.board, queue, Timestamp::now())?;
        self.board.save(queue)
    }

    fn call(&mut self, issue: Option<&str>, why: &str) -> Result<()> {
        if self.quiet {
            return Ok(());
        }
        let project = self.claude.project.file_name().unwrap_or_default().to_string_lossy();
        // Причину мог написать агент: в скрипт она не попадает, а приходит ему аргументом.
        let script = ["on run argv", "display notification (item 2 of argv) with title (item 1 of argv)", "end run"];
        let mut args: Vec<String> = script.iter().flat_map(|l| ["-e".to_owned(), (*l).to_owned()]).collect();
        args.extend(["bdvr".to_owned(), plain(&words::call(&project, issue, why))]);
        let dir = self.claude.project.clone();
        proc::run(&proc::Cmd { program: "osascript".into(), args, only: None, env: vec![], dir, timeout: CALL_TIME })?;
        Ok(())
    }

    fn wrote(&mut self, session: &str) -> Option<Timestamp> {
        self.journals.get(session)?.1.active()
    }

    fn phase(&mut self, issue: &str, at: Timestamp, phase: Phase) {
        let key = spans::note(issue);
        let kept = self.board.note::<Vec<Mark>>(&key).and_then(|marks| {
            let mut marks = marks.unwrap_or_default();
            if spans::push(&mut marks, at, phase) { self.board.put(&key, &marks) } else { Ok(()) }
        });
        // Без отметки пропадёт только разбор времени: работу это не останавливает.
        if let Err(e) = kept {
            eprintln!("{e:#}");
        }
    }

    fn slept(&mut self, from: Timestamp, to: Timestamp) {
        let kept = self.board.note::<Vec<Sleep>>(spans::SLEEPS).and_then(|sleeps| {
            let mut sleeps = sleeps.unwrap_or_default();
            sleeps.push((from, to));
            self.board.put(spans::SLEEPS, &sleeps)
        });
        if let Err(e) = kept {
            eprintln!("{e:#}");
        }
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

fn show_setup(report: &setup::Report) {
    for l in &report.loaded {
        println!("{:>5} строк {:>6} знаков  {}", l.lines, l.chars, l.path);
    }
    if !report.loaded.is_empty() {
        println!("{:>5} строк {:>6} знаков  всего в начале каждой сессии\n", report.lines, report.chars);
    }
    for f in &report.findings {
        let mark = match f.level {
            setup::Level::Stop => "стоп",
            setup::Level::Fix => "исправить",
            setup::Level::Note => "к сведению",
        };
        println!("{mark}: {}\n    {}", f.what, f.how);
    }
    if report.ready() {
        println!("\nочередь начинать можно");
    } else {
        println!("\nочередь начинать нельзя: сначала уберите «стоп»");
    }
}

/// Одна сессия изучает проект и правит его инструкции. Ей хватает чтения и правки файлов:
/// команд она не запускает, поэтому потолок цены и разрешение на правки — весь её доступ.
fn apply_setup(
    project: &Path,
    account: &Path,
    main_account: bool,
    report: &setup::Report,
    model: &str,
    budget: f64,
) -> Result<ExitCode> {
    let mut claude = process::Command::new("claude");
    environ::limit(&mut claude, &environ::added(project));
    if main_account {
        // Основному аккаунту переменная мешает: с ней Claude Code ищет настройки не там.
        claude.env_remove("CLAUDE_CONFIG_DIR");
    }
    for var in bdvr::claude::SWAPS {
        claude.env_remove(var);
    }
    claude.env(bdvr::claude::NO_MEMORY.0, bdvr::claude::NO_MEMORY.1);
    let status = claude
        .current_dir(project)
        .args(["-p", &setup::prompt(report, budget), "--model", model])
        .args(["--tools", "Read,Grep,Glob,Edit,Write", "--permission-mode", "acceptEdits"])
        .args(["--strict-mcp-config", "--no-session-persistence", "--max-budget-usd", &budget.to_string()])
        // Настройки проекта могут запускать команды (хуки, apiKeyHelper): сессия настройки берёт
        // только настройки человека и идёт без хуков.
        .args(["--setting-sources", "user", "--settings", r#"{"disableAllHooks":true}"#])
        .stdin(Stdio::null())
        .status()
        .context("не запустился claude")?;
    ensure!(status.success(), "сессия настройки закончилась ошибкой");
    setup::runnable(project);
    setup::prime(project).context("короткая справка beads не записана")?;
    println!();
    let after = setup_report(project, account);
    show_setup(&after);
    println!(
        "\nправки не закоммичены: посмотрите git status и git diff и закоммитьте: сессии задач видят только коммит"
    );
    Ok(if after.ready() { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

/// Проверка проекта и компьютера одним отчётом.
fn setup_report(project: &Path, account: &Path) -> setup::Report {
    let mut report = setup::check(project);
    report.findings.extend(setup::environment());
    report.findings.extend(setup::flow_skills(project, account));
    report.findings.sort_by_key(|f| f.level);
    report
}
