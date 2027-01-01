//! Команды `bdvr` — первый клиент ядра: разбор аргументов и вызовы.

/// `println!` и `eprintln!` всей программы: закрытый вывод — не сбой. `bdvr log | head` закрывает трубу
/// раньше времени, а очередь и с закрытым терминалом ещё доводит начатое слияние. Вернуть для этого
/// SIGPIPE нельзя: он убивал бы и за запись во вход дочерней программы.
macro_rules! println {
    () => { crate::put(std::io::stdout(), format_args!("")) };
    ($($text:tt)+) => { crate::put(std::io::stdout(), format_args!($($text)+)) };
}
macro_rules! eprintln {
    ($($text:tt)+) => { crate::put(std::io::stderr(), format_args!($($text)+)) };
}

mod app;
mod ui;

use std::ffi::OsString;
use std::fmt::Arguments;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{self, ExitCode};

use anyhow::{Context, Result, ensure};
use app::checks_of;
use app::{branches, commands, queue};
use bdvr::bench::{self};
use bdvr::board::Board;
use bdvr::forest::{Forest, Target};
use bdvr::settings::{self};
use bdvr::tasks::Door;
use bdvr::words::{self};
use bdvr::work::{self};
use clap::error::ErrorKind;
use clap::{Args, CommandFactory, Parser, Subcommand, ValueEnum};

/// Ведёт задачи проекта одну за другой: каждую — в новой фоновой сессии Claude Code.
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
    /// Убрать критерий, по которому не проходит работа: запись в задаче, остальные проверит очередь
    Drop {
        issue: String,
        /// Почему: попадёт в запись
        #[arg(long)]
        why: Option<String>,
    },
}

