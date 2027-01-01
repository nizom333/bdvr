//! Таблица настроек и порядок источников. Без диска: получает текст файла, отдаёт значения
//! и новый текст; файлы читает и пишет `config`.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};

use crate::hours::{self, Week};
use crate::kinds::{self, Answer, Own, Rule, Rules, Sign};
use crate::{engine, flow, keys, rate, review, store, tasks, theme, words};

/// Файл настроек проекта, в git. Задача, которая его меняет, без человека не вливается.
pub const PROJECT: &str = ".bdvr/config.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Queue,
    Stops,
    Git,
    Tasks,
    Models,
    Effort,
    Advisor,
    Rate,
    Review,
    Checks,
    Found,
    Clean,
    Session,
    Ui,
    Window,
    Keys,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Bool,
    /// Целое в границах, обе входят.
    Int {
        min: u32,
        max: u32,
    },
    /// Целые доллары, как у `--cap`; от одного: с нулём не пошла бы ни одна задача.
    Dollars,
    /// Команда сессии: без `{id}` она не узнает свою задачу.
    Prompt,
    /// Предел в процентах, 1–100: меньше — строже.
    Percent,
    /// Имя ветки.
    Branch,
    /// Путь к программе, полный или с `~/`: относительный запустил бы файл из папки проекта. Только в
    /// файле человека.
    Program,
    /// Имена через запятую, одной строкой.
    Names,
    /// Папки внутри проекта через запятую, одной строкой.
    Folders,
    /// Одно из перечисленных слов.
    Choice(&'static [&'static str]),
    /// Семейство, `account` или полное имя модели.
    Model,
    /// `none` или модель.
    Advisor,
    /// Клавиша действия на экране: один знак. Только в файле человека.
    Key,
    /// Имя аккаунта из `accounts`. Только в файле человека.
    Account,
    /// Остановки через запятую или `none`. Проект к остановкам человека только добавляет свои.
    Stops,
    /// Часы недели (`hours::Week`). Только в файле человека: он на все проекты один.
    Hours,
    /// Время суток «ЧЧ:ММ». Только в файле человека.
    Time,
    /// Сколько вопрос агента ждёт человека: `wait`, `now` или минуты. Больше — строже.
    Answer,
}

/// Основной аккаунт, `~/.claude`: есть всегда, записывать его не надо.
pub const MAIN: &str = "main";

/// Список аккаунтов в файле человека — массив рядом с разделами.
const ACCOUNTS: &str = "accounts";

/// Список своих видов задач — массив рядом с разделами, в обоих файлах.
const KINDS: &str = "kinds";

/// Записи `kinds`; негодная пропускается одна, а не весь список.
fn own_kinds(json: &Json, skipped: &mut Vec<String>) -> Vec<Own> {
    let Some(items) = json.as_array() else {
        skipped.push(words::NOT_KINDS.into());
        return Vec::new();
    };
    let mut all: Vec<Own> = Vec::new();
    for item in items {
        match own_kind(item).filter(|new| !all.iter().any(|o| o.name == new.name)) {
            Some(new) => all.push(new),
            None => skipped.push(words::bad_kind(&item.to_string())),
        }
    }
    all
}

fn own_kind(item: &Json) -> Option<Own> {
    let item = item.as_object()?;
    // Опечатка в ключе молча сняла бы остановку или сузила признак.
    if item.keys().any(|key| !["name", "label", "path", "stops", "answer"].contains(&key.as_str())) {
        return None;
    }
    let text = |key| item.get(key).and_then(Json::as_str).map(str::trim).filter(|t| !t.is_empty());
    let sign = match (item.get("label"), item.get("path")) {
        (Some(_), None) => Sign::Label(text("label")?.to_owned()),
        (None, Some(_)) => {
            let path = text("path")?.trim_start_matches("./").trim_end_matches('/');
            let inside = path.split('/').all(|part| !matches!(part, "" | "." | ".."));
            Sign::Path(inside.then(|| path.to_owned())?)
        }
        _ => return None,
    };
    let name = text("name").filter(|n| !n.chars().any(char::is_control))?;
    let answer = item.get("answer").map(|json| answer_of(json).ok_or(())).transpose().ok()?;
    let stops = match item.get("stops") {
        // Вид без остановок и без ответа ничего бы не менял.
        None => answer.map(|_| Rule::default())?,
        Some(_) => Rule::parse(text("stops")?)?,
    };
    Some(Own { name: name.to_owned(), sign, rule: Rule { answer, ..stops } })
}

/// Ответ на вопросы из файла: словом или числом минут.
fn answer_of(json: &Json) -> Option<Answer> {
    json.as_str().map(str::to_owned).or_else(|| json.as_u64().map(|n| n.to_string())).and_then(|t| Answer::parse(&t))
}

/// Правила видов из файлов: что назвал человек и поверх — проект. `chosen` — выбор человека на доске, он
/// вместо его файла. Второе — остановки человека, которые проект хотел снять, словами.
pub fn rules(layers: &[Layer], chosen: Option<&Rules>) -> (Rules, Vec<String>) {
    rules_over(layers, chosen, &rules_of(layers, Origin::Project))
}

/// Что о видах сказал один файл.
pub fn rules_of(layers: &[Layer], origin: Origin) -> Rules {
    layers.iter().find(|l| l.origin == origin).map(Layer::rules).unwrap_or_default()
}

/// `rules`, когда правила проекта известны не из файла.
pub fn rules_over(layers: &[Layer], chosen: Option<&Rules>, project: &Rules) -> (Rules, Vec<String>) {
    let person = chosen.cloned().unwrap_or_else(|| rules_of(layers, Origin::Person));
    let kept = person.kept(project).into_iter().map(|(name, left)| words::stops_kept(&name, left));
    let softer = person.softer(project).into_iter().map(|(name, left)| words::answer_kept(&name, left));
    (person.with(project), kept.chain(softer).collect())
}

/// Аккаунт Claude Code: имя и его папка настроек.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub name: String,
    pub dir: PathBuf,
}

/// Основной и названные человеком. Чужие папки `~/.claude-*` никто не ищет.
pub fn accounts(layers: &[Layer], home: &Path) -> Vec<Account> {
    let main = Account { name: MAIN.into(), dir: home.join(".claude") };
    let listed = layers.iter().flat_map(|l| &l.accounts).map(|(name, dir)| {
        let dir = dir.strip_prefix("~/").map_or_else(|| PathBuf::from(dir), |rest| home.join(rest));
        Account { name: name.clone(), dir }
    });
    std::iter::once(main).chain(listed).collect()
}

/// Аккаунт по имени; отказ называет все имена.
pub fn account(layers: &[Layer], home: &Path, name: &str) -> Result<Account, String> {
    let mut all = accounts(layers, home);
    match all.iter().position(|a| a.name == name) {
        Some(at) => Ok(all.swap_remove(at)),
        None => Err(words::no_account(name, &all.iter().map(|a| &*a.name).collect::<Vec<_>>().join(", "))),
    }
}

