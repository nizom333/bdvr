//! Доска проекта: один файл SQLite, через который говорят очередь и экран.
//!
//! Очередь пишет сюда, что делает; экран читает и оставляет поручения. Друг о друге они не
//! знают, поэтому экран можно закрыть, а очередь — перезапустить. Задачи здесь не хранятся:
//! они в beads.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{self, File, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use jiff::Timestamp;
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};

use crate::engine::{Cost, Patience, Queue, Raise};
use crate::finish::Proof;
use crate::forest::Target;
use crate::found::Finding;
use crate::hours::Week;
use crate::journal::{Journal, Spend};
use crate::kinds::Rules;
use crate::machine::Strain;
use crate::pace::Window;
use crate::spans;
use crate::study::Study;
use crate::words::DONE;

/// Версия таблиц. Доску другой версии не открываем: молча испортить чужую хуже, чем отказать.
const VERSION: i64 = 1;

const TABLES: &str = "
    CREATE TABLE note (key TEXT PRIMARY KEY, body TEXT NOT NULL) STRICT;
    CREATE TABLE event (id INTEGER PRIMARY KEY, at INTEGER NOT NULL, issue TEXT, text TEXT NOT NULL) STRICT;
    CREATE INDEX event_issue ON event (issue, id);
    CREATE TABLE run (session TEXT PRIMARY KEY, issue TEXT NOT NULL, started INTEGER NOT NULL, ended INTEGER,
                      body TEXT NOT NULL DEFAULT '{}') STRICT;
    CREATE TABLE demand (id INTEGER PRIMARY KEY, body TEXT NOT NULL) STRICT;";

const QUEUE: &str = "queue";
/// Выключатель «сама»: кончив, очередь берёт следующий эпик или группу. `clear` его не трогает.
const CHAIN: &str = "chain";
/// Что человек убрал из очередей, которых уже нет; см. [`Board::dropped`].
const DROPPED: &str = "dropped";
/// Назначенный из окна запуск; `clear` его не трогает.
const PLAN: &str = "plan";
/// Куда вольётся готовое этой очереди; см. [`Board::base`].
const BASE: &str = "base";
const DELAYS: &str = "delays";
const STOOD: &str = "stood";
const SEEN: &str = "seen";
/// Начало записи о задаче, начатой заново: с какого времени считать расход.
const OVER: &str = "over ";
/// Подъёмы забытой очереди; см. [`Board::raised`].
const RAISED: &str = "raised";
const UNREVIEWED: &str = "unreviewed";
/// Отпечаток файла программы, которая ведёт очередь.
const PROGRAM: &str = "program";
/// Папки проектов, чьи очереди писали на эту доску. Старое имя папки у `/w/app.rs` и `/w/app-rs`
/// общее, поэтому их бывает больше одной.
const PROJECTS: &str = "projects";

/// Начало записи о нестабильной проверке; дальше — время в наносекундах, поэтому они идут по порядку.
const FLAKY: &str = "flaky ";

/// Начало записи о находке; дальше — её номер с нулями впереди, поэтому они идут по порядку.
const FOUND: &str = "found ";
/// Последний выданный номер находки.
const FOUND_LAST: &str = "found-last";

/// Начало записи о коммите, который прошёл полный прогон; дальше — он сам.
const FIT: &str = "fit ";

/// Начало имени ревью: в id сессий Claude Code пробелов нет.
const REVIEW: &str = "review ";
/// Начало записи о папке аккаунта, на котором запущена сессия; дальше — её id.
const HOME: &str = "account ";
/// Оценка сложности задач очереди: одна на несколько задач, поэтому ни одной из них.
const RATE: &str = "rate ";
/// Составление плана задачи «По шагам».
const DRAFT: &str = "draft ";

/// Сколько раз пробовать замок: экран проверяет, жива ли очередь, и на миг берёт его сам.
const LOCK_TRIES: u32 = 10;

/// Сколько раз и с какой паузой пробует [`Board::hold_waiting`]: вместе до полусекунды.
const HOLD_TRIES: u32 = 25;
const HOLD_PAUSE: Duration = Duration::from_millis(20);

/// Сколько раз пробовать включить WAL: рядом новую доску может создавать другой процесс.
const WAL_TRIES: u32 = 250;

/// По нему видно, что файл программы заменили, пока очередь идёт: `make install` не трогает
/// уже запущенный процесс.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Program {
    path: PathBuf,
    len: u64,
    modified: Timestamp,
}

impl Program {
    /// `None` — файл не читается.
    fn of(path: &Path) -> Option<Self> {
        let meta = fs::metadata(path).ok()?;
        let modified = Timestamp::try_from(meta.modified().ok()?).ok()?;
        Some(Self { path: path.to_owned(), len: meta.len(), modified })
    }
}

/// Запуск, что человек назначил на потом: кто поведёт доску, тот и поставит эту очередь.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub target: Target,
    /// `None` — сразу после нынешней.
    pub at: Option<Timestamp>,
    pub parallel: u8,
    /// Не звать: то же, что выбор «только в беде».
    pub accept: bool,
    /// «Звать меня: всегда».
    #[serde(default)]
    pub always: bool,
    /// «Ночью решать самой»: [`crate::engine::Queue::alone`].
    #[serde(default)]
    pub alone: bool,
}