#[derive(Subcommand)]
enum TaskOp {
    /// Перенести все задачи из beads в своё хранилище и сверить каждую; beads только читается
    Import {
        /// Заменить хранилище, в котором уже есть изменения: они пропадут
        #[arg(long, conflicts_with = "dry_run")]
        force: bool,
        /// Только посчитать и сверить, ничего не записывая
        #[arg(long)]
        dry_run: bool,
        /// Читать не beads, а файл bdvr task export
        #[arg(long, value_name = "ФАЙЛ")]
        from: Option<PathBuf>,
    },
    /// Копии своего хранилища: дата, размер и число задач
    Backup,
    /// Проверить копию и вернуть базу из неё; прежняя остаётся среди копий
    Restore {
        /// Имя из bdvr task backup
        #[arg(value_name = "КОПИЯ")]
        copy: String,
    },
    /// Выгрузить все задачи в файл: по строке JSON на задачу с комментариями, связями и журналом
    Export {
        #[arg(value_name = "ФАЙЛ")]
        file: PathBuf,
    },
    /// Суть, критерии, связи и последние комментарии задач
    Show {
        #[arg(required = true, value_name = "ID")]
        issues: Vec<String>,
        /// Вся переписка, а не последние комментарии
        #[arg(long)]
        comments: bool,
        /// Ещё и журнал изменений
        #[arg(long)]
        log: bool,
        /// Для программ: всё целиком, комментарии все
        #[arg(long)]
        json: bool,
    },
    /// Строка на задачу: незакрытые, не больше 50
    List {
        /// Только задачи эпика, и вложенные глубже
        #[arg(long, value_name = "ID")]
        epic: Option<String>,
        /// Только с этой меткой
        #[arg(long, value_name = "МЕТКА")]
        label: Option<String>,
        /// Только с этим статусом, в том числе closed
        #[arg(long, value_parser = ["open", "in_progress", "blocked", "deferred", "closed"])]
        status: Option<String>,
        /// Только готовые к работе: открыты и ничего не ждут
        #[arg(long)]
        ready: bool,
        /// Для программ: все отобранные
        #[arg(long)]
        json: bool,
    },
    /// Найти по словам в названии, тексте и комментариях, и закрытые: до 8 строк
    Find {
        #[arg(required = true, value_name = "СЛОВО")]
        words: Vec<String>,
        /// Для программ: все найденные
        #[arg(long)]
        json: bool,
    },
    /// Завести задачу; печатает её ID
    New {
        #[arg(value_name = "НАЗВАНИЕ")]
        title: String,
        /// В этой задаче: ID получит номер в ней, метки перейдут от неё
        #[arg(long, value_name = "ID")]
        parent: Option<String>,
        /// Слово для ID вместо случайных знаков
        #[arg(long, value_name = "СЛОВО", conflicts_with = "parent")]
        name: Option<String>,
        #[arg(long = "type", value_name = "ТИП", default_value = "task")]
        issue_type: String,
        /// От 0 (срочно) до 4; можно P1
        #[arg(long, default_value = "2", value_parser = priority)]
        priority: i64,
        /// Метки через запятую или несколькими --label
        #[arg(long = "label", value_name = "МЕТКА", value_delimiter = ',')]
        labels: Vec<String>,
        /// Что должно быть сделано раньше
        #[arg(long, value_name = "ID")]
        blocked_by: Vec<String>,
        /// Завести, даже если такая задача уже есть или сделана
        #[arg(long)]
        new: bool,
        #[command(flatten)]
        texts: Texts,
    },
    /// Поменять поля, статус, метки и родителя
    Edit {
        #[arg(value_name = "ID")]
        issue: String,
        #[arg(long, value_name = "НАЗВАНИЕ")]
        title: Option<String>,
        #[arg(long = "type", value_name = "ТИП")]
        issue_type: Option<String>,
        #[arg(long, value_parser = priority)]
        priority: Option<i64>,
        /// Закрывает только close
        #[arg(long, value_parser = ["open", "in_progress", "blocked", "deferred"])]
        status: Option<String>,
        #[arg(long = "add-label", value_name = "МЕТКА", value_delimiter = ',')]
        add_labels: Vec<String>,
        #[arg(long = "remove-label", value_name = "МЕТКА", value_delimiter = ',')]
        remove_labels: Vec<String>,
        /// Переложить в эту задачу; пустая строка — вынуть
        #[arg(long, value_name = "ID")]
        parent: Option<String>,
        /// Дописать к заметкам с новой строки
        #[arg(long, value_name = "ТЕКСТ", conflicts_with_all = ["notes", "notes_file"])]
        append_notes: Option<String>,
        #[arg(long, value_name = "ФАЙЛ", conflicts_with_all = ["append_notes", "notes", "notes_file"])]
        append_notes_file: Option<PathBuf>,
        #[command(flatten)]
        texts: Texts,
    },
    /// Добавить комментарий; без текста и --file читает стандартный ввод
    Note {
        #[arg(value_name = "ID")]
        issue: String,
        #[arg(value_name = "ТЕКСТ", conflicts_with = "file")]
        text: Option<String>,
        /// Текст из файла; «-» — стандартный ввод
        #[arg(long, short, value_name = "ФАЙЛ")]
        file: Option<PathBuf>,
    },
    /// Связать задачи: первая ждёт вторую
    Link {
        #[arg(value_name = "ID")]
        issue: String,
        #[arg(value_name = "БЛОКЕР")]
        on: String,
        /// Вид связи
        #[arg(long, default_value = "blocks",
              value_parser = ["blocks", "parent-child", "related", "discovered-from", "duplicates"])]
        kind: String,
        /// Убрать связь
        #[arg(long)]
        remove: bool,
    },
    /// Закрыть задачи
    Close {
        #[arg(required = true, value_name = "ID")]
        issues: Vec<String>,
        /// Закрыть одну задачу как дубль другой
        #[arg(long, value_name = "ID")]
        duplicate_of: Option<String>,
    },
    /// Открыть закрытые задачи
    Reopen {
        #[arg(required = true, value_name = "ID")]
        issues: Vec<String>,
    },
    /// Отложить задачи
    Defer {
        #[arg(required = true, value_name = "ID")]
        issues: Vec<String>,
    },
    /// Вернуть отложенные
    Undefer {
        #[arg(required = true, value_name = "ID")]
        issues: Vec<String>,
    },
}