/// Записи `accounts`; негодная пропускается одна, а не весь список.
fn listed(json: &Json, skipped: &mut Vec<String>) -> Vec<(String, String)> {
    let mut all: Vec<(String, String)> = Vec::new();
    let Some(items) = json.as_array() else {
        skipped.push(words::NOT_ACCOUNTS.into());
        return all;
    };
    for item in items {
        let text = |key| item.get(key).and_then(Json::as_str);
        match (text("name"), text("dir")) {
            (Some(name), Some(dir))
                if name != MAIN
                    && plain_name(name)
                    && (dir.starts_with('/') || dir.starts_with("~/"))
                    && !all.iter().any(|(n, _)| n == name) =>
            {
                all.push((name.to_owned(), dir.to_owned()));
            }
            _ => skipped.push(words::bad_account(&item.to_string())),
        }
    }
    all
}

fn plain_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('-') && name.chars().all(|c| c.is_alphanumeric() || "._-@".contains(c))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Bool(bool),
    Int(u32),
    Text(Cow<'static, str>),
    /// Только умолчание: предела или имени нет.
    Unset,
}

impl Value {
    pub fn on(&self) -> bool {
        matches!(self, Self::Bool(true))
    }

    pub fn int(&self) -> Option<u32> {
        match self {
            Self::Int(n) => Some(*n),
            _ => None,
        }
    }

    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text(t) => Some(t),
            _ => None,
        }
    }
}

/// Потолок цены задачи: из четырёхсот сессий ai-getaway дороже были единицы.
pub const CAP: u32 = 40;

/// Потолок токенов задачи, в миллионах. По доскам bdv-rs, ai-getaway и bdvr-stand на 22.12.2026 —
/// 86 сессий, 83 задачи: половина уложилась в 1,0 млн, 95% — в 5,5, самые дорогие — 11,4, 13,8 и 26,2.
/// Потолок ловит сбившуюся с пути, а не просто большую.
pub const CAP_TOKENS: u32 = 20;

/// Потолок токенов бага, в миллионах: баг чинится короткой сессией. Число из спецификации bdvr-bh7.7.
pub const CAP_TOKENS_BUG: u32 = 3;

/// Сколько дней `bdvr clean` не трогает журналы очереди. Число выбрано, не измерено.
pub const LOG_DAYS: u32 = 30;

/// Сколько дней после закрытия задачи `bdvr clean` не трогает её снимки: решение из эпика bdvr-3po.
pub const KEEP_DAYS: u32 = 30;

/// Свободное место для рабочей копии задачи, ГБ.
pub const MIN_FREE: u32 = 5;
/// Сколько процентов недельного лимита тратить: решение владельца 22.12.2026 (bdvr-limits.1).
pub const WEEK_LIMIT: u32 = 85;

/// Сроки `.bdvr/check`, `.bdvr/final` и одной приёмочной проверки в минутах, пока человек не назвал свои.
pub const TASK_MINUTES: u32 = 20;
/// Полный набор ai-getaway без браузера шёл 33 минуты [213.1.8, 20.12.2026].
pub const FINAL_MINUTES: u32 = 120;
pub const ACCEPT_MINUTES: u32 = 5;

/// Сколько ждать проверок, в минутах: раздел `checks.*`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Checks {
    pub task_minutes: u32,
    pub final_minutes: u32,
    pub accept_minutes: u32,
}

impl Default for Checks {
    fn default() -> Self {
        Self { task_minutes: TASK_MINUTES, final_minutes: FINAL_MINUTES, accept_minutes: ACCEPT_MINUTES }
    }
}

impl Checks {
    pub fn of(layers: &[Layer]) -> Self {
        let minutes = |key, otherwise| find(key).ok().and_then(|e| resolve(e, layers).0.int()).unwrap_or(otherwise);
        Self {
            task_minutes: minutes("checks.task_minutes", TASK_MINUTES),
            final_minutes: minutes("checks.final_minutes", FINAL_MINUTES),
            accept_minutes: minutes("checks.accept_minutes", ACCEPT_MINUTES),
        }
    }
}

/// Значения `--autocompact`; `auto` — размер выбирает сам Claude Code. Ниже 150 тыс. не предлагается: в bdv
/// с таким потолком сессии сжимались каждые пять-шесть ответов (`DefaultCompact` в beads-viewer).
pub const COMPACTS: &[&str] = &["150000", "200000", "300000", "auto"];
/// Меньше — не дешевле: после сжатия контекст пишется заново.
pub const COMPACT: &str = "200000";

/// Тесты в сессии: `part` — гонять тесты своей части, `later` — писать, но не запускать.
pub const TESTS: &[&str] = &["part", "later"];

/// Что получает сессия задачи на старте: раздел `session.*` и `review.security_stop`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub compact: String,
    /// MCP-серверы из `.mcp.json` проекта.
    pub mcp: bool,
    /// Плагины сверх защитных, которые остаются в лёгкой сессии.
    pub keep_plugins: Vec<String>,
    /// `session.tests: later`; действует, только когда у цели есть прогон в конце (`How::tests_later`).
    pub tests_later: bool,
    /// Папки сборки, которые копия задачи получает готовыми.
    pub build: Vec<String>,
    /// `session.long_output`: ответ команды длиннее стольких знаков идёт в файл.
    pub long_output: Option<u32>,
    /// `review.security_stop`: плагин `security-guidance` проверяет и конец хода, а не только коммиты.
    pub security_stop: bool,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            compact: COMPACT.into(),
            mcp: false,
            keep_plugins: Vec::new(),
            tests_later: false,
            build: Vec::new(),
            long_output: None,
            security_stop: true,
        }
    }
}

impl Session {
    pub fn of(layers: &[Layer]) -> Self {
        let value = |key| find(key).ok().map_or(Value::Unset, |e| resolve(e, layers).0);
        let list = |key| value(key).text().map(|t| t.split(',').map(str::to_owned).collect()).unwrap_or_default();
        Self {
            compact: value("session.compact").text().unwrap_or(COMPACT).to_owned(),
            mcp: value("session.mcp").on(),
            keep_plugins: list("session.keep_plugins"),
            tests_later: value("session.tests").text() == Some("later"),
            build: list("session.build"),
            long_output: value("session.long_output").int(),
            security_stop: value("review.security_stop").on(),
        }
    }
}

/// Уровни усилия сессий: `model` — уровень самой модели, `auto` — по сложности задачи.
pub const EFFORTS: &[&str] = &["model", "auto", "low", "medium", "high", "xhigh", "max"];

/// Усилие сессий одного уровня сложности: `model` — уровень самой модели.
pub const LEVEL_EFFORTS: &[&str] = &["model", "low", "medium", "high", "xhigh", "max"];

/// Откуда значение.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Flag,
    Project,
    Person,
    Default,
}

const RETRO_EVERY: &str = "retro.every";

impl Entry {
    /// Задаётся только в файле человека: файл проекта не должен запускать за него программы и платные
    /// сессии, уводить на другой аккаунт, менять клавиши и вид его окна.
    pub fn personal(&self) -> bool {
        matches!(self.kind, Kind::Key | Kind::Account | Kind::Program | Kind::Hours | Kind::Time)
            || self.key == RETRO_EVERY
            || self.section == Section::Window
    }
}

#[derive(Debug)]
pub struct Entry {
    /// `раздел.имя`: в файле это объект раздела и ключ в нём.
    pub key: &'static str,
    pub section: Section,
    pub kind: Kind,
    /// Повторяет поведение без настроек.
    pub default: Value,
    /// Файл проекта может только усилить то, что решил человек: задачи проекта не должны ослаблять
    /// проверку самих себя и тратить лимит сверх его предела.
    pub only_stronger: bool,
}

/// Искать ли перед отправкой на сервер ключи и пароли.
pub const SECRETS: &str = "git.secrets";