/// Поручение человека очереди.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Demand {
    Pause,
    /// Новый срок и число мест очереди, что ещё не начинала; `at: None` — начать сейчас.
    Begin {
        at: Option<Timestamp>,
        parallel: u8,
        #[serde(default)]
        alone: bool,
    },
    /// Продолжить очередь и вернуть всё, что застряло.
    Resume {
        parallel: Option<u8>,
        /// `queue.ask`, если настройку поменяли.
        #[serde(default)]
        ask: Option<bool>,
        /// `queue.week_limit`, если настройку поменяли.
        #[serde(default)]
        week_limit: Option<u32>,
        /// Все настройки из [`Patience`].
        #[serde(default)]
        patience: Option<Patience>,
        /// `queue.hours`; записала прежняя версия или очередь без настроек — `None`.
        #[serde(default)]
        hours: Option<Week>,
        /// Новые пределы расходов в долларах.
        #[serde(default)]
        budget: Option<u32>,
        #[serde(default)]
        day_budget: Option<u32>,
        /// Очередь принимает убранные тесты и скиллы сама (`How::accepts`).
        #[serde(default)]
        accept: bool,
    },
    /// Забыть очередь.
    Stop,
    /// «Звать меня» поменяли (`how::call`). `accept` — проверить заново отложенное из-за одних убранных тестов;
    /// паузу не снимает.
    Call {
        accept: bool,
        #[serde(default)]
        always: bool,
    },
    /// Остановки по видам задач поменяли: в окне или в файлах перед `resume`.
    Rules {
        rules: Rules,
        /// Что из них сказал файл проекта.
        #[serde(default)]
        kept: Rules,
    },
    /// Вернуть отложенную задачу.
    Retry {
        issue: String,
    },
    /// Проверить работу задачи как есть и влить, не будя её сессию.
    Check {
        issue: String,
    },
    /// Ответ на вопрос задачи.
    Answer {
        issue: String,
        text: String,
    },
    /// Отдать не прошедшую проверку задачу модели сильнее.
    Stronger {
        issue: String,
    },
    /// `queue.stronger` поменяли с карточки задачи: идущая очередь берёт это сразу.
    Auto {
        stronger: bool,
    },
    /// Порядок запуска ждущих задач.
    Order {
        issues: Vec<String>,
    },
    /// Убрать задачу из очереди или вернуть убранную.
    Drop {
        issue: String,
    },
    /// «Делаю сам»: код задачи пишет человек. Сдаёт он её поручением `Check`.
    Take {
        issue: String,
    },
    /// «Дальше пусть пишет агент» — в той же рабочей копии.
    Give {
        issue: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub at: Timestamp,
    /// `None` — обо всей очереди.
    pub issue: Option<String>,
    pub text: String,
}

/// Сессия задачи. Журналы Claude Code удаляет через месяц, поэтому итог хранится здесь.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Run {
    pub session: String,
    pub issue: String,
    pub started: Timestamp,
    /// `None` — ещё идёт, или задачу убрали из очереди.
    pub ended: Option<Timestamp>,
    pub total: Total,
}

/// Сессия не на том аккаунте, на котором идёт очередь.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Away {
    pub session: String,
    /// Папка её аккаунта.
    pub account: PathBuf,
    /// Последняя у своей задачи и не закончена: может ещё работать.
    pub open: bool,
}

/// Проверка проекта, которая упала и прошла на том же коде.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Flaky {
    pub at: Timestamp,
    pub issue: String,
    /// Конец вывода падения. Имена тестов у каждого языка свои, поэтому вывод хранится как есть.
    pub tail: String,
}

/// Чего стоила сессия и чем закончилась.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Total {
    pub model: String,
    pub calls: usize,
    pub failed: u32,
    pub compactions: u32,
    pub spend: Spend,
    pub study: Study,
    /// Последние слова агента: что сделал, что решил сам, чего не проверил.
    pub report: String,
}

impl From<&Journal> for Total {
    fn from(j: &Journal) -> Self {
        Self {
            model: j.model().to_owned(),
            calls: j.calls().len(),
            failed: j.failed(),
            compactions: j.compactions(),
            spend: j.spend(),
            study: j.study(),
            report: j.report(),
        }
    }
}

/// Контекст больше этого — задача была велика для одной сессии. 100 тыс. — размер задачи по
/// скиллу `to-tickets` (github.com/mattpocock/skills, 21.12.2026); у ai-getaway-311.3 замер
/// 21.12.2026 показал 165,5 тыс. и одно сжатие.
pub const BIG_CONTEXT: u64 = 100_000;

/// Сколько стоили сессии одной задачи, вместе с ревью.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sum {
    pub spend: Spend,
    pub requests: u32,
    /// Из них токенов у ревью.
    pub looked: u64,
    /// И после возвратов.
    pub returned: u64,
    /// Самый большой контекст сессии, делавшей задачу, и сколько раз его сжимали.
    pub peak: u64,
    pub compactions: u32,
    /// Начало первой сессии, делавшей задачу.
    pub from: Option<Timestamp>,
    /// Последнее закрытие сессии.
    pub to: Option<Timestamp>,
}

impl<'a> FromIterator<&'a Run> for Sum {
    fn from_iter<I: IntoIterator<Item = &'a Run>>(runs: I) -> Self {
        let mut all = Self::default();
        for r in runs {
            all.spend += r.total.spend;
            all.requests += r.total.study.all.requests + r.total.study.helpers.requests;
            all.returned += r.total.study.returned;
            all.to = all.to.max(r.ended);
            if r.review() {
                all.looked += r.total.spend.tokens();
            } else if !r.side() {
                all.peak = all.peak.max(r.total.study.peak);
                all.compactions += r.total.compactions;
                all.from = Some(all.from.map_or(r.started, |from| from.min(r.started)));
            }
        }
        all
    }
}

impl Sum {
    /// Задача не поместилась в одну сессию.
    pub fn outgrown(&self) -> bool {
        self.peak > BIG_CONTEXT || self.compactions > 0
    }
}