/// Длинные тексты задачи: строкой или из файла, «-» вместо файла — стандартный ввод.
#[derive(Args)]
struct Texts {
    #[arg(long, value_name = "ТЕКСТ", conflicts_with = "description_file")]
    description: Option<String>,
    #[arg(long, value_name = "ФАЙЛ")]
    description_file: Option<PathBuf>,
    #[arg(long, value_name = "ТЕКСТ", conflicts_with = "design_file")]
    design: Option<String>,
    #[arg(long, value_name = "ФАЙЛ")]
    design_file: Option<PathBuf>,
    /// Критерии приёмки
    #[arg(long, value_name = "ТЕКСТ", conflicts_with = "acceptance_file")]
    acceptance: Option<String>,
    #[arg(long, value_name = "ФАЙЛ")]
    acceptance_file: Option<PathBuf>,
    #[arg(long, value_name = "ТЕКСТ", conflicts_with = "notes_file")]
    notes: Option<String>,
    #[arg(long, value_name = "ФАЙЛ")]
    notes_file: Option<PathBuf>,
}

fn priority(text: &str) -> Result<i64, std::num::ParseIntError> {
    text.strip_prefix(['P', 'p']).unwrap_or(text).parse()
}

#[derive(Subcommand)]
enum ConfigOp {
    /// Записать значение в файл настроек
    Set {
        key: String,
        #[arg(allow_hyphen_values = true)]
        value: String,
        /// В файл проекта .bdvr/config.json, а не в свой; можно писать --project
        #[arg(long)]
        in_project: bool,
    },
    /// Убрать настройку из файла: снова действует следующая по порядку
    Unset {
        key: String,
        /// Из файла проекта .bdvr/config.json; можно писать --project
        #[arg(long)]
        in_project: bool,
    },
    /// Перенести настройки из прежней программы bdv; её файл не меняется
    Import,
    /// Замерить, сколько токенов в начале сессии с настройками session.*: короткие платные сессии
    Measure,
}

/// Режим задачи для `bdvr mode`.
#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Mode {
    Steps,
    Stop,
    Auto,
}