/// Все настройки, по разделам.
/// Редакторы, которые окно умеет открыть на строке; порядок — кого берут первым.
pub const EDITORS: &[&str] =
    &["phpstorm", "webstorm", "rustrover", "pycharm", "goland", "idea", "cursor", "vscode", "zed"];

pub const TABLE: &[Entry] = &[
    Entry {
        key: "queue.parallel",
        section: Section::Queue,
        kind: Kind::Int { min: 1, max: 3 },
        default: Value::Int(1),
        only_stronger: false,
    },
    Entry {
        key: "queue.ask",
        section: Section::Queue,
        kind: Kind::Bool,
        default: Value::Bool(false),
        only_stronger: false,
    },
    Entry {
        key: "queue.cap",
        section: Section::Queue,
        kind: Kind::Dollars,
        default: Value::Int(CAP),
        only_stronger: false,
    },
    Entry {
        key: "queue.cap_tokens",
        section: Section::Queue,
        kind: Kind::Int { min: 1, max: u32::MAX },
        default: Value::Int(CAP_TOKENS),
        only_stronger: false,
    },
    Entry {
        key: "queue.cap_tokens_bug",
        section: Section::Queue,
        kind: Kind::Int { min: 1, max: u32::MAX },
        default: Value::Int(CAP_TOKENS_BUG),
        only_stronger: true,
    },
    Entry {
        key: "queue.budget",
        section: Section::Queue,
        kind: Kind::Dollars,
        default: Value::Unset,
        only_stronger: false,
    },
    Entry {
        key: "queue.day_budget",
        section: Section::Queue,
        kind: Kind::Dollars,
        default: Value::Unset,
        only_stronger: false,
    },
    Entry {
        key: "queue.pace",
        section: Section::Queue,
        kind: Kind::Bool,
        default: Value::Bool(false),
        only_stronger: false,
    },
    Entry {
        key: "queue.week_limit",
        section: Section::Queue,
        kind: Kind::Percent,
        default: Value::Int(WEEK_LIMIT),
        only_stronger: true,
    },
    Entry {
        key: "queue.accept_changes",
        section: Section::Queue,
        kind: Kind::Bool,
        default: Value::Bool(false),
        only_stronger: true,
    },
    Entry {
        key: "queue.ahead",
        section: Section::Queue,
        kind: Kind::Bool,
        default: Value::Bool(false),
        only_stronger: false,
    },
    Entry {
        key: "queue.land_groups",
        section: Section::Queue,
        kind: Kind::Bool,
        default: Value::Bool(false),
        only_stronger: true,
    },
    Entry {
        key: "queue.prompt",
        section: Section::Queue,
        kind: Kind::Prompt,
        default: Value::Text(Cow::Borrowed("/bdvr-implement {id}")),
        only_stronger: false,
    },
    Entry {
        key: "queue.effort",
        section: Section::Queue,
        kind: Kind::Choice(EFFORTS),
        default: Value::Text(Cow::Borrowed("auto")),
        only_stronger: false,
    },
    Entry {
        key: "queue.base",
        section: Section::Queue,
        kind: Kind::Branch,
        default: Value::Unset,
        only_stronger: false,
    },
    Entry {
        key: "queue.min_free",
        section: Section::Queue,
        kind: Kind::Int { min: 0, max: u32::MAX },
        default: Value::Int(MIN_FREE),
        only_stronger: false,
    },
    Entry {
        key: "queue.fresh_above",
        section: Section::Queue,
        kind: Kind::Int { min: 1, max: u32::MAX },
        default: Value::Unset,
        only_stronger: false,
    },
    Entry {
        key: "queue.quiet",
        section: Section::Queue,
        kind: Kind::Bool,
        default: Value::Bool(false),
        only_stronger: false,
    },
    Entry {
        key: "queue.call_command",
        section: Section::Queue,
        kind: Kind::Program,
        default: Value::Unset,
        only_stronger: false,
    },
    Entry {
        key: "queue.launches",
        section: Section::Queue,
        kind: Kind::Int { min: 1, max: 10 },
        default: Value::Int(engine::MAX_LAUNCHES),
        only_stronger: false,
    },
    Entry {
        key: "queue.fixes",
        section: Section::Queue,
        kind: Kind::Int { min: 0, max: 10 },
        default: Value::Int(engine::MAX_FIXES),
        only_stronger: false,
    },
    Entry {
        key: "queue.stronger",
        section: Section::Queue,
        kind: Kind::Bool,
        default: Value::Bool(false),
        only_stronger: true,
    },
    Entry {
        key: "queue.silence",
        section: Section::Queue,
        kind: Kind::Int { min: 10, max: u32::MAX },
        default: Value::Int(engine::SILENCE_MINUTES),
        only_stronger: false,
    },
    Entry {
        key: "queue.whole_fixes",
        section: Section::Queue,
        kind: Kind::Int { min: 0, max: 10 },
        default: Value::Int(engine::MAX_WHOLE_FIXES),
        only_stronger: true,
    },
    Entry {
        key: "queue.remerges",
        section: Section::Queue,
        kind: Kind::Int { min: 0, max: 10 },
        default: Value::Int(engine::MAX_REMERGES),
        only_stronger: true,
    },
    Entry {
        key: "queue.split",
        section: Section::Queue,
        kind: Kind::Bool,
        default: Value::Bool(false),
        only_stronger: true,
    },
    Entry {
        key: "queue.log_days",
        section: Section::Queue,
        kind: Kind::Int { min: 1, max: u32::MAX },
        default: Value::Int(LOG_DAYS),
        only_stronger: false,
    },
    Entry {
        key: "queue.account",
        section: Section::Queue,
        kind: Kind::Account,
        default: Value::Unset,
        only_stronger: false,
    },
    Entry {
        key: hours::HOURS,
        section: Section::Queue,
        kind: Kind::Hours,
        default: Value::Unset,
        only_stronger: false,
    },
    Entry {
        key: hours::AUTO_START,
        section: Section::Queue,
        kind: Kind::Bool,
        default: Value::Bool(false),
        only_stronger: true,
    },
    Entry {
        key: hours::PRESENT,
        section: Section::Queue,
        kind: Kind::Hours,
        default: Value::Unset,
        only_stronger: false,
    },
    Entry {
        key: hours::HOLD_QUESTIONS,
        section: Section::Queue,
        kind: Kind::Bool,
        default: Value::Bool(false),
        only_stronger: true,
    },
    Entry {
        key: hours::DIGEST_AT,
        section: Section::Queue,
        kind: Kind::Time,
        default: Value::Unset,
        only_stronger: false,
    },
    Entry {
        key: hours::AWAKE,
        section: Section::Queue,
        kind: Kind::Bool,
        default: Value::Bool(true),
        only_stronger: true,
    },
    Entry {
        key: hours::PLUGGED,
        section: Section::Queue,
        kind: Kind::Bool,
        default: Value::Bool(false),
        only_stronger: true,
    },
    Entry {
        key: RETRO_EVERY,
        section: Section::Queue,
        kind: Kind::Int { min: 0, max: u32::MAX },
        default: Value::Int(0),
        only_stronger: false,
    },
    Entry {
        key: "stops.simple",
        section: Section::Stops,
        kind: Kind::Stops,
        default: Value::Text(Cow::Borrowed(kinds::NONE)),
        only_stronger: true,
    },
    Entry {
        key: "stops.medium",
        section: Section::Stops,
        kind: Kind::Stops,
        default: Value::Text(Cow::Borrowed(kinds::NONE)),
        only_stronger: true,
    },
    Entry {
        key: "stops.hard",
        section: Section::Stops,
        kind: Kind::Stops,
        default: Value::Text(Cow::Borrowed(kinds::NONE)),
        only_stronger: true,
    },
    Entry {
        key: "stops.bug",
        section: Section::Stops,
        kind: Kind::Stops,
        default: Value::Text(Cow::Borrowed(kinds::NONE)),
        only_stronger: true,
    },
    Entry {
        key: "stops.money",
        section: Section::Stops,
        kind: Kind::Stops,
        default: Value::Text(Cow::Borrowed(kinds::NONE)),
        only_stronger: true,
    },
    Entry {
        key: "stops.database",
        section: Section::Stops,
        kind: Kind::Stops,
        default: Value::Text(Cow::Borrowed(kinds::NONE)),
        only_stronger: true,
    },
    Entry {
        key: "stops.checks",
        section: Section::Stops,
        kind: Kind::Stops,
        default: Value::Text(Cow::Borrowed(kinds::NONE)),
        only_stronger: true,
    },
    Entry {
        key: "answers.simple",
        section: Section::Stops,
        kind: Kind::Answer,
        default: Value::Text(Cow::Borrowed(kinds::WAIT)),
        only_stronger: true,
    },
    Entry {
        key: "answers.medium",
        section: Section::Stops,
        kind: Kind::Answer,
        default: Value::Text(Cow::Borrowed(kinds::WAIT)),
        only_stronger: true,
    },
    Entry {
        key: "answers.hard",
        section: Section::Stops,
        kind: Kind::Answer,
        default: Value::Text(Cow::Borrowed(kinds::WAIT)),
        only_stronger: true,
    },
    Entry {
        key: "answers.bug",
        section: Section::Stops,
        kind: Kind::Answer,
        default: Value::Text(Cow::Borrowed(kinds::WAIT)),
        only_stronger: true,
    },
    Entry {
        key: "answers.money",
        section: Section::Stops,
        kind: Kind::Answer,
        default: Value::Text(Cow::Borrowed(kinds::WAIT)),
        only_stronger: true,
    },
    Entry {
        key: "answers.database",
        section: Section::Stops,
        kind: Kind::Answer,
        default: Value::Text(Cow::Borrowed(kinds::WAIT)),
        only_stronger: true,
    },
    Entry {
        key: "answers.checks",
        section: Section::Stops,
        kind: Kind::Answer,
        default: Value::Text(Cow::Borrowed(kinds::WAIT)),
        only_stronger: true,
    },
    Entry {
        key: "git.land",
        section: Section::Git,
        kind: Kind::Choice(flow::LANDS),
        default: Value::Text(Cow::Borrowed(flow::LANDS[0])),
        only_stronger: true,
    },
    Entry {
        key: "git.push",
        section: Section::Git,
        kind: Kind::Choice(flow::PUSHES),
        default: Value::Text(Cow::Borrowed(flow::PUSHES[0])),
        only_stronger: false,
    },
    Entry {
        key: "git.release",
        section: Section::Git,
        kind: Kind::Branch,
        default: Value::Unset,
        only_stronger: false,
    },
    Entry {
        key: SECRETS,
        section: Section::Git,
        kind: Kind::Bool,
        default: Value::Bool(true),
        // Отправленное назад не забрать, а файл проекта может изменить и сессия задачи.
        only_stronger: true,
    },
    Entry {
        key: tasks::KEY,
        section: Section::Tasks,
        kind: Kind::Choice(tasks::STORES),
        default: Value::Text(Cow::Borrowed("beads")),
        only_stronger: false,
    },
    Entry {
        key: store::KEEP_DAYS,
        section: Section::Tasks,
        kind: Kind::Int { min: 1, max: u32::MAX },
        default: Value::Int(store::DAYS),
        // Меньшее число стёрло бы старые копии, а файл проекта приходит из репозитория.
        only_stronger: true,
    },
    Entry {
        key: store::KEEP_MONTHS,
        section: Section::Tasks,
        kind: Kind::Int { min: 1, max: u32::MAX },
        default: Value::Int(store::MONTHS),
        // Меньшее число стёрло бы старые копии, а файл проекта приходит из репозитория.
        only_stronger: true,
    },
    Entry {
        key: "models.simple",
        section: Section::Models,
        kind: Kind::Model,
        default: Value::Text(Cow::Borrowed("haiku")),
        only_stronger: false,
    },
    Entry {
        key: "models.medium",
        section: Section::Models,
        kind: Kind::Model,
        default: Value::Text(Cow::Borrowed("sonnet")),
        only_stronger: false,
    },
    Entry {
        key: "models.hard",
        section: Section::Models,
        kind: Kind::Model,
        default: Value::Text(Cow::Borrowed("opus")),
        only_stronger: false,
    },
    Entry {
        key: "effort.simple",
        section: Section::Effort,
        kind: Kind::Choice(LEVEL_EFFORTS),
        default: Value::Text(Cow::Borrowed("low")),
        only_stronger: false,
    },
    Entry {
        key: "effort.medium",
        section: Section::Effort,
        kind: Kind::Choice(LEVEL_EFFORTS),
        default: Value::Text(Cow::Borrowed("medium")),
        only_stronger: false,
    },
    Entry {
        key: "effort.hard",
        section: Section::Effort,
        kind: Kind::Choice(LEVEL_EFFORTS),
        default: Value::Text(Cow::Borrowed("medium")),
        only_stronger: false,
    },
    Entry {
        key: "advisor.simple",
        section: Section::Advisor,
        kind: Kind::Advisor,
        default: Value::Text(Cow::Borrowed("none")),
        only_stronger: false,
    },
    Entry {
        key: "advisor.medium",
        section: Section::Advisor,
        kind: Kind::Advisor,
        default: Value::Text(Cow::Borrowed("none")),
        only_stronger: false,
    },
    Entry {
        key: "advisor.hard",
        section: Section::Advisor,
        kind: Kind::Advisor,
        default: Value::Text(Cow::Borrowed("none")),
        only_stronger: false,
    },
    Entry {
        key: "rate.enabled",
        section: Section::Rate,
        kind: Kind::Bool,
        default: Value::Bool(true),
        only_stronger: false,
    },
    Entry {
        key: "rate.model",
        section: Section::Rate,
        kind: Kind::Model,
        default: Value::Text(Cow::Borrowed("sonnet")),
        only_stronger: false,
    },
    Entry {
        key: "review.enabled",
        section: Section::Review,
        kind: Kind::Bool,
        default: Value::Bool(true),
        only_stronger: true,
    },
    Entry {
        key: "review.model",
        section: Section::Review,
        kind: Kind::Model,
        default: Value::Text(Cow::Borrowed(review::MODEL)),
        only_stronger: true,
    },
    Entry {
        key: "review.effort",
        section: Section::Review,
        kind: Kind::Choice(review::EFFORTS),
        default: Value::Text(Cow::Borrowed(review::EFFORT)),
        only_stronger: true,
    },
    Entry {
        key: "review.fixes_effort",
        section: Section::Review,
        kind: Kind::Choice(review::EFFORTS),
        default: Value::Text(Cow::Borrowed(review::FIXES_EFFORT)),
        only_stronger: true,
    },
    Entry {
        key: "review.rounds",
        section: Section::Review,
        kind: Kind::Int { min: 1, max: review::ROUNDS },
        default: Value::Int(review::ROUNDS),
        only_stronger: true,
    },
    Entry {
        key: "review.small_budget",
        section: Section::Review,
        kind: Kind::Dollars,
        default: Value::Int(review::SMALL_BUDGET),
        only_stronger: true,
    },
    Entry {
        key: "review.medium_budget",
        section: Section::Review,
        kind: Kind::Dollars,
        default: Value::Int(review::MEDIUM_BUDGET),
        only_stronger: true,
    },
    Entry {
        key: "review.budget",
        section: Section::Review,
        kind: Kind::Dollars,
        default: Value::Int(review::BUDGET),
        only_stronger: true,
    },
    Entry {
        key: "review.security_stop",
        section: Section::Review,
        kind: Kind::Bool,
        default: Value::Bool(true),
        only_stronger: true,
    },
    Entry {
        key: "checks.task_minutes",
        section: Section::Checks,
        kind: Kind::Int { min: 1, max: u32::MAX },
        default: Value::Int(TASK_MINUTES),
        only_stronger: false,
    },
    Entry {
        key: "checks.final_minutes",
        section: Section::Checks,
        kind: Kind::Int { min: 1, max: u32::MAX },
        default: Value::Int(FINAL_MINUTES),
        only_stronger: false,
    },
    Entry {
        key: "checks.accept_minutes",
        section: Section::Checks,
        kind: Kind::Int { min: 1, max: u32::MAX },
        default: Value::Int(ACCEPT_MINUTES),
        only_stronger: false,
    },
    Entry {
        key: "found.keep_days",
        section: Section::Found,
        kind: Kind::Int { min: 1, max: u32::MAX },
        default: Value::Int(KEEP_DAYS),
        only_stronger: false,
    },
    Entry {
        key: "clean.copies",
        section: Section::Clean,
        kind: Kind::Bool,
        default: Value::Bool(false),
        only_stronger: true,
    },
    Entry {
        key: "clean.branches",
        section: Section::Clean,
        kind: Kind::Bool,
        default: Value::Bool(false),
        only_stronger: true,
    },
    Entry {
        key: "clean.logs",
        section: Section::Clean,
        kind: Kind::Bool,
        default: Value::Bool(false),
        only_stronger: true,
    },
    Entry {
        key: "clean.shots",
        section: Section::Clean,
        kind: Kind::Bool,
        default: Value::Bool(false),
        only_stronger: true,
    },
    Entry {
        key: "clean.servers",
        section: Section::Clean,
        kind: Kind::Bool,
        default: Value::Bool(false),
        only_stronger: true,
    },
    Entry {
        key: "clean.boards",
        section: Section::Clean,
        kind: Kind::Bool,
        default: Value::Bool(false),
        only_stronger: true,
    },
    Entry {
        key: "session.compact",
        section: Section::Session,
        kind: Kind::Choice(COMPACTS),
        default: Value::Text(Cow::Borrowed(COMPACT)),
        only_stronger: false,
    },
    Entry {
        key: "session.mcp",
        section: Section::Session,
        kind: Kind::Bool,
        default: Value::Bool(false),
        only_stronger: false,
    },
    Entry {
        key: "session.keep_plugins",
        section: Section::Session,
        kind: Kind::Names,
        default: Value::Unset,
        only_stronger: false,
    },
    Entry {
        key: "session.tests",
        section: Section::Session,
        kind: Kind::Choice(TESTS),
        default: Value::Text(Cow::Borrowed("part")),
        only_stronger: false,
    },
    Entry {
        key: "session.build",
        section: Section::Session,
        kind: Kind::Folders,
        default: Value::Unset,
        only_stronger: false,
    },
    Entry {
        key: "session.long_output",
        section: Section::Session,
        // Верх — сколько Claude Code показывает сам: дальше он сокращает ответ и без нас.
        kind: Kind::Int { min: 5000, max: 30_000 },
        default: Value::Unset,
        only_stronger: false,
    },
    Entry {
        key: "ui.theme",
        section: Section::Ui,
        kind: Kind::Choice(theme::NAMES),
        default: Value::Text(Cow::Borrowed("terminal")),
        only_stronger: false,
    },
    Entry {
        key: "ui.card",
        section: Section::Ui,
        kind: Kind::Choice(&["right", "bottom"]),
        default: Value::Text(Cow::Borrowed("right")),
        only_stronger: false,
    },
    Entry {
        key: "ui.list_width",
        section: Section::Ui,
        kind: Kind::Int { min: 20, max: 80 },
        default: Value::Unset,
        only_stronger: false,
    },
    Entry {
        key: "ui.round",
        section: Section::Ui,
        kind: Kind::Choice(&["auto", "on", "off"]),
        default: Value::Text(Cow::Borrowed("auto")),
        only_stronger: false,
    },
    Entry {
        key: "ui.open",
        section: Section::Ui,
        kind: Kind::Choice(&["inside", "here", "tab"]),
        default: Value::Text(Cow::Borrowed("inside")),
        only_stronger: false,
    },
    Entry {
        key: "ui.view",
        section: Section::Ui,
        kind: Kind::Choice(&["state", "specs", "groups", "board"]),
        default: Value::Text(Cow::Borrowed("state")),
        only_stronger: false,
    },
    Entry {
        key: "window.theme",
        section: Section::Window,
        kind: Kind::Choice(&["system", "light", "dark"]),
        default: Value::Text(Cow::Borrowed("system")),
        only_stronger: false,
    },
    Entry {
        key: "window.session",
        section: Section::Window,
        kind: Kind::Choice(&["inside", "window"]),
        default: Value::Text(Cow::Borrowed("inside")),
        only_stronger: false,
    },
    Entry {
        key: "window.editor",
        section: Section::Window,
        kind: Kind::Choice(EDITORS),
        default: Value::Unset,
        only_stronger: false,
    },
    Entry {
        key: "window.icon",
        section: Section::Window,
        kind: Kind::Bool,
        default: Value::Bool(true),
        only_stronger: false,
    },
    Entry {
        key: "window.login",
        section: Section::Window,
        kind: Kind::Bool,
        default: Value::Bool(false),
        only_stronger: false,
    },
    Entry {
        key: "keys.pause",
        section: Section::Keys,
        kind: Kind::Key,
        default: Value::Text(Cow::Borrowed("p")),
        only_stronger: false,
    },
    Entry {
        key: "keys.answer",
        section: Section::Keys,
        kind: Kind::Key,
        default: Value::Text(Cow::Borrowed("a")),
        only_stronger: false,
    },
    Entry {
        key: "keys.open",
        section: Section::Keys,
        kind: Kind::Key,
        default: Value::Text(Cow::Borrowed("o")),
        only_stronger: false,
    },
    Entry {
        key: "keys.retry",
        section: Section::Keys,
        kind: Kind::Key,
        default: Value::Text(Cow::Borrowed("r")),
        only_stronger: false,
    },
    Entry {
        key: "keys.check",
        section: Section::Keys,
        kind: Kind::Key,
        default: Value::Text(Cow::Borrowed("c")),
        only_stronger: false,
    },
    Entry {
        key: "keys.stronger",
        section: Section::Keys,
        kind: Kind::Key,
        default: Value::Text(Cow::Borrowed("E")),
        only_stronger: false,
    },
    Entry {
        key: "keys.unmet",
        section: Section::Keys,
        kind: Kind::Key,
        default: Value::Text(Cow::Borrowed("U")),
        only_stronger: false,
    },
    Entry {
        key: "keys.drop",
        section: Section::Keys,
        kind: Kind::Key,
        default: Value::Text(Cow::Borrowed("x")),
        only_stronger: false,
    },
    Entry {
        key: "keys.search",
        section: Section::Keys,
        kind: Kind::Key,
        default: Value::Text(Cow::Borrowed("/")),
        only_stronger: false,
    },
    Entry {
        key: "keys.filter",
        section: Section::Keys,
        kind: Kind::Key,
        default: Value::Text(Cow::Borrowed("f")),
        only_stronger: false,
    },
    Entry {
        key: "keys.closed",
        section: Section::Keys,
        kind: Kind::Key,
        default: Value::Text(Cow::Borrowed("z")),
        only_stronger: false,
    },
    Entry {
        key: "keys.ready",
        section: Section::Keys,
        kind: Kind::Key,
        default: Value::Text(Cow::Borrowed("g")),
        only_stronger: false,
    },
    Entry {
        key: "keys.groups",
        section: Section::Keys,
        kind: Kind::Key,
        default: Value::Text(Cow::Borrowed("v")),
        only_stronger: false,
    },
    Entry {
        key: "keys.group",
        section: Section::Keys,
        kind: Kind::Key,
        default: Value::Text(Cow::Borrowed("t")),
        only_stronger: false,
    },
    Entry {
        key: "keys.start",
        section: Section::Keys,
        kind: Kind::Key,
        default: Value::Text(Cow::Borrowed("s")),
        only_stronger: false,
    },
    Entry {
        key: "keys.defer",
        section: Section::Keys,
        kind: Kind::Key,
        default: Value::Text(Cow::Borrowed("b")),
        only_stronger: false,
    },
    Entry {
        key: "keys.copy",
        section: Section::Keys,
        kind: Kind::Key,
        default: Value::Text(Cow::Borrowed("y")),
        only_stronger: false,
    },
    Entry {
        key: "keys.copy_command",
        section: Section::Keys,
        kind: Kind::Key,
        default: Value::Text(Cow::Borrowed("Y")),
        only_stronger: false,
    },
    Entry {
        key: "keys.found",
        section: Section::Keys,
        kind: Kind::Key,
        default: Value::Text(Cow::Borrowed("n")),
        only_stronger: false,
    },
];