impl Run {
    /// Это ревью, а не сессия, которая делала задачу.
    pub fn review(&self) -> bool {
        self.session.starts_with(REVIEW)
    }

    pub fn rating(&self) -> bool {
        self.session.starts_with(RATE)
    }

    pub fn planning(&self) -> bool {
        self.session.starts_with(DRAFT)
    }

    /// Без сессии, которая делала задачу: ни журнала, ни разбора у такой нет.
    pub fn side(&self) -> bool {
        self.review() || self.rating() || self.planning()
    }
}

/// Имя папки доски: конец пути, чтобы читалось, и короткий хеш всего пути, чтобы `/w/app.rs`
/// и `/w/app-rs` не сошлись. Так же называются папки приёмочных проверок (`accept::dir`).
fn folder(project: &Path) -> String {
    let last = project.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let last: String = last.chars().map(|c| if c.is_alphanumeric() || "._-".contains(c) { c } else { '-' }).collect();
    let last = match last.trim_matches(['.', '-']) {
        "" => "project",
        name => name,
    };
    let digest = Sha256::digest(project.display().to_string().as_bytes());
    let hash: String = digest[..4].iter().map(|b| format!("{b:02x}")).collect();
    format!("{last}-{hash}")
}

/// Имя папки до перехода на `folder`: весь путь, где всё, кроме букв и цифр, заменено на «-».
fn legacy(project: &Path) -> String {
    let name: String =
        project.display().to_string().chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
    name.trim_matches('-').to_owned()
}

fn proof_note(epic: &str, proof: &Proof) -> String {
    format!("proof {epic} {}\n{}", proof.tree, proof.script)
}

/// Почему очередь пока не начинает готовую задачу (см. `GLOSSARY.md`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Delay {
    #[serde(flatten)]
    pub why: Reason,
    pub tasks: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Reason {
    Spent {
        window: Window,
        until: Timestamp,
    },
    WeekLimit {
        window: Window,
        limit: u32,
        until: Timestamp,
    },
    Pace {
        window: Window,
        until: Timestamp,
    },
    Disk {
        free: u64,
        need: u64,
    },
    /// Тот же файл из «Where to look» меняет `with`.
    File {
        with: String,
        path: String,
    },
    Session {
        session: String,
    },
    /// Сейчас не часы очереди (`queue.hours`).
    Hours {
        until: Timestamp,
    },
    /// Компьютер работает от батареи (`queue.plugged`).
    Unplugged,
    /// Число нагрузки сюда не пишется: оно меняется на каждом шаге.
    Machine {
        strain: Strain,
    },
}

impl Reason {
    /// Когда причина пройдёт сама; `None` — срока у неё нет.
    pub fn until(&self) -> Option<Timestamp> {
        match self {
            Self::Spent { until, .. }
            | Self::WeekLimit { until, .. }
            | Self::Pace { until, .. }
            | Self::Hours { until } => Some(*until),
            Self::Disk { .. } | Self::File { .. } | Self::Session { .. } | Self::Unplugged | Self::Machine { .. } => {
                None
            }
        }
    }
}

/// Что видно на доске, которую только читают.
pub struct Peek {
    pub projects: Vec<PathBuf>,
    pub queue: Option<Queue>,
    pub demands: Vec<Demand>,
    pub running: bool,
}

/// Ведёт ли кто-нибудь очередь доски в папке `dir`. Файл замка не создаёт.
pub fn led(dir: &Path) -> bool {
    held(&dir.join("lock"))
}

/// Держит ли кто-нибудь исключительный замок на файле `path`. Файл не создаёт.
pub(crate) fn held(path: &Path) -> bool {
    File::open(path).is_ok_and(|f| matches!(f.try_lock_shared(), Err(fs::TryLockError::WouldBlock)))
}

#[derive(Debug)]
pub struct Board {
    db: Connection,
    dir: PathBuf,
}

impl Board {
    /// Папка доски проекта; есть ли она, не проверяется.
    pub fn place(root: &Path, project: &Path) -> PathBuf {
        let old = legacy(project);
        match root.join(&old) {
            old_dir if !old.is_empty() && old_dir.is_dir() => old_dir,
            _ => root.join(folder(project)),
        }
    }

    /// Пути проектов, записанные на доске в папке `dir`; пусто — их нет или доску не прочитать.
    /// Ничего не создаёт.
    pub fn projects_of(dir: &Path) -> Vec<PathBuf> {
        Self::ready(dir).and_then(|board| board.note(PROJECTS)).ok().flatten().unwrap_or_default()
    }

    /// Нет ли на доске в папке `dir` ни одной записи. Не прочиталась — считается, что есть.
    /// Таблицы берутся из самой базы: о заведённой позже здесь забыли бы, а по этому ответу доску удаляют.
    pub fn blank(dir: &Path) -> bool {
        let empty = |board: Self| -> Result<bool> {
            let tables = "select name from sqlite_master where type = 'table' and name not like 'sqlite_%'";
            let mut tables = board.db.prepare(tables)?;
            for name in tables.query_map([], |row| row.get::<_, String>(0))? {
                let any = format!("select exists (select 1 from \"{}\")", name?);
                if board.db.query_row(&any, [], |row| row.get(0))? {
                    return Ok(false);
                }
            }
            Ok(true)
        };
        Self::ready(dir).and_then(empty).unwrap_or(false)
    }