#[derive(Subcommand)]
enum Command {
    /// Настройки: .bdvr/config.json проекта и ~/.config/bdvr/config.json. Из них берёт умолчания bdvr run
    #[command(args_conflicts_with_subcommands = true)]
    Config {
        /// Только эта настройка
        key: Option<String>,
        #[command(subcommand)]
        op: Option<ConfigOp>,
    },
    /// Порядок веток: какой действует и какие есть. С именем — записать его в настройки проекта
    ///
    /// Готовые: git-flow, review (сначала смотрите вы), pr (через pull request), trunk (одна ветка).
    Flow {
        /// git-flow, review, pr или trunk
        name: Option<String>,
        /// Отправлять на сервер: ветку спецификации после каждой задачи и основную, когда в неё влито готовое
        #[arg(long, requires = "name")]
        push: bool,
        /// Главная ветка, если она не master и не main
        #[arg(long, value_name = "ВЕТКА", requires = "name")]
        main: Option<String>,
    },
    /// Выпустить версию: рабочая ветка целиком уходит в ветку выпусков, на неё встаёт тег. Без номера — что войдёт
    Release {
        /// Номер, например 1.2.0
        version: Option<String>,
        /// Поставить версию на то, что в ветке выпусков уже есть: после срочного исправления
        #[arg(long, requires = "version")]
        fix: bool,
        /// Согласиться с изменениями в хуках и настройках git, которые назвал прошлый запуск
        #[arg(long, requires = "version")]
        agree: bool,
    },
    /// Открыть экран: что ждёт вас, что в работе, что дальше
    Ui,
    /// Незакрытые задачи проекта одним списком: что ждёт вас, что в работе, что дальше
    List {
        /// Показать и отложенные
        #[arg(long)]
        deferred: bool,
    },
    /// Задачи своего хранилища bdvr: читать и менять. Очередь берёт их при tasks.store = own
    #[command(subcommand)]
    Task(Box<TaskOp>),
    /// Показать задачи по порядку выполнения
    Next(TargetArgs),
    /// Проверить, готовы ли задачи к очереди; ничего не меняет. Код 0 — ошибок нет, 1 — есть, 2 — неверные аргументы
    Check {
        #[command(flatten)]
        target: Checked,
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
        how: Box<Asked>,
        #[command(flatten)]
        budget: Budget,
        /// Только показать команду первой сессии, ничего не запуская
        #[arg(long)]
        dry_run: bool,
        /// Вести очередь в фоне: терминал можно закрыть
        #[arg(short, long, conflicts_with = "dry_run")]
        detach: bool,
    },
    /// Начать готовое самой, если настали часы очереди. Зовёт программа со значком в строке меню
    #[command(hide = true)]
    Wake,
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
        /// Дать ещё столько кругов «ревью — исправление»
        #[arg(long, value_name = "N", conflicts_with = "no_review", value_parser = clap::value_parser!(u32).range(1..=3))]
        rounds: Option<u32>,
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
        /// Задачу, что не прошла проверку, отдать модели на ступень сильнее: та же ветка, новая сессия
        #[arg(long, conflicts_with = "checks")]
        stronger: bool,
    },
    /// Писать код задачи самому: очередь готовит ветку и рабочую копию и проверяет сохранённое
    Mine {
        issue: String,
        /// Сдать написанное: проверки, приёмка и слияние, как после агента
        #[arg(long)]
        check: bool,
        /// Дальше пусть пишет агент: в той же копии, с того места, где вы остановились
        #[arg(long, conflicts_with = "check")]
        agent: bool,
    },
    /// Как вести задачи: `steps` — «По шагам», сначала план, код после согласия; `stop` — остановка только
    /// перед слиянием; `auto` — без остановок
    Mode {
        mode: Mode,
        #[arg(required = true)]
        issues: Vec<String>,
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
        /// Все проекты с очередью, первыми — те, что ждут вас; читаются только доски bdvr
        #[arg(long, conflicts_with = "sessions")]
        all: bool,
    },
    /// Показать события очереди или одной задачи
    Log { issue: Option<String> },
    /// Показать проверки, которые упали и прошли на том же коде: их чинит человек, а не сессия задачи
    Flaky {
        /// Очистить список
        #[arg(long)]
        clear: bool,
        /// Завести отложенную задачу о проверке, что мигнула у этой задачи, не дожидаясь третьего раза
        #[arg(long, value_name = "ЗАДАЧА", conflicts_with = "clear")]
        task: Option<String>,
    },
    /// Показать, чего стоила каждая задача, и сводку по сложности, а с ID — на что ушли запросы её сессий
    Spend {
        issue: Option<String>,
        /// Сравнить задачи, начатые до этого дня и с него (включительно, по часам этого Mac): ГГГГ-ММ-ДД
        #[arg(long, value_name = "ГГГГ-ММ-ДД")]
        since: Option<String>,
        /// Все итоги целиком: для скриптов и агентов
        #[arg(long)]
        json: bool,
    },
    /// Сводка за ночь: что сделано, что стоит, сколько токенов ушло, какой код прочесть
    Digest {
        /// С какого времени: 18:00, 2026-12-21 или "2026-12-21 18:00"; по умолчанию — вчера в 18:00
        #[arg(long)]
        since: Option<String>,
        /// Итоги недели: с 18:00 семь дней назад
        #[arg(long, conflicts_with = "since")]
        week: bool,
        /// То же для скриптов и бота
        #[arg(long)]
        json: bool,
    },
    /// Сдать итог задачи: JSON со стандартного ввода, его зовёт сама сессия
    ///
    /// Поля: status (ready или question), changed, verified, not_verified — списки строк, noticed — такой же список, если
    /// есть что назвать, question —
    /// текст вопроса; с вопросом можно options — 2–4 готовых ответа, первый советует агент. Неверный отчёт не сохраняется, код возврата 1.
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
    ///
    /// Ещё показывает, что решает человек, и пути из документов, которых нет: это не удаляется.
    Clean {
        /// Удалить; без него — только список
        #[arg(long)]
        yes: bool,
        /// Список для программ: виды с размерами, что остаётся и почему, что решаете вы
        #[arg(long, conflicts_with = "yes")]
        json: bool,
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
    /// Проверить архитектуру: до пяти пунктов о границах частей, взятый пункт становится эпиком
    ///
    /// Одна платная сессия только читает код, потолок — $3. В beads без --take ничего не пишется.
    Arch {
        /// Только назвать модель и потолок цены: без сессии
        #[arg(long)]
        dry_run: bool,
        /// Предлагать проверку после каждых N влитых спецификаций; 0 — выключить (так и по умолчанию)
        #[arg(long, value_name = "N", conflicts_with = "dry_run")]
        every: Option<u32>,
        /// Завести отложенный эпик из пункта с этим номером
        #[arg(long, value_name = "НОМЕР", conflicts_with_all = ["dry_run", "every"])]
        take: Option<usize>,
    },
    /// Где сессиям было трудно и что поправить в проверках, правилах и инструментах
    ///
    /// Программа собирает свидетельства, одна платная сессия только читает (потолок — $3) и даёт до пяти
    /// предложений. Без эпика и --since — с прошлого разбора. Сама правил и настроек не меняет.
    Retro {
        /// Разобрать задачи этого закрытого эпика
        epic: Option<String>,
        /// Разобрать случившееся с этого времени: 18:00, 2026-12-21 или "2026-12-21 18:00"
        #[arg(long, conflicts_with = "epic")]
        since: Option<String>,
        /// Только напечатать собранное и потолок цены: без сессии
        #[arg(long)]
        dry_run: bool,
        /// Завести отложенную задачу из предложения с этим номером
        #[arg(long, value_name = "НОМЕР", conflicts_with_all = ["epic", "since", "dry_run"])]
        take: Option<usize>,
    },
    /// Убрать из основной ветки одну влитую задачу: один коммит, остальные задачи остаются
    ///
    /// Перед этим на результате проходит .bdvr/check. Задача открывается снова с меткой ready-for-human.
    Revert {
        issue: String,
        /// Из какой ветки убрать; без него — из основной: queue.base, а не задана — develop
        #[arg(long, value_name = "ВЕТКА")]
        base: Option<String>,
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
    /// Поделить слишком большую задачу на части по порядку критериев
    Split {
        #[arg(value_name = "ID")]
        issue: String,
        /// Только показать деление
        #[arg(long)]
        dry_run: bool,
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
    /// Записать баг одной командой: ветку, коммит, версию и файлы соберёт скрипт
    ///
    /// Похожий открытый баг не заводится второй раз: программа называет его и команду, которая допишет в него.
    Bug {
        /// Что случилось, словами
        text: String,
        /// Лог: в задачу пойдёт последняя ошибка из него
        #[arg(long, value_name = "ФАЙЛ")]
        log: Option<PathBuf>,
        /// Снимок экрана: в задаче будет путь к нему
        #[arg(long, value_name = "СНИМОК")]
        shot: Option<PathBuf>,
        /// Только показать задачу, ничего не записывая
        #[arg(long)]
        dry_run: bool,
        /// Завести новый, даже если есть похожий
        #[arg(long)]
        new: bool,
        /// Дописать в эту задачу вместо новой
        #[arg(long, value_name = "ID", conflicts_with = "new")]
        to: Option<String>,
        /// Срочный: очередь возьмёт его первым из готовых, начатое не прерывая
        #[arg(long)]
        urgent: bool,
    },
    /// Записать находку ручной проверки; без текста — показать неразобранные
    ///
    /// Находка — не задача: в списке и очереди её нет. Время, ветку и коммит программа записывает сама.
    Found {
        /// Что заметили, словами
        text: Option<String>,
        /// Приложить снимок (png, jpg, gif, webp до 20 МБ); можно повторять
        #[arg(long, value_name = "ФАЙЛ")]
        shot: Vec<PathBuf>,
        /// Убрать находку с этим номером
        #[arg(long, value_name = "НОМЕР", conflicts_with_all = ["text", "shot"])]
        drop: Option<u64>,
        /// Разобрать находки в черновик задач: одна платная сессия только читает (потолок — $3)
        #[arg(long, conflicts_with_all = ["text", "shot", "drop", "take"])]
        sort: bool,
        /// С --sort: только напечатать постановку и потолок цены, без сессии
        #[arg(long, requires = "sort")]
        dry_run: bool,
        /// Завести задачи из пунктов черновика: номера через запятую или all — все, кроме вопросов
        #[arg(long, value_name = "НОМЕРА", conflicts_with_all = ["text", "shot", "drop"])]
        take: Option<String>,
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
        /// Остальное — поля задачи, как у bd create, например --body-file -
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        flags: Vec<String>,
    },
    /// Забыть очередь; сессии продолжат работать
    Stop,
    /// Проверить, готов ли проект к очереди и что сессия получает в начале контекста
    Setup {
        #[arg(long, conflicts_with_all = ["prompt", "apply", "skills"])]
        json: bool,
        /// Перенести в .claude правила и скиллы, которые сессия настройки оставила в .bdvr/setup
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
        #[arg(long, default_value = bdvr::setup::MODEL, requires = "apply")]
        model: String,
        /// Потолок цены сессии для --apply, в долларах
        #[arg(long, default_value_t = bdvr::setup::BUDGET, requires = "apply")]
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

/// Цель `check`: без неё — все задачи проекта.
#[derive(Args)]
#[group(multiple = false)]
struct Checked {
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

impl From<Checked> for TargetArgs {
    fn from(Checked { epic, group, all }: Checked) -> Self {
        let all = all || (epic.is_none() && group.is_none());
        Self { epic, group, all }
    }
}

/// Флаги запуска. Незаданный берётся из настроек `queue.*`, поэтому у них нет умолчаний `clap`.
#[derive(Args, Default)]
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
    /// Аккаунт Claude Code из accounts настроек или main; по умолчанию — queue.account, без него — CLAUDE_CONFIG_DIR
    #[arg(long, value_name = "ИМЯ")]
    account: Option<String>,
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
    /// Команда Bash ответила: длинный ответ — в файл
    Output { limit: usize },
}

fn put(mut to: impl Write, line: Arguments<'_>) {
    let _ = writeln!(to, "{line}");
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
        return Ok(commands::mark_stop(board));
    }
    if let Some(Command::Hook(HookOp::Output { limit })) = &cli.command {
        return Ok(commands::shorten(*limit));
    }
    let here = match cli.project {
        Some(p) => p.canonicalize().with_context(|| format!("нет папки {}", p.display()))?,
        None => std::env::current_dir()?,
    };
    let project = project_root(&here);
    let home = std::env::home_dir().context("нет домашней папки")?;
    let root = home.join(".config/bdvr");
    // Только командам, которым нужны задачи: за дверью — вызов git и чтение доски.
    let tasks = || Door::of(&home, &project);
    // Доска очереди названа по папке, а BEADS_DIR сессий лежит в ней: из рабочей копии это пустые двойники.
    let main = work::main_folder(&project);
    // Ветку для слияния берут из этой папки, поэтому очередь не уводят в основную молча, а отказывают.
    let here_only = |command: &str| {
        ensure!(main == project, words::run_from_copy(&words::at_project(command, &main)));
        anyhow::Ok(())
    };
    // Подсказки и тексты сессиям называют команды того хранилища, что выбрано в проекте.
    bdvr::tasks::speak(tasks().map(|door| door.kind()).unwrap_or_default());
    match cli.command.unwrap_or(Command::Ui) {
        Command::Config { key, op } => commands::config_cmd(&home, &root, &project, key.as_deref(), op)?,
        Command::Flow { name, push, main } => branches::flow(&home, &project, name.as_deref(), push, main)?,
        Command::Release { version, fix, agree } => {
            return branches::release(&root, &home, &main, version.as_deref(), fix, agree);
        }
        Command::Ui => ui::run(&main, &project, &home, &root)?,
        Command::Hook(_) => unreachable!("разобрано выше"),
        Command::Accept(op) => {
            let main = work::main_tree(&project);
            return commands::accept_cmd(op, &home, &main, &tasks()?.at(&main), &here);
        }
        Command::Spec { title, name, flags } => {
            commands::spec(&tasks()?.at(&work::main_tree(&project)), &title, name.as_deref(), &flags)?
        }
        Command::Bug { text, log, shot, dry_run, new, to, urgent } => {
            let ask = commands::BugAsk { text, log, shot, dry_run, new, to, urgent };
            return commands::bug(&root, &project, &tasks()?.at(&work::main_tree(&project)), &ask);
        }
        Command::Found { sort: true, dry_run, .. } => {
            commands::found_sort(&root, &home, main.clone(), &tasks()?, dry_run)?
        }
        Command::Found { take: Some(which), .. } => {
            commands::found_take(&root, &main, &tasks()?.at(&work::main_tree(&project)), &which)?
        }
        Command::Found { text, shot, drop, .. } => {
            commands::found(&root, &main, &project, text.as_deref(), &shot, drop)?
        }
        Command::List { deferred } => commands::list(&root, &home, &main, &tasks()?, deferred)?,
        Command::Task(op) => commands::task_cmd(&home, &root, &project, *op)?,
        Command::Next(target) => commands::next(&root, &main, &tasks()?, target)?,
        Command::Check { target, json } => {
            let target = target.into();
            return Ok(commands::check(&root, &project, tasks(), &target, json));
        }
        Command::Run { issues, target, how, budget, dry_run, detach } => {
            here_only("bdvr run")?;
            return queue::start(&root, &home, &project, issues, target, *how, budget, dry_run, detach, None);
        }
        Command::Wake => {
            here_only("bdvr wake")?;
            return queue::wake(&root, &home, &project);
        }
        Command::Resume { parallel, budget, no_review, rounds, detach, stay } => {
            here_only("bdvr resume")?;
            return queue::resume(&root, &home, &project, parallel, budget, no_review, rounds, detach, stay);
        }
        Command::Pause => queue::pause(&root, &main)?,
        Command::Answer { issue, text } => queue::answer(&root, &main, &tasks()?, &issue, text)?,
        Command::Retry { issue, checks, stronger } => queue::retry(&root, &main, &tasks()?, &issue, checks, stronger)?,
        Command::Mine { issue, check, agent } => queue::mine(&root, &main, &tasks()?, &issue, check, agent)?,
        Command::Mode { mode, issues } => commands::mode(&root, &main, &tasks()?, mode, &issues)?,
        Command::Wait { timeout } => return queue::wait(&Board::open(&root, &main)?, timeout),
        Command::Status { json, all: true, .. } => commands::status_all(&root, json)?,
        Command::Status { json, sessions: true, .. } => commands::sessions(&root, &home, &main, &tasks()?, json)?,
        Command::Status { json, .. } => commands::status(&root, &home, main, json)?,
        Command::Log { issue } => commands::log(&root, &main, &tasks()?, issue)?,
        Command::Flaky { task: Some(issue), .. } => commands::file_flaky(&root, &main, &tasks()?, &issue)?,
        Command::Flaky { clear, .. } => commands::flaky(&root, &main, clear)?,
        Command::Spend { issue, since, json } => {
            return commands::spend(&root, &home, main.clone(), &tasks()?, issue, since, json);
        }
        Command::Digest { since, week, json } => commands::digest(&root, &main, since, week, json)?,
        Command::Report { issue } => {
            return commands::hand_in(&root, &main, &tasks()?, &issue);
        }
        Command::Bench { set, add, model, effort, runs, cap, agree } => {
            return commands::bench(&root, &home, &main, &tasks()?, set, add, model, effort, runs, cap, agree);
        }
        Command::Tidy { every: Some(n), .. } => commands::tidy_every(&root, &main, n)?,
        Command::Tidy { dry_run: true, .. } => commands::tidy_dry_run(&main, &tasks()?)?,
        Command::Tidy { .. } => commands::tidy(&root, &home, main.clone(), &tasks()?)?,
        Command::Arch { every: Some(n), .. } => commands::arch_every(&root, &main, n)?,
        Command::Arch { take: Some(n), .. } => commands::arch_take(&root, &main, &tasks()?, n)?,
        Command::Arch { dry_run: true, .. } => println!("{}", words::arch_cost()),
        Command::Arch { .. } => commands::arch(&root, &home, main.clone(), &tasks()?)?,
        Command::Retro { take: Some(n), .. } => commands::retro_take(&root, &main, &tasks()?, n)?,
        Command::Retro { epic, since, dry_run, .. } => {
            commands::retro(&root, &home, main.clone(), &tasks()?, epic, since, dry_run)?
        }
        Command::Clean { yes, json } => commands::clean(&root, &home, &main, &tasks()?, yes, json)?,
        Command::Revert { issue, base } => {
            return commands::undo(&root, &home, &main, &tasks()?, &issue, base.as_deref());
        }
        Command::Drop { issue } => commands::drop_one(&root, &home, &main, &tasks()?, &issue)?,
        Command::Group { json, op } => commands::group_cmd(&tasks()?, json, op)?,
        Command::Split { issue, dry_run } => commands::split(&root, &home, &project, &tasks()?, &issue, dry_run)?,
        Command::Merge { issues, dry_run } => commands::merge(&root, &home, &project, &tasks()?, &issues, dry_run)?,
        Command::Stop => return queue::stop(&root, &main),
        Command::Setup { json, accept, skills, force, prompt, apply, model, budget } => {
            return commands::setup(&home, project, json, accept, skills, force, prompt, apply, model, budget);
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