/// Настройка по ключу; отказ называет все ключи.
pub fn find(key: &str) -> Result<&'static Entry, String> {
    TABLE.iter().find(|e| e.key == key).ok_or_else(|| {
        let known: Vec<_> = TABLE.iter().map(|e| e.key).collect();
        words::no_setting(key, &known.join(", "))
    })
}

impl Entry {
    /// Слова, из которых выбирают; пусто — значение набирают.
    pub fn options(&self) -> Vec<&'static str> {
        match self.kind {
            Kind::Choice(all) => all.to_vec(),
            Kind::Model => review::FAMILIES.iter().copied().chain([rate::ACCOUNT]).collect(),
            Kind::Advisor => [rate::NONE].into_iter().chain(review::FAMILIES).collect(),
            _ => Vec::new(),
        }
    }

    /// Кроме слов из списка годится и набранное имя.
    pub fn free(&self) -> bool {
        matches!(self.kind, Kind::Model | Kind::Advisor)
    }

    /// Значение, набранное человеком.
    pub fn parse(&self, text: &str) -> Result<Value, String> {
        let value = match self.kind {
            Kind::Bool => match text {
                "да" | "true" => Some(Value::Bool(true)),
                "нет" | "false" => Some(Value::Bool(false)),
                _ => None,
            },
            Kind::Int { .. } | Kind::Dollars | Kind::Percent => text.parse().ok().map(Value::Int),
            Kind::Prompt | Kind::Branch | Kind::Program | Kind::Choice(_) | Kind::Model | Kind::Advisor => {
                Some(Value::Text(Cow::Owned(text.to_owned())))
            }
            Kind::Names => names(text),
            Kind::Folders => folders(text),
            Kind::Account => plain_name(text).then(|| Value::Text(Cow::Owned(text.to_owned()))),
            Kind::Key => return keys::parse(self.key, text),
            Kind::Stops => stops(text),
            Kind::Hours => week(text),
            Kind::Time => time(text),
            Kind::Answer => Answer::parse(text).map(answer),
        };
        value.filter(|v| self.allows(v)).ok_or_else(|| words::bad_value(self.key, text, self.kind))
    }

    /// Значение из файла: тип JSON должен совпасть, строка «2» — не число.
    fn read(&self, json: &Json) -> Option<Value> {
        let value = match self.kind {
            Kind::Bool => json.as_bool().map(Value::Bool),
            Kind::Int { .. } | Kind::Dollars | Kind::Percent => {
                json.as_u64().and_then(|n| n.try_into().ok()).map(Value::Int)
            }
            Kind::Prompt | Kind::Branch | Kind::Program | Kind::Choice(_) | Kind::Model | Kind::Advisor => {
                json.as_str().map(|t| Value::Text(Cow::Owned(t.to_owned())))
            }
            Kind::Names => json.as_str().and_then(names),
            Kind::Folders => json.as_str().and_then(folders),
            Kind::Account => json.as_str().filter(|t| plain_name(t)).map(|t| Value::Text(Cow::Owned(t.to_owned()))),
            Kind::Key => json.as_str().and_then(|t| keys::parse(self.key, t).ok()),
            Kind::Stops => json.as_str().and_then(stops),
            Kind::Hours => json.as_str().and_then(week),
            Kind::Time => json.as_str().and_then(time),
            Kind::Answer => answer_of(json).map(answer),
        };
        value.filter(|v| self.allows(v))
    }

    /// Чем больше, тем строже; `None` — не сравнить.
    fn strength(&self, value: &Value) -> Option<usize> {
        match (self.kind, value) {
            // У этих строже «нет»: проект может только вернуть ожидание человека, а включить удаление — нет.
            (_, Value::Bool(b)) => {
                let off = matches!(
                    self.key,
                    "queue.accept_changes"
                        | "queue.land_groups"
                        | "queue.stronger"
                        | "queue.split"
                        | hours::AUTO_START
                        | hours::HOLD_QUESTIONS
                        | hours::AWAKE
                ) || self.section == Section::Clean;
                Some((*b != off).into())
            }
            (Kind::Percent, Value::Int(n)) => usize::try_from(*n).ok().map(|n| usize::MAX - n),
            // Меньше починок без человека — строже.
            (_, Value::Int(n))
                if matches!(self.key, "queue.cap_tokens_bug" | "queue.whole_fixes" | "queue.remerges") =>
            {
                usize::try_from(*n).ok().map(|n| usize::MAX - n)
            }
            (_, Value::Int(n)) => usize::try_from(*n).ok(),
            (Kind::Choice(all), Value::Text(t)) => all.iter().position(|word| word == t),
            (Kind::Model, Value::Text(t)) => review::strength(t),
            (Kind::Answer, Value::Text(t)) => match Answer::parse(t)? {
                Answer::After(minutes) => usize::try_from(minutes).ok(),
                Answer::Wait => Some(usize::MAX),
            },
            _ => None,
        }
    }

    fn allows(&self, value: &Value) -> bool {
        match (self.kind, value) {
            (Kind::Bool, Value::Bool(_)) => true,
            (Kind::Int { min, max }, Value::Int(n)) => (min..=max).contains(n),
            (Kind::Dollars, Value::Int(n)) => *n >= 1,
            (Kind::Percent, Value::Int(n)) => (1..=100).contains(n),
            (Kind::Prompt, Value::Text(t)) => t.contains("{id}"),
            (Kind::Branch, Value::Text(t)) => !t.trim().is_empty(),
            (Kind::Program, Value::Text(t)) => t.starts_with('/') || t.starts_with("~/"),
            // Негодные имена сюда не доходят: их отсеял разбор.
            (
                Kind::Names | Kind::Folders | Kind::Account | Kind::Stops | Kind::Hours | Kind::Time | Kind::Answer,
                Value::Text(_),
            ) => true,
            (Kind::Choice(all), Value::Text(t)) => all.contains(&&**t),
            (Kind::Model, Value::Text(t)) => names_model(t) && t != rate::NONE,
            (Kind::Advisor, Value::Text(t)) => names_model(t) && t != rate::ACCOUNT,
            (Kind::Key, Value::Text(t)) => keys::parse(self.key, t).is_ok(),
            _ => false,
        }
    }
}