    /// Готовая доска в папке `dir`, только на чтение: в отличие от `open`, ничего не создаёт и не меняет.
    pub(crate) fn ready(dir: &Path) -> Result<Self> {
        let path = dir.join("board.db");
        // Без журнала WAL и обычное чтение создало бы `-wal` и `-shm`. `immutable` читает один файл базы,
        // а журнала нет только у доски, в которую всё уже перенесено.
        let still = if dir.join("board.db-wal").exists() { "" } else { "&immutable=1" };
        let name = path.display().to_string().replace('%', "%25").replace('?', "%3f").replace('#', "%23");
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX | OpenFlags::SQLITE_OPEN_URI;
        let db = Connection::open_with_flags(format!("file:{name}?mode=ro{still}"), flags)?;
        db.busy_timeout(Duration::from_secs(1))?;
        Ok(Self { db, dir: dir.to_owned() })
    }

    /// Что на доске в папке `dir`: чья она, какая очередь и чего просит.
    pub fn peek(dir: &Path) -> Result<Peek> {
        let board = Self::ready(dir)?;
        match board.db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? {
            // Доску только заводят: в ней ещё ничего нет.
            0 => return Ok(Peek { projects: Vec::new(), queue: None, demands: Vec::new(), running: false }),
            VERSION => {}
            other => bail!("доска версии {other}, а нужна {VERSION}"),
        }
        Ok(Peek {
            projects: board.note(PROJECTS)?.unwrap_or_default(),
            queue: board.queue()?,
            demands: board.demand_rows()?.iter().filter_map(|(_, body)| serde_json::from_str(body).ok()).collect(),
            running: led(dir),
        })
    }

    /// Замок очереди доски в папке `dir`; `None` — его держит идущая очередь или взять не вышло.
    /// Пробует один раз: вызвавший прочёл очередь до этого, и после ожидания прочитанное уже старо.
    pub fn hold(dir: &Path) -> Option<File> {
        // Открываем каждый раз заново: доску могли убрать вместе с замком.
        let file = File::create(dir.join("lock")).ok()?;
        file.try_lock().ok()?;
        Some(file)
    }

    /// То же, но занятый замок пробует не раз: отпущенный ещё миг держит программа, которую в это время
    /// запускает другой поток. Только там, где после замка не пишут прочитанное до него.
    pub fn hold_waiting(dir: &Path) -> Option<File> {
        for _ in 1..HOLD_TRIES {
            if let Some(file) = Self::hold(dir) {
                return Some(file);
            }
            thread::sleep(HOLD_PAUSE);
        }
        Self::hold(dir)
    }

    /// Запоминает, чья это доска: без пути `bdvr clean` удалит её только пустой. Доски заводят и команды, которые
    /// только читают: 24.12.2026 от удалённых учебных проектов осталась 51.
    fn remember(&self, project: &Path) -> Result<()> {
        let mut all: Vec<PathBuf> = self.note(PROJECTS)?.unwrap_or_default();
        if !all.iter().any(|p| p == project) {
            all.push(project.to_owned());
            self.put(PROJECTS, &all)?;
        }
        Ok(())
    }

    /// Доска проекта `project` внутри `root`; новую создаёт.
    pub fn open(root: &Path, project: &Path) -> Result<Self> {
        // Папка под старым именем не переименовывается: её может держать живой процесс прежней
        // сборки, а на доске лежат абсолютные пути. Если она есть, работаем с ней; новое имя
        // с хешем — только для проектов, у которых доски ещё нет.
        let dir = Self::place(root, project);
        // Только хозяину, даже если папка уже была: в словах агента бывает чужое.
        let made = fs::create_dir_all(&dir).and_then(|()| fs::set_permissions(&dir, Permissions::from_mode(0o700)));
        made.with_context(|| format!("не создать {}", dir.display()))?;
        let path = dir.join("board.db");
        let mut db = Connection::open(&path).with_context(|| format!("не открыть {}", path.display()))?;
        db.busy_timeout(Duration::from_secs(10))?;
        use_wal(&db)?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        match tx.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? {
            0 => {
                tx.execute_batch(TABLES)?;
                tx.pragma_update(None, "user_version", VERSION)?;
            }
            VERSION => {}
            other => bail!("{}: доска версии {other}, а нужна {VERSION}", path.display()),
        }
        tx.commit()?;
        let board = Self { db, dir };
        board.remember(project)?;
        Ok(board)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Ещё одна связь с той же доской — для потока проверки.
    pub fn twin(&self) -> Result<Self> {
        let db = Connection::open(self.dir.join("board.db")).context("не открыть доску ещё раз")?;
        db.busy_timeout(Duration::from_secs(10))?;
        Ok(Self { db, dir: self.dir.clone() })
    }

    /// Замок очереди держится, пока жив возвращённый файл; упавший процесс отпускает его сам.
    /// Задержки прежнего ведущего с замком стираются: `status` верит им, раз очередь ведут, и выдавал бы
    /// решения убитого процесса за новые, пока сменивший его читает задачи.
    pub fn lock(&self) -> Result<File> {
        for _ in 0..LOCK_TRIES {
            if let Some(file) = self.try_lock()? {
                self.save_delays(&[])?;
                return Ok(file);
            }
            thread::sleep(Duration::from_millis(100));
        }
        bail!("очередь этого проекта уже ведёт другой bdvr")
    }

    fn try_lock(&self) -> Result<Option<File>> {
        self.claim("lock")
    }

    /// Замок с этим именем: держится, пока жив возвращённый файл. `None` — его держит другой процесс.
    pub fn claim(&self, name: &str) -> Result<Option<File>> {
        let file = File::create(self.dir.join(name))?;
        match file.try_lock() {
            Ok(()) => Ok(Some(file)),
            Err(fs::TryLockError::WouldBlock) => Ok(None),
            Err(fs::TryLockError::Error(e)) => Err(e.into()),
        }
    }

    /// Держит ли кто-нибудь замок с этим именем (см. [`Self::claim`]).
    pub fn claimed(&self, name: &str) -> bool {
        held(&self.dir.join(name))
    }

    /// Ведёт ли кто-нибудь очередь сейчас. Спрашивают общим замком: с исключительным два вопроса сразу
    /// принимали друг друга за очередь, и `bdvr resume` рядом с открытым экраном отдавал поручение никому.
    pub fn running(&self) -> bool {
        led(&self.dir)
    }

    /// Запоминает, какой программой ведётся очередь. Зовётся под замком очереди.
    pub fn remember_program(&self, path: &Path) -> Result<()> {
        self.put(PROGRAM, &Program::of(path))
    }

    /// Файл программы с тех пор заменили. Отпечатка нет или файла сейчас нет (его как раз
    /// переписывают) — не заменили.
    pub fn replaced(&self) -> bool {
        let was = self.note::<Option<Program>>(PROGRAM).ok().flatten().flatten();
        was.is_some_and(|was| Program::of(&was.path).is_some_and(|now| now != was))
    }

    /// Очередь идёт на прежней версии программы.
    pub fn outdated(&self) -> bool {
        self.running() && self.replaced()
    }

    /// Переписка законченных сессий, убранная из Claude Code. Не мусор: `clean` доску с ней не трогает.
    pub fn journals(&self) -> PathBuf {
        Self::journals_in(&self.dir)
    }

    pub(crate) fn journals_in(dir: &Path) -> PathBuf {
        dir.join("journals")
    }

    /// Куда пишет очередь, запущенная без терминала.
    pub fn log(&self) -> PathBuf {
        self.dir.join("run.log")
    }

    /// Куда пишут проверки задачи: полный вывод последнего раза.
    pub fn checks(&self, issue: &str) -> PathBuf {
        self.dir.join("checks").join(crate::rules::task_branch(issue))
    }

    /// Какие файлы изменила влитая задача.
    pub fn touched(&self, issue: &str) -> Vec<String> {
        self.landed_lines(issue, "touched")
    }

    /// Строки, что очередь записала о влитой задаче в папку её проверок.
    pub fn landed_lines(&self, issue: &str, name: &str) -> Vec<String> {
        let text = fs::read_to_string(self.checks(issue).join(name)).unwrap_or_default();
        text.lines().filter(|l| !l.is_empty()).map(str::to_owned).collect()
    }

    pub fn queue(&self) -> Result<Option<Queue>> {
        self.note(QUEUE)
    }

    pub fn save(&self, queue: &Queue) -> Result<()> {
        self.put(QUEUE, queue)?;
        // Очередь пишут часто, а нужно время первой записи с этой остановкой.
        if queue.pause.is_none() {
            // Кончившуюся остановку показывает шкала времени на экране.
            if let Some(from) = self.stood()? {
                let mut past: Vec<spans::Sleep> = self.note(spans::PAUSES)?.unwrap_or_default();
                past.push((from, Timestamp::now()));
                self.put(spans::PAUSES, &past)?;
                self.db.execute("DELETE FROM note WHERE key = ?1", [STOOD])?;
            }
        } else if self.stood()?.is_none() {
            self.put(STOOD, &Timestamp::now())?;
        }
        Ok(())
    }

    /// С какого времени очередь на паузе или стоит.
    pub fn stood(&self) -> Result<Option<Timestamp>> {
        self.note(STOOD)
    }

    /// В какой задаче эпика уже прошла эта команда на этом дереве.
    pub fn proven(&self, epic: &str, proof: &Proof) -> Result<Option<String>> {
        let kept: Option<(String, bool)> = self.note(&proof_note(epic, proof))?;
        Ok(kept.and_then(|(issue, passed)| passed.then_some(issue)))
    }

    /// Чем кончился запуск: помнится только последний.
    pub fn prove(&self, epic: &str, proof: &Proof, issue: &str, passed: bool) -> Result<()> {
        self.put(&proof_note(epic, proof), &(issue, passed))
    }

    /// Проверка зависит не только от дерева — стенд, зависимости вне репозитория, — поэтому записи
    /// о ней живут не дольше одного запуска очереди.
    pub fn forget_proofs(&self) -> Result<()> {
        self.db.execute("DELETE FROM note WHERE key LIKE 'proof %'", [])?;
        Ok(())
    }

    /// Этот коммит прошёл полный прогон. В отличие от `prove` помнится и после очереди: повтор выпуска досылает тег,
    /// только если запись есть.
    pub fn fit(&self, commit: &str) -> Result<()> {
        self.put(&format!("{FIT}{commit}"), &Timestamp::now())
    }

    pub fn is_fit(&self, commit: &str) -> Result<bool> {
        Ok(self.note::<Timestamp>(&format!("{FIT}{commit}"))?.is_some())
    }

    /// Каждая — своей записью: `bdvr flaky --clear` в другом процессе не затрёт новую.
    pub fn add_flaky(&self, one: &Flaky) -> Result<()> {
        self.put(&format!("{FLAKY}{:020}", one.at.as_nanosecond()), one)
    }

    /// Нестабильные проверки от старых к новым.
    pub fn flaky(&self) -> Result<Vec<Flaky>> {
        let mut q = self.db.prepare_cached("SELECT body FROM note WHERE key LIKE ?1 || '%' ORDER BY key")?;
        let rows: Vec<String> = q.query_map([FLAKY], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        rows.iter().map(|b| serde_json::from_str(b).context("на доске испорчена запись о проверке")).collect()
    }

    /// Этапы конца всех эпиков и групп, см. [`spans::stages`].
    pub fn stages(&self) -> Result<Vec<Vec<spans::StageMark>>> {
        let mut q = self.db.prepare_cached("SELECT body FROM note WHERE key LIKE ?1 || '%' ORDER BY key")?;
        let rows: Vec<String> = q.query_map([spans::stages("")], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        rows.iter().map(|b| serde_json::from_str(b).context("на доске испорчена запись об этапах")).collect()
    }

    pub fn clear_flaky(&self) -> Result<()> {
        self.db.execute("DELETE FROM note WHERE key LIKE ?1 || '%'", [FLAKY])?;
        Ok(())
    }

    /// Номер и запись — одной транзакцией: экран и `bdvr found` пишут из разных процессов.
    pub fn add_found(&self, mut finding: Finding) -> Result<u64> {
        let tx = rusqlite::Transaction::new_unchecked(&self.db, rusqlite::TransactionBehavior::Immediate)?;
        finding.id = self.note(FOUND_LAST)?.unwrap_or(0) + 1;
        self.put(FOUND_LAST, &finding.id)?;
        self.put(&format!("{FOUND}{:020}", finding.id), &finding)?;
        tx.commit()?;
        Ok(finding.id)
    }

    /// Находки от старых к новым.
    pub fn found(&self) -> Result<Vec<Finding>> {
        let mut q = self.db.prepare_cached("SELECT body FROM note WHERE key LIKE ?1 || '%' ORDER BY key")?;
        let rows: Vec<String> = q.query_map([FOUND], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        rows.iter().map(|b| serde_json::from_str(b).context("на доске испорчена запись о находке")).collect()
    }

    /// `false` — такой нет.
    pub fn drop_found(&self, id: u64) -> Result<bool> {
        Ok(self.db.execute("DELETE FROM note WHERE key = ?1", [format!("{FOUND}{id:020}")])? > 0)
    }

    /// Очередь сейчас ведут.
    pub fn beat(&self, now: Timestamp) -> Result<()> {
        self.put(SEEN, &now)
    }

    /// Когда очередь вели в последний раз. Очередь прежней версии этого не записывала — по последнему
    /// событию ленты.
    pub fn seen(&self) -> Result<Option<Timestamp>> {
        let last = || Ok::<_, anyhow::Error>(self.events(None, 1)?.pop().map(|e| e.at));
        self.note(SEEN)?.map_or_else(last, |at| Ok(Some(at)))
    }

    /// Что очередь записала последним. Читать это стоит, только пока её кто-то ведёт.
    pub fn delays(&self) -> Result<Vec<Delay>> {
        Ok(self.note(DELAYS)?.unwrap_or_default())
    }

    pub fn save_delays(&self, delays: &[Delay]) -> Result<()> {
        self.put(DELAYS, &delays)
    }

    /// Задачи с непроверенными на безопасность коммитами: идущей очереди, а забытой — те, что были у неё.
    pub fn unreviewed(&self) -> Result<BTreeSet<String>> {
        match self.queue()? {
            Some(queue) => Ok(queue.unreviewed),
            None => Ok(self.note(UNREVIEWED)?.unwrap_or_default()),
        }
    }

    /// Подъёмы на модель сильнее: идущей очереди, а забытой — те, что были у неё в конце.
    pub fn raised(&self) -> Result<BTreeMap<String, Raise>> {
        match self.queue()? {
            Some(queue) => Ok(queue.raised),
            None => Ok(self.note(RAISED)?.unwrap_or_default()),
        }
    }

    /// Задачи, что человек убрал из этой очереди и из забытых: «сама» их не берёт.
    pub fn dropped(&self) -> Result<BTreeSet<String>> {
        let mut all: BTreeSet<String> = self.note(DROPPED)?.unwrap_or_default();
        all.extend(self.queue()?.into_iter().flat_map(|q| q.dropped));
        Ok(all)
    }

    /// «Просто записать»: очередь эту задачу не берёт. Идущей — поручением, стоящую правим сами, без
    /// очереди помним до той, что появится.
    pub fn keep_out(&self, issue: &str) -> Result<()> {
        if self.running() {
            return self.demand(&Demand::Drop { issue: issue.to_owned() });
        }
        let _lock = self.lock()?;
        if let Some(mut queue) = self.queue()? {
            queue.dropped.insert(issue.to_owned());
            return self.save(&queue);
        }
        let mut kept: BTreeSet<String> = self.note(DROPPED)?.unwrap_or_default();
        kept.insert(issue.to_owned());
        self.put(DROPPED, &kept)
    }

    /// Об этих задачах отныне помнит новая очередь: сначала записывают её.
    pub fn take_dropped(&self, ids: &BTreeSet<String>) -> Result<()> {
        let mut kept: BTreeSet<String> = self.note(DROPPED)?.unwrap_or_default();
        kept.retain(|id| !ids.contains(id));
        self.put(DROPPED, &kept)
    }

    /// Забывает очередь и невыполненные поручения; история, нестабильные проверки, подъёмы и
    /// убранное человеком остаются. `true` — среди стёртых поручений были пауза или остановка: тогда «сама» следующее не берёт.
    pub fn clear(&self) -> Result<bool> {
        // Из записанной очереди, а не из памяти: так подъём не теряет и `stop` стоящей очереди.
        if let Some(queue) = self.queue()? {
            self.put(RAISED, &queue.raised)?;
            self.put(UNREVIEWED, &queue.unreviewed)?;
            // Задачу, что эта очередь вела, прежняя память убранной больше не называет.
            let mut dropped: BTreeSet<String> = self.note(DROPPED)?.unwrap_or_default();
            dropped.retain(|id| !queue.has(id));
            dropped.extend(queue.dropped);
            self.put(DROPPED, &dropped)?;
        }
        let gone = [QUEUE, BASE, DELAYS, STOOD, SEEN, spans::PAUSES];
        self.db.execute("DELETE FROM note WHERE key IN (?1, ?2, ?3, ?4, ?5, ?6)", gone)?;
        // Одним запросом: просьба, пришедшая между чтением и удалением, пропала бы молча.
        let mut gone = self.db.prepare("DELETE FROM demand RETURNING body")?;
        let gone = gone.query_map([], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
        self.forget_proofs()?;
        let halts = |body: &String| matches!(serde_json::from_str(body), Ok(Demand::Pause | Demand::Stop));
        Ok(gone.iter().any(halts))
    }

    /// Запись `key`: одно последнее значение.
    pub fn note<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let body: Option<String> =
            self.db.query_row("SELECT body FROM note WHERE key = ?1", [key], |r| r.get(0)).optional()?;
        body.map(|b| serde_json::from_str(&b).with_context(|| format!("на доске испорчена запись {key}"))).transpose()
    }

    pub fn put<T: Serialize>(&self, key: &str, value: &T) -> Result<()> {
        self.db.execute(
            "INSERT INTO note VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET body = excluded.body",
            params![key, serde_json::to_string(value)?],
        )?;
        Ok(())
    }

    pub fn tell(&self, at: Timestamp, issue: Option<&str>, text: &str) -> Result<()> {
        self.db.execute(
            "INSERT INTO event (at, issue, text) VALUES (?1, ?2, ?3)",
            params![at.as_millisecond(), issue, text],
        )?;
        Ok(())
    }

    /// Последние события задачи, а с `None` — всей очереди, от старых к новым.
    pub fn events(&self, issue: Option<&str>, last: u32) -> Result<Vec<Event>> {
        let mut q = self.db.prepare_cached(
            "SELECT at, issue, text FROM (SELECT * FROM event WHERE ?1 IS NULL OR issue = ?1 ORDER BY id DESC LIMIT ?2)
             ORDER BY id",
        )?;
        let rows =
            q.query_map(params![issue, last], |r| Ok(Event { at: at(r, 0)?, issue: r.get(1)?, text: r.get(2)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Сессия задачи началась; продолженная остаётся прежней.
    pub fn started(&self, session: &str, issue: &str, at: Timestamp) -> Result<()> {
        self.db.execute(
            "INSERT OR IGNORE INTO run (session, issue, started) VALUES (?1, ?2, ?3)",
            params![session, issue, at.as_millisecond()],
        )?;
        Ok(())
    }

    /// Запоминает аккаунт сессии; разбуженная остаётся на прежнем.
    pub fn lives(&self, session: &str, account: &Path) -> Result<()> {
        self.db.execute(
            "INSERT OR IGNORE INTO note VALUES (?1, ?2)",
            params![format!("{HOME}{session}"), serde_json::to_string(account)?],
        )?;
        Ok(())
    }

    /// Сессии, запущенные на других аккаунтах, чем `own`.
    pub fn away(&self, own: &Path) -> Result<Vec<Away>> {
        // Пробел в id — у ревью и оценок: задачу они не вели.
        let mut q = self.db.prepare_cached(
            "SELECT r.session, n.body, r.ended IS NULL AND NOT EXISTS (
                 SELECT 1 FROM run l WHERE l.issue = r.issue AND instr(l.session, ' ') = 0
                 AND (l.started, l.rowid) > (r.started, r.rowid))
             FROM run r JOIN note n ON n.key = ?1 || r.session ORDER BY r.started, r.rowid",
        )?;
        let rows: Vec<(String, String, bool)> =
            q.query_map([HOME], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<_>>()?;
        let mut all = Vec::new();
        for (session, body, open) in rows {
            let account: PathBuf = serde_json::from_str(&body).context("на доске испорчена запись об аккаунте")?;
            if account != own {
                all.push(Away { session, account, open });
            }
        }
        Ok(all)
    }

    /// Записывает итог сессии; `ended` — если она закончена.
    pub fn measured(&self, session: &str, total: &Total, ended: Option<Timestamp>) -> Result<()> {
        self.db.execute(
            "UPDATE run SET body = ?2, ended = coalesce(?3, ended) WHERE session = ?1",
            params![session, serde_json::to_string(total)?, ended.map(Timestamp::as_millisecond)],
        )?;
        Ok(())
    }

    /// Записывает, чего стоил ревью: журнала у него нет.
    pub fn reviewed(&self, issue: &str, spend: Spend, at: Timestamp) -> Result<()> {
        self.aside(REVIEW, issue, spend, at)
    }

    /// План задачи стоил `spend`.
    pub fn planned(&self, issue: &str, spend: Spend, at: Timestamp) -> Result<()> {
        self.aside(DRAFT, issue, spend, at)
    }

    fn aside(&self, kind: &str, issue: &str, spend: Spend, at: Timestamp) -> Result<()> {
        let session = format!("{kind}{issue} {}", at.as_nanosecond());
        self.started(&session, issue, at)?;
        let total = Total { spend, ..Total::default() };
        self.measured(&session, &total, Some(at))
    }

    /// Оценка задач стоила `spend`.
    pub fn rated(&self, spend: Spend, at: Timestamp) -> Result<()> {
        let session = format!("{RATE}{}", at.as_nanosecond());
        self.started(&session, "", at)?;
        let total = Total { spend, ..Total::default() };
        self.measured(&session, &total, Some(at))
    }

    /// Сессии, начатые с `since`, от старых к новым.
    pub fn runs(&self, since: Timestamp) -> Result<Vec<Run>> {
        let mut q = self.db.prepare_cached(
            "SELECT session, issue, started, ended, body FROM run WHERE started >= ?1 ORDER BY started, rowid",
        )?;
        let rows = q.query_map([since.as_millisecond()], |r| {
            let body: String = r.get(4)?;
            Ok(Run {
                session: r.get(0)?,
                issue: r.get(1)?,
                started: at(r, 2)?,
                ended: r.get::<_, Option<i64>>(3)?.map(|_| at(r, 3)).transpose()?,
                total: serde_json::from_str(&body).unwrap_or_default(),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Задачу закрывали и открыли снова без очереди: расход до `at` и подъём — о прежней жизни.
    pub fn start_over(&self, issue: &str, at: Timestamp) -> Result<()> {
        self.put(&format!("{OVER}{issue}"), &at.as_millisecond())?;
        let mut raised: BTreeMap<String, Raise> = self.note(RAISED)?.unwrap_or_default();
        if raised.remove(issue).is_some() {
            self.put(RAISED, &raised)?;
        }
        Ok(())
    }

    /// Сессии каждой задачи и чего стоила каждая, без ревью и оценки. Сделанная или начатая заново
    /// начинает счёт с нуля: это уже другая работа.
    pub fn costs(&self) -> Result<HashMap<String, Vec<(String, Cost)>>> {
        let mut done: HashMap<String, Timestamp> = HashMap::new();
        let mut q = self.db.prepare_cached(
            "SELECT issue, max(at) FROM event WHERE issue IS NOT NULL AND text LIKE ?1 || '%' GROUP BY issue",
        )?;
        for row in q.query_map([DONE], |r| Ok((r.get(0)?, at(r, 1)?)))? {
            let (issue, at) = row?;
            done.insert(issue, at);
        }
        let mut q =
            self.db.prepare_cached("SELECT substr(key, length(?1) + 1), body FROM note WHERE key LIKE ?1 || '%'")?;
        for row in q.query_map([OVER], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let (issue, body) = row?;
            let over = Timestamp::from_millisecond(serde_json::from_str(&body)?)?;
            done.entry(issue).and_modify(|at| *at = (*at).max(over)).or_insert(over);
        }
        let mut all: HashMap<String, Vec<(String, Cost)>> = HashMap::new();
        for r in self.runs(Timestamp::UNIX_EPOCH)? {
            if !r.side() && done.get(&r.issue).is_none_or(|at| r.started > *at) {
                let cost = Cost { micros: r.total.spend.micros, tokens: r.total.spend.tokens() };
                all.entry(r.issue).or_default().push((r.session, cost));
            }
        }
        Ok(all)
    }

    /// Сколько стоили сессии, начатые с `since`, вместе с оценкой и ревью.
    pub fn spent(&self, since: Timestamp) -> Result<u64> {
        Ok(self.runs(since)?.iter().map(|r| r.total.spend.micros + r.total.spend.guessed).sum())
    }

    pub fn plan(&self) -> Result<Option<Plan>> {
        Ok(self.note::<Option<Plan>>(PLAN)?.flatten())
    }

    pub fn set_plan(&self, plan: Option<&Plan>) -> Result<()> {
        self.put(PLAN, &plan)
    }

    pub fn chain(&self) -> Result<bool> {
        Ok(self.note(CHAIN)?.unwrap_or(false))
    }

    pub fn set_chain(&self, on: bool) -> Result<()> {
        self.put(CHAIN, &on)
    }

    /// Основная ветка идущей очереди. `None` — очередь этого ещё не записала, `Some(None)` — готовое
    /// остаётся в общей ветке.
    pub fn base(&self) -> Result<Option<Option<String>>> {
        self.note(BASE)
    }

    pub fn set_base(&self, base: Option<&str>) -> Result<()> {
        self.put(BASE, &base)
    }

    pub fn demand(&self, what: &Demand) -> Result<()> {
        self.db.execute("INSERT INTO demand (body) VALUES (?1)", [serde_json::to_string(what)?])?;
        Ok(())
    }

    /// Невыполненные поручения по порядку. Непонятное — от другой версии — снимается.
    pub fn demands(&self) -> Result<Vec<(i64, Demand)>> {
        let mut all = Vec::new();
        for (id, body) in self.demand_rows()? {
            match serde_json::from_str(&body) {
                Ok(d) => all.push((id, d)),
                Err(_) => self.settle(id)?,
            }
        }
        Ok(all)
    }

    fn demand_rows(&self) -> Result<Vec<(i64, String)>> {
        let mut q = self.db.prepare_cached("SELECT id, body FROM demand ORDER BY id")?;
        let rows = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        Ok(rows)
    }

    /// Поручение выполнено.
    pub fn settle(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM demand WHERE id = ?1", [id])?;
        Ok(())
    }
}

/// WAL: экран читает, пока очередь пишет. Режим хранит сам файл, поэтому включается он один раз, а
/// занятую базу его смена не ждёт, а отказывает — ждём сами.
pub(crate) fn use_wal(db: &Connection) -> rusqlite::Result<()> {
    let mut tries = 0;
    loop {
        let done = db
            .pragma_query_value(None, "journal_mode", |r| r.get::<_, String>(0))
            .and_then(|mode| if mode == "wal" { Ok(()) } else { db.pragma_update(None, "journal_mode", "WAL") });
        match done {
            Err(e) if e.sqlite_error_code() == Some(rusqlite::ErrorCode::DatabaseBusy) && tries < WAL_TRIES => {
                tries += 1;
                thread::sleep(Duration::from_millis(20));
            }
            other => return other,
        }
    }
}

pub(crate) fn at(row: &rusqlite::Row, column: usize) -> rusqlite::Result<Timestamp> {
    Timestamp::from_millisecond(row.get(column)?)
        .map_err(|e| rusqlite::Error::FromSqlConversionFailure(column, rusqlite::types::Type::Integer, Box::new(e)))
}