/// Список имён без пробелов и повторов; `None` — пусто или это не имена.
fn names(text: &str) -> Option<Value> {
    let mut all: Vec<&str> = Vec::new();
    for name in text.split(',').map(str::trim).filter(|n| !n.is_empty()) {
        if name.starts_with('-') || !name.chars().all(|c| c.is_alphanumeric() || "._-@".contains(c)) {
            return None;
        }
        if !all.contains(&name) {
            all.push(name);
        }
    }
    (!all.is_empty()).then(|| Value::Text(Cow::Owned(all.join(","))))
}

/// Остановки в их обычном порядке и без повторов; `None` — слово незнакомо.
fn stops(text: &str) -> Option<Value> {
    Rule::parse(text).map(|rule| Value::Text(Cow::Owned(rule.text())))
}

/// Часы недели в одной записи, как бы их ни набрали.
fn week(text: &str) -> Option<Value> {
    text.parse::<Week>().ok().map(|week| Value::Text(Cow::Owned(week.to_string())))
}

/// Время в одной записи: «8:30» — это «08:30».
fn time(text: &str) -> Option<Value> {
    hours::clock(text).map(|at| Value::Text(Cow::Owned(at.strftime("%H:%M").to_string())))
}

fn answer(answer: Answer) -> Value {
    Value::Text(Cow::Owned(answer.to_string()))
}

/// Папки проекта без повторов; `None` — пусто или путь ведёт мимо сборки: наружу, в `.git` или к копиям задач.
fn folders(text: &str) -> Option<Value> {
    let mut all: Vec<&str> = Vec::new();
    for path in text.split(',').map(|p| p.trim().trim_end_matches('/')).filter(|p| !p.is_empty()) {
        let inside = path.split('/').all(|part| !matches!(part.to_lowercase().as_str(), "" | "." | ".." | ".git"));
        let own = path.split('/').next().is_some_and(|first| first.eq_ignore_ascii_case(".claude"));
        if !inside || own || path.starts_with(['-', '~']) || path.chars().any(char::is_control) {
            return None;
        }
        if !all.contains(&path) {
            all.push(path);
        }
    }
    (!all.is_empty()).then(|| Value::Text(Cow::Owned(all.join(","))))
}

/// Полное имя модели проверить нечем — ошибку назовёт Claude Code. Здесь только то, что точно не имя:
/// пробелы, управляющие знаки и то, что сошло бы за флаг.
fn names_model(text: &str) -> bool {
    !text.is_empty() && !text.starts_with('-') && !text.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// Что назвал один источник.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layer {
    origin: Origin,
    values: BTreeMap<&'static str, Value>,
    /// Имя и папка, как записаны.
    accounts: Vec<(String, String)>,
    kinds: Vec<Own>,
}

impl Layer {
    /// Что источник сказал о видах задач.
    fn rules(&self) -> Rules {
        let mut rules = Rules::default();
        rules.own.clone_from(&self.kinds);
        for kind in kinds::Kind::ALL {
            let text = |key| self.values.get(key).and_then(Value::text);
            let stops = text(kind.key()).and_then(Rule::parse);
            let answer = text(kind.answer_key()).and_then(Answer::parse);
            if stops.is_some() || answer.is_some() {
                rules.set(kind, Rule { answer, ..stops.unwrap_or_default() });
            }
        }
        rules
    }

    /// Названное флагами запуска: их уже проверил разбор командной строки. Незаданное — `Unset`.
    pub fn flags(named: impl IntoIterator<Item = (&'static str, Value)>) -> Self {
        let values = named.into_iter().filter(|(_, v)| *v != Value::Unset).collect();
        Self { origin: Origin::Flag, values, accounts: Vec::new(), kinds: Vec::new() }
    }

    pub fn origin(&self) -> Origin {
        self.origin
    }
}

/// Назвал ли источник эту настройку.
pub fn named(layers: &[Layer], origin: Origin, entry: &Entry) -> bool {
    layers.iter().any(|l| l.origin == origin && l.values.contains_key(entry.key))
}

/// Что записано об этой настройке в файле `origin`.
pub fn written(layers: &[Layer], origin: Origin, entry: &Entry) -> Option<Value> {
    layers.iter().filter(|l| l.origin == origin).find_map(|l| l.values.get(entry.key).cloned())
}

/// Значение, как оно записано: без оглядки на то, вправе ли источник его назначить.
pub fn resolve_raw(entry: &Entry, layers: &[Layer]) -> Value {
    let named = layers.iter().find_map(|l| l.values.get(entry.key));
    named.unwrap_or(&entry.default).clone()
}

/// Ослабит ли проверки запись в файл `origin` (без `value` — сброс). Файл человека смотрят без
/// файла этого проекта: он действует и во всех остальных. Что не сравнить по силе, считается
/// ослаблением.
pub fn weakens(layers: &[Layer], origin: Origin, entry: &Entry, value: Option<Value>) -> bool {
    // Подтверждения ждут только проверки: свой предел расходов человек меняет без вопросов.
    if !entry.only_stronger || !(entry.section == Section::Review || entry.key == SECRETS) {
        return false;
    }
    let mut seen: Vec<Layer> = layers.to_vec();
    if origin != Origin::Project {
        seen.retain(|l| l.origin != Origin::Project);
    }
    let was = resolve(entry, &seen).0;
    let new = resolve(entry, &rewritten(&seen, origin, entry, value)).0;
    let stronger = entry.strength(&new).zip(entry.strength(&was)).is_some_and(|(new, was)| new >= was);
    new != was && !stronger
}

/// Источники, какими они станут после записи в `origin`; без `value` ключ убран.
pub fn rewritten(layers: &[Layer], origin: Origin, entry: &Entry, value: Option<Value>) -> Vec<Layer> {
    let mut all = layers.to_vec();
    let at = all.iter().position(|l| l.origin == origin).unwrap_or_else(|| {
        // Файл проекта старше файла человека.
        let at = if origin == Origin::Project { 0 } else { all.len() };
        all.insert(at, Layer { origin, values: BTreeMap::new(), accounts: Vec::new(), kinds: Vec::new() });
        at
    });
    match value {
        Some(value) => all[at].values.insert(entry.key, value),
        None => all[at].values.remove(entry.key),
    };
    all
}

/// Разделы файла; не тот вид — словами, что не так.
pub(crate) fn sections(text: &str) -> Result<Map<String, Json>, String> {
    match serde_json::from_str(text) {
        Ok(Json::Object(top)) => Ok(top),
        Ok(_) => Err(words::NOT_SECTIONS.into()),
        Err(e) => Err(words::not_json(&e.to_string())),
    }
}

/// Читает файл источника. Второе — что в нём пропущено и почему.
pub fn layer(origin: Origin, text: &str) -> (Layer, Vec<String>) {
    let mut values = BTreeMap::new();
    let mut skipped = Vec::new();
    let (mut accounts, mut kinds) = (Vec::new(), Vec::new());
    let top = sections(text).unwrap_or_else(|why| {
        skipped.push(why);
        Map::new()
    });
    for (section, body) in &top {
        if section == ACCOUNTS {
            // Файл в git не должен уводить сессии в другую папку.
            match origin {
                Origin::Project => skipped.push(words::key_is_personal(ACCOUNTS)),
                _ => accounts = listed(body, &mut skipped),
            }
            continue;
        }
        if section == KINDS {
            kinds = own_kinds(body, &mut skipped);
            continue;
        }
        let Some(body) = body.as_object() else {
            skipped.push(words::not_a_section(section));
            continue;
        };
        for (name, json) in body {
            match find(&format!("{section}.{name}")) {
                Ok(entry) if entry.personal() && origin == Origin::Project => {
                    skipped.push(words::key_is_personal(entry.key));
                }
                Ok(entry) => match entry.read(json) {
                    Some(value) => {
                        values.insert(entry.key, value);
                    }
                    None => skipped.push(words::bad_value(entry.key, &json.to_string(), entry.kind)),
                },
                Err(why) => skipped.push(why),
            }
        }
    }
    keys::untangle(&mut values, &mut skipped);
    (Layer { origin, values, accounts, kinds }, skipped)
}

/// Почему эту правку нельзя записать вовсе: клавиша занята другим действием или пишется не туда.
/// Без `value` — сброс.
pub fn refusal(layers: &[Layer], entry: &Entry, value: Option<&Value>, shared: bool) -> Option<String> {
    // Убрать из проекта `retro.every` можно: прежние версии его туда записывали.
    if shared && entry.personal() && !(value.is_none() && entry.key == RETRO_EVERY) {
        return Some(words::key_is_personal(entry.key));
    }
    if entry.kind == Kind::Account {
        // Папка здесь не нужна: сверяется только имя.
        return value.and_then(Value::text).and_then(|name| account(layers, Path::new(""), name).err());
    }
    if entry.kind != Kind::Key {
        return None;
    }
    let wanted = value.unwrap_or(&entry.default);
    let holder = keys::actions().find(|e| e.key != entry.key && resolve(e, layers).0 == *wanted)?;
    Some(words::key_taken(wanted, holder.key))
}

/// Значение настройки: из первого источника, который его назвал, иначе умолчание.
pub fn resolve(entry: &Entry, layers: &[Layer]) -> (Value, Origin) {
    let first = |project: bool| {
        let layers = layers.iter().filter(|l| project || l.origin != Origin::Project);
        let named = layers.into_iter().find_map(|l| l.values.get(entry.key).map(|v| (v.clone(), l.origin)));
        named.unwrap_or_else(|| (entry.default.clone(), Origin::Default))
    };
    let named = first(true);
    if !entry.only_stronger || named.1 != Origin::Project {
        return named;
    }
    let own = first(false);
    if entry.kind == Kind::Stops {
        let rule = |value: &Value| value.text().and_then(Rule::parse).unwrap_or_default();
        let (new, was) = (rule(&named.0), rule(&own.0));
        let both = new.join(was);
        return if both == was && new != was { own } else { (Value::Text(Cow::Owned(both.text())), Origin::Project) };
    }
    let stronger = entry.strength(&named.0).zip(entry.strength(&own.0)).is_some_and(|(new, was)| new > was);
    if named.0 == own.0 || stronger { named } else { own }
}

/// Новый текст файла человека: в списке аккаунтов появилась запись `name` с папкой `dir` или, без
/// `dir`, не стало записи `name`. `None` — убирать нечего. Негодные записи остаются, как были.
pub fn edit_accounts(text: Option<&str>, name: &str, dir: Option<&str>) -> Result<Option<String>, String> {
    let mut top = text.map(sections).transpose()?.unwrap_or_default();
    let list = top.entry(ACCOUNTS).or_insert_with(|| Json::Array(Vec::new()));
    let Some(list) = list.as_array_mut() else { return Err(words::NOT_ACCOUNTS.into()) };
    match dir {
        Some(dir) => list.push(serde_json::json!({ "name": name, "dir": dir })),
        None => {
            let had = list.len();
            list.retain(|item| item.get("name").and_then(Json::as_str) != Some(name));
            if list.len() == had {
                return Ok(None);
            }
            if list.is_empty() {
                top.remove(ACCOUNTS);
            }
        }
    }
    Ok(Some(format!("{:#}\n", Json::Object(top))))
}

/// Имя аккаунта по его папке: `~/.claude-work` — `work`; занятое получает номер.
pub fn account_name(dir: &Path, taken: &[Account]) -> String {
    let folder = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let folder = folder.trim_start_matches('.');
    let folder = folder.strip_prefix("claude-").unwrap_or(folder);
    let plain: String =
        folder.chars().map(|c| if c.is_alphanumeric() || "._-@".contains(c) { c } else { '-' }).collect();
    let plain = plain.trim_start_matches('-');
    let base = if plain.is_empty() || plain == MAIN { "account" } else { plain };
    let free = |name: &String| !taken.iter().any(|a| a.name == *name);
    let numbered = (2..).map(|n| format!("{base}-{n}"));
    std::iter::once(base.to_owned()).chain(numbered).find(free).unwrap_or_else(|| base.to_owned())
}

/// Новый текст файла: настройка записана или, без `value`, убрана; остальное как было.
/// `None` — менять нечего. Файл, который не разобрать, не переписывается.
pub fn edit(text: Option<&str>, entry: &Entry, value: Option<Value>) -> Result<Option<String>, String> {
    let mut top = text.map(sections).transpose()?.unwrap_or_default();
    let (section, name) = entry.key.split_once('.').unwrap_or((entry.key, ""));
    if top.get(section).is_some_and(|body| !body.is_object()) {
        return Err(words::not_a_section(section));
    }
    match value {
        Some(value) => {
            let json = match value {
                Value::Bool(b) => Json::from(b),
                Value::Int(n) => Json::from(n),
                Value::Text(t) => Json::from(&*t),
                Value::Unset => Json::Null,
            };
            let body = top.entry(section).or_insert_with(|| Json::Object(Map::new()));
            if let Some(body) = body.as_object_mut() {
                body.insert(name.into(), json);
            }
        }
        None => {
            let Some(body) = top.get_mut(section).and_then(Json::as_object_mut) else { return Ok(None) };
            if body.remove(name).is_none() {
                return Ok(None);
            }
            if body.is_empty() {
                top.remove(section);
            }
        }
    }
    Ok(Some(format!("{:#}\n", Json::Object(top))))
}
