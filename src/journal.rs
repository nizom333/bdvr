//! Журнал сессии Claude Code: что агент делает и чего это стоит.
//!
//! Формат журнала внутренний и может поменяться с любым обновлением, поэтому о нём знает
//! только этот файл, а непонятная запись — не ошибка: её просто нет на экране. Решений по
//! журналу очередь не принимает, кроме одного: отказ API виден только здесь (`Halt`).

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::ops::AddAssign;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::report::{Report, Status};
use crate::stop::Mark;
use crate::study::{self, Cause, Edited, Output, Part, Purpose, Spent, Study, Tool, Turn};
use crate::{pace, price, words};

/// Программы, которые только читают файлы: по их доводам видно, что раздуло контекст.
const READERS: [&str; 8] = ["cat", "sed", "head", "tail", "ls", "find", "wc", "nl"];

/// Сколько знаков команды показывать.
const COMMAND: usize = 100;

/// Поиск обходит все папки проектов Claude: 25.12.2026 их 1791, и раз в секунду это стоило окну
/// половины предела процессора в покое.
const SEARCH_EVERY: Duration = Duration::from_secs(15);

/// Токены: вход, выход, запись в кеш и чтение из него.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Spend {
    pub input: u64,
    pub output: u64,
    pub written: u64,
    /// Сколько из `written` записано на час: такая запись дороже пятиминутной.
    pub hour: u64,
    pub read: u64,
    /// Цена по прайсу API в миллионных долях доллара.
    pub micros: u64,
    /// Запасная цена запросов к моделям не из прайса (`price::guess`): её считают пределы расходов.
    pub guessed: u64,
    /// Сколько из `written` записано заново: кеш остыл, пока сессия ждала, и контекст оплачен ещё раз.
    pub again: u64,
    pub paid: Paid,
    /// Советник — сильная модель, которую сессия зовёт внутри своего ответа. Его токены отдельно:
    /// это не контекст сессии. В `micros` и `paid` его цена уже есть.
    pub advisor: Advisor,
}

/// Вызовы советника: вход (вместе с кешем), ответ и цена по прайсу его модели.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Advisor {
    pub calls: u32,
    pub input: u64,
    pub output: u64,
    pub micros: u64,
    /// Часть `micros` за ответ.
    pub answer_micros: u64,
}

/// Цена по видам токенов, в миллионных долях доллара. Чтение кеша обычно больше всего по счёту
/// токенов и меньше всего по цене: без цен рядом миллионы токенов пугают зря.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Paid {
    /// Новое в контексте: вход и запись в кеш.
    pub new: u64,
    pub output: u64,
    pub read: u64,
    /// Часть `new` за запись заново.
    pub again: u64,
}

impl Spend {
    /// Всё новое, что прочитали модели: вход, запись в кеш и вход советника.
    pub fn fresh(&self) -> u64 {
        self.input + self.written + self.advisor.input
    }

    /// Всё, что ответили модели, вместе с советником.
    pub fn answered(&self) -> u64 {
        self.output + self.advisor.output
    }

    /// Все токены, вместе с чтением из кеша.
    pub fn tokens(&self) -> u64 {
        self.fresh() + self.answered() + self.read
    }
}

impl AddAssign for Spend {
    fn add_assign(&mut self, o: Self) {
        self.input += o.input;
        self.output += o.output;
        self.written += o.written;
        self.hour += o.hour;
        self.read += o.read;
        self.micros += o.micros;
        self.guessed += o.guessed;
        self.again += o.again;
        self.paid.new += o.paid.new;
        self.paid.output += o.paid.output;
        self.paid.read += o.paid.read;
        self.paid.again += o.paid.again;
        self.advisor.calls += o.advisor.calls;
        self.advisor.input += o.advisor.input;
        self.advisor.output += o.advisor.output;
        self.advisor.micros += o.advisor.micros;
        self.advisor.answer_micros += o.advisor.answer_micros;
    }
}

/// Отказ API, на котором оборвался ход.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Halt {
    pub kind: HaltKind,
    pub at: Timestamp,
    /// Лимит: когда сбросится, если сказано.
    pub until: Option<Timestamp>,
    /// Что сказал сам Claude Code.
    pub said: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HaltKind {
    Limit,
    /// Сеть, сервер или сон компьютера: пройдёт само.
    Server,
    /// Вход или оплата: сам не пройдёт.
    Access,
}

/// Жива ли сессия и чего стоит.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pulse {
    pub last: Timestamp,
    pub halt: Option<Halt>,
    pub micros: u64,
    /// Запасная цена запросов к моделям не из прайса: у них `micros` всегда ноль.
    pub guessed: u64,
    /// Все токены сессии, как в `bdvr spend`.
    pub tokens: u64,
    /// Контекст последнего запроса самой сессии, в токенах; сразу после сжатия — ноль.
    pub context: u64,
    /// Сессия сказала, что работа готова.
    pub ready: bool,
    /// Ход закончен: по отметке хука или по последней записи журнала.
    pub ended: bool,
    /// Когда сессии в последний раз что-то сказали: с этого начался нынешний ход.
    pub told: Option<Timestamp>,
    /// По журналу идёт команда: вызов без ответа или пущенное в фон.
    pub running: bool,
}

impl Pulse {
    /// Учитывает отчёт задачи, если он сдан в этом ходу: он точнее слова READY в тексте.
    pub fn hear(&mut self, report: &Report) {
        if self.told.is_none_or(|told| report.at >= told) {
            self.ready = report.status == Status::Ready;
        }
    }
}

/// Слова агента и вызовы инструментов, которые шли за ними.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub at: Timestamp,
    /// Когда закончился последний вызов.
    pub until: Timestamp,
    pub text: String,
    pub calls: u32,
    pub failed: u32,
}

/// Сколько последних действий помнить.
const RECENT: usize = 8;

/// Что агент сделал: словами это называет [`words::did`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Первая строка того, что он сказал.
    Said(String),
    /// Имена файлов, прочитанных подряд.
    Read(Vec<String>),
    Wrote {
        file: String,
        lines: usize,
    },
    Edited(String),
    Searched(String),
    /// Описание, которое агент дал команде или помощнику.
    Ran(String),
    /// Команда без описания: в её тексте может быть ключ.
    Command,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Did {
    pub at: Timestamp,
    pub what: Action,
}

/// Вызов инструмента: для полоски на карточке.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Call {
    Running,
    Ok,
    Failed,
}

/// Начатый вызов: его место в `calls`, шаг, инструмент и что он делает.
#[derive(Debug, Clone)]
struct Open {
    at: Timestamp,
    call: usize,
    step: usize,
    tool: String,
    what: String,
    /// Команда или путь как есть: в ней может быть ключ, поэтому только для показа человеку.
    exact: String,
    purpose: Purpose,
}

/// Где начался ход.
#[derive(Debug, Clone, Copy)]
struct Began {
    cause: Cause,
    /// Номер первого запроса хода в `asked`.
    from: usize,
    pause: Option<u64>,
    compacted: bool,
}

/// Журнал одной сессии; дочитывается с того места, где остановились.
#[derive(Debug, Clone, Default)]
pub struct Journal {
    files: HashMap<PathBuf, u64>,
    /// Когда последний раз искали файлы.
    searched: Option<Instant>,
    /// Ответ модели записан несколькими строками с одним расходом: считается раз, по id.
    spend: HashMap<String, Spend>,
    steps: Vec<Step>,
    calls: Vec<Call>,
    /// Незаконченные вызовы по id.
    open: HashMap<String, Open>,
    /// Последнее начатое действие.
    doing: String,
    /// Последние действия, старые впереди.
    recent: VecDeque<Did>,
    started: Option<Timestamp>,
    last: Option<Timestamp>,
    /// Запросы самой сессии по порядку; остальные расходы — субагентов.
    asked: Vec<String>,
    /// Сколько запросов было до первой правки файла.
    reading: Option<usize>,
    /// Что меняли все вызовы того запроса вместе.
    first_edit: Option<Edited>,
    /// Сессия отчиталась, и с тех пор её никто не просил продолжать.
    over: bool,
    /// Запросы после отчёта.
    after: HashSet<String>,
    /// Отчёт уже был: всё, что сессию просят делать дальше, — возврат.
    handed: bool,
    /// Запросы после возвратов.
    returned: HashSet<String>,
    /// После скольких запросов сжимали контекст.
    compacted: Vec<u32>,
    /// С чего начался первый ход: сессия могла сменить прежнюю ради исправлений.
    start: Cause,
    /// Начала ходов после запуска.
    turns: Vec<Began>,
    /// Когда сессия сделала последний запрос: от него остывает кеш.
    requested: Option<Timestamp>,
    tools: BTreeMap<String, Tool>,
    biggest: Vec<Output>,
    /// Прочитанное после последнего сжатия контекста и сколько раз что прочитано повторно.
    seen: HashSet<String>,
    rereads: BTreeMap<String, u32>,
    /// Назначение запроса по его вызовам, свои и субагентов.
    purposes: HashMap<String, Purpose>,
    /// Вызовы по запросам; запись одного вызова может прийти дважды, поэтому считаются id вызовов.
    tool_ids: HashMap<String, HashSet<String>>,
    /// Знаки вывода по назначениям вызовов.
    chars: BTreeMap<Purpose, u64>,
    model: String,
    halt: Option<Halt>,
    /// Фоновые команды, мониторы и субагенты сессии, о конце которых она ещё не узнала.
    background: HashSet<String>,
    /// Последняя запись самой сессии или её субагента.
    active: Option<Timestamp>,
    /// Последние слова сессии — отчёт с `READY`.
    ready: bool,
    /// После отчёта пришло уведомление, и сессия с тех пор ничего не делала.
    noted: bool,
    /// Ход кончился, и следующий не начинался.
    ended: bool,
    /// Последние слова человека или модели.
    spoke: Option<Timestamp>,
    /// То же, что `Pulse::told`.
    told: Option<Timestamp>,
}

/// Последняя строка отчёта, которой сессия объявляет работу готовой. Без неё замолчавшая на
/// полпути сессия выглядела бы закончившей.
pub const READY: &str = "READY";

/// Записи от `user`, которые пишет сама программа: это не просьба продолжать.
const PROGRAM: [&str; 5] =
    ["<task-notification>", "<local-command", "<command-", "<system-reminder>", "[Request interrupted"];

fn says_ready(text: &str) -> bool {
    text.lines().next_back().is_some_and(|l| l.trim_matches(|c: char| !c.is_alphanumeric()) == READY)
}

/// Отчёт без служебной строки.
fn report(text: &str) -> &str {
    if says_ready(text) { text.rsplit_once('\n').map_or("", |(report, _)| report.trim_end()) } else { text }
}

impl Journal {
    /// Дочитывает журнал сессии `session` (полный id) аккаунта `account`.
    pub fn read(&mut self, account: &Path, session: &str) {
        self.search(account, session);
        self.read_on();
    }

    /// Как `read`, но для того, кто зовёт каждую секунду: новые файлы ищутся раз в `SEARCH_EVERY`.
    pub fn poll(&mut self, account: &Path, session: &str) {
        if self.files.is_empty() || self.searched.is_none_or(|at| at.elapsed() >= SEARCH_EVERY) {
            self.search(account, session);
        }
        self.read_on();
    }

    fn search(&mut self, account: &Path, session: &str) {
        let known: HashSet<PathBuf> = self.files.keys().cloned().collect();
        for path in find(account, session) {
            if !known.contains(&path) {
                self.files.insert(path, 0);
            }
        }
        self.searched = Some(Instant::now());
    }

    fn read_on(&mut self) {
        let mut paths: Vec<_> = self.files.keys().cloned().collect();
        paths.sort_by_key(|p| fs::metadata(p).and_then(|m| m.created()).ok());
        for path in paths {
            self.read_file(&path);
        }
    }

    fn read_file(&mut self, path: &Path) {
        let from = self.files.get(path).copied().unwrap_or_default();
        let Ok(mut file) = File::open(path) else { return };
        if file.seek(SeekFrom::Start(from)).is_err() {
            return;
        }
        let helper = path.parent().is_some_and(|d| d.ends_with("subagents"));
        let mut lines = BufReader::new(file);
        let mut at = from;
        let mut line = Vec::new();
        while lines.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
            // Строку ещё дописывают: прочтём в следующий раз целиком.
            if line.last() != Some(&b'\n') {
                break;
            }
            at += line.len() as u64;
            if let Ok(record) = serde_json::from_slice::<Value>(&line) {
                self.take(&record, helper);
            }
            line.clear();
        }
        self.files.insert(path.to_owned(), at);
    }

    /// `helper` — запись субагента: в ленту не идёт, но стоит денег.
    fn take(&mut self, r: &Value, helper: bool) {
        let message = &r["message"];
        // «<synthetic>» — слова самой программы: запроса к модели не было, нули в usage — не расход.
        let synthetic = message["model"].as_str().is_some_and(|m| m.starts_with('<'));
        if let Some(usage) = message.get("usage").filter(|_| !synthetic) {
            let id = message["id"].as_str().or(r["uuid"].as_str()).unwrap_or_default();
            self.count(id, message["model"].as_str().unwrap_or_default(), usage);
            if !helper && r["isSidechain"] != true && !self.asked.iter().any(|a| a == id) {
                self.asked.push(id.to_owned());
                if self.over {
                    self.after.insert(id.to_owned());
                } else if self.handed {
                    self.returned.insert(id.to_owned());
                }
            }
        }
        let id = message["id"].as_str().or(r["uuid"].as_str()).unwrap_or_default();
        for part in message["content"].as_array().into_iter().flatten().filter(|p| p["type"] == "tool_use") {
            let tool = part["name"].as_str().unwrap_or_default();
            let purpose = study::purpose(tool, part["input"]["command"].as_str().unwrap_or_default());
            let known = self.purposes.entry(id.to_owned()).or_insert(purpose);
            *known = (*known).min(purpose);
            self.tool_ids.entry(id.to_owned()).or_default().insert(part["id"].as_str().unwrap_or_default().to_owned());
        }
        self.active = self.active.max(r["timestamp"].as_str().and_then(|t| t.parse().ok()));
        if helper || r["isSidechain"] == true {
            return;
        }
        self.follow(r);
        if r["subtype"] == "compact_boundary" {
            self.compacted.push(self.asked.len() as u32);
        }
        // «<synthetic>» — слова самой программы, а не модели.
        if let Some(model) = message["model"].as_str().filter(|m| !m.starts_with('<')) {
            model.clone_into(&mut self.model);
        }
        let Some(at) = r["timestamp"].as_str().and_then(|t| t.parse().ok()) else { return };
        if r["type"] == "user" && r["isMeta"] != true {
            self.turn(at, r);
        }
        if message.get("usage").is_some() && !synthetic {
            self.requested = Some(at);
        }
        self.started.get_or_insert(at);
        self.last = Some(at);
        // Любые следующие слова человека или модели значат, что ход пошёл дальше.
        if r["type"] == "user" || r["type"] == "assistant" {
            self.halt = (r["isApiErrorMessage"] == true).then(|| halt(r, at));
            self.ended = false;
            self.spoke = Some(at);
        }
        self.ended |= r["type"] == "system" && r["subtype"] == "turn_duration";
        if let Some(text) = message["content"].as_str().filter(|_| r["type"] == "user") {
            // Уведомление самой программы — не просьба продолжать.
            let notice = text.starts_with("<task-notification>");
            self.over &= notice;
            self.noted = notice && (self.ready || self.noted);
            // Прежнее «готово» было о прежней работе.
            self.ready = false;
            if !notice {
                self.told = Some(at);
            }
        }
        // Отказ API — не ответ на уведомление.
        self.noted &= r["isApiErrorMessage"] != true;
        for part in message["content"].as_array().into_iter().flatten() {
            match part["type"].as_str() {
                Some("text") if r["type"] == "user" => (self.ready, self.told) = (false, Some(at)),
                Some("text") if r["type"] == "assistant" => {
                    let text = part["text"].as_str().unwrap_or_default().trim();
                    if !text.is_empty() {
                        self.over |= says_ready(text);
                        self.handed |= says_ready(text);
                        self.ready = says_ready(text) || self.noted;
                        let said = report(text).lines().map(str::trim).find(|l| !l.is_empty());
                        if let Some(said) = said {
                            self.did(at, Action::Said(said.to_owned()));
                        }
                        self.steps.push(Step { at, until: at, text: text.to_owned(), calls: 0, failed: 0 });
                    }
                }
                Some("tool_use") => self.begin(at, part, r["cwd"].as_str().unwrap_or_default()),
                Some("tool_result") => self.end(at, part),
                _ => {}
            }
        }
    }

    /// Следит за тем, что сессия пустила в фон: начало видно в ответе инструмента, конец — в
    /// уведомлении (в очереди сообщений, вложением или обычной записью) или в `TaskStop`.
    fn follow(&mut self, r: &Value) {
        let result = &r["toolUseResult"];
        let id = |key: &str| result[key].as_str();
        let monitor = id("taskId").filter(|_| result.get("persistent").is_some());
        let agent = id("agentId").filter(|_| result["isAsync"] == true);
        if let Some(id) = id("backgroundTaskId").or(monitor).or(agent) {
            self.background.insert(id.to_owned());
        }
        if let Some(stopped) = id("task_id") {
            self.background.remove(stopped);
        }
        let notices = [&r["content"], &r["attachment"]["prompt"], &r["message"]["content"]];
        for text in notices.into_iter().filter_map(Value::as_str) {
            // Событие монитора приходит без статуса: он ещё идёт.
            if text.starts_with("<task-notification>") && text.contains("<status>") {
                let done = text.split_once("<task-id>").and_then(|(_, t)| t.split_once("</task-id>"));
                if let Some((done, _)) = done {
                    self.background.remove(done);
                }
            }
        }
    }

    /// Сессия ждёт конца того, что сама пустила в фон.
    pub fn has_background(&self) -> bool {
        !self.background.is_empty()
    }

    /// Вызов без ответа. Начатый раньше последних слов человека — о прошлом ходе: ответа не будет.
    fn has_open(&self) -> bool {
        self.open.values().any(|call| self.told.is_none_or(|told| call.at >= told))
    }

    /// Инструмент и команда или путь последнего вызова без ответа в этом ходу: о нём и спрашивают
    /// разрешения.
    pub fn asking(&self) -> Option<(&str, &str)> {
        let now = |call: &&Open| self.told.is_none_or(|told| call.at >= told);
        let last = self.open.values().filter(now).max_by_key(|call| call.call)?;
        Some((&last.tool, &last.exact))
    }

    /// Когда писали в последний раз она или её субагенты.
    pub fn active(&self) -> Option<Timestamp> {
        self.active
    }

    /// Начинает новый ход, если запись — слова сессии или сжатие контекста. Результаты
    /// инструментов тоже приходят от `user`, но ход начинает только текст.
    fn turn(&mut self, at: Timestamp, r: &Value) {
        let content = &r["message"]["content"];
        let text = content
            .as_str()
            .or_else(|| content.as_array()?.iter().find(|p| p["type"] == "text")?["text"].as_str())
            .unwrap_or_default();
        // Всё до первого запроса — это запуск.
        if self.asked.is_empty() {
            if let Some((cause, handed)) = words::took_over(text) {
                self.start = cause;
                self.handed = handed;
            }
            return;
        }
        let from = self.asked.len();
        if r["isCompactSummary"] == true {
            // Прочитанного в контексте больше нет: читать заново — не промах.
            self.seen.clear();
            match self.turns.last_mut() {
                Some(turn) if turn.from == from => turn.compacted = true,
                _ => self.turns.push(Began { cause: Cause::Compaction, from, pause: None, compacted: false }),
            }
        } else if !text.is_empty() && !PROGRAM.iter().any(|p| text.starts_with(p)) {
            let pause = self.requested.map(|last| at.duration_since(last).as_secs().max(0) as u64);
            self.turns.push(Began { cause: words::woke(text), from, pause, compacted: false });
        }
    }

    fn begin(&mut self, at: Timestamp, part: &Value, cwd: &str) {
        self.reads(part, cwd);
        (self.ready, self.noted) = (false, false);
        if self.steps.is_empty() {
            self.steps.push(Step { at, until: at, text: String::new(), calls: 0, failed: 0 });
        }
        let step = self.steps.len() - 1;
        self.steps[step].calls += 1;
        self.calls.push(Call::Running);
        let tool = part["name"].as_str().unwrap_or_default();
        self.doing = doing(tool, &part["input"]);
        if let Some(what) = action(tool, &part["input"]) {
            self.did(at, what);
        }
        self.tools.entry(tool.to_owned()).or_default().calls += 1;
        if study::edits(tool, part["input"]["command"].as_str().unwrap_or_default()) {
            let request = self.asked.len().saturating_sub(1);
            if *self.reading.get_or_insert(request) == request {
                let edited = study::edited(tool, &part["input"], cwd);
                self.first_edit = Some(self.first_edit.map_or(edited, |first| first.and(edited)));
            }
        }
        let what = match part["input"]["command"].as_str() {
            // Без описания в сводке видна сама команда: по словам «выполняет команду» её не узнать.
            Some(command) if self.doing == words::RUNS_COMMAND => short(command),
            _ => self.doing.clone(),
        };
        let purpose = if self.asked.last().is_some_and(|id| self.returned.contains(id)) {
            Purpose::Returns
        } else {
            study::purpose(tool, part["input"]["command"].as_str().unwrap_or_default())
        };
        let exact = ["command", "file_path", "notebook_path", "path"].iter().find_map(|k| part["input"][k].as_str());
        let exact = exact.unwrap_or_default().to_owned();
        let open = Open { at, call: self.calls.len() - 1, step, tool: tool.to_owned(), what, exact, purpose };
        self.open.insert(part["id"].as_str().unwrap_or_default().to_owned(), open);
    }

    /// Чтения и правки одного файла подряд — одно действие.
    fn did(&mut self, at: Timestamp, what: Action) {
        match (self.recent.back_mut(), what) {
            (Some(Did { at: last, what: Action::Read(files) }), Action::Read(more)) => {
                files.extend(more.into_iter().filter(|f| !files.contains(f)).collect::<Vec<_>>());
                *last = at;
            }
            (Some(Did { at: last, what: Action::Edited(file) }), Action::Edited(next)) if *file == next => *last = at,
            (_, what) => {
                if self.recent.len() == RECENT {
                    self.recent.pop_front();
                }
                self.recent.push_back(Did { at, what });
            }
        }
    }

    /// Последние действия, новые впереди.
    pub fn recent(&self) -> impl Iterator<Item = &Did> {
        self.recent.iter().rev()
    }

    /// Тот же файл или тот же кусок, прочитанный снова: за него платят второй раз.
    fn reads(&mut self, part: &Value, cwd: &str) {
        let (tool, input) = (part["name"].as_str().unwrap_or_default(), &part["input"]);
        let command = input["command"].as_str().unwrap_or_default();
        if study::purpose(tool, command) != Purpose::Read {
            return;
        }
        let relative = |path: &str| {
            let path = path.strip_prefix(cwd).filter(|p| !cwd.is_empty() && p.starts_with('/')).unwrap_or(path);
            path.trim_start_matches('/').to_owned()
        };
        // Узнаём по всей команде, а на доску идут только пути: в команде может быть ключ.
        let (key, what) = if tool == "Read" {
            let range: String = ["offset", "limit", "pages"]
                .iter()
                .filter(|k| !input[**k].is_null())
                .map(|k| format!(" {k}={}", input[*k]))
                .collect();
            let what = relative(input["file_path"].as_str().unwrap_or_default()) + &range;
            (what.clone(), what)
        } else {
            let files: Vec<String> = study::paths(command, cwd).into_iter().map(relative).collect();
            (command.to_owned(), if files.is_empty() { short(command) } else { files.join(" ") })
        };
        if !self.seen.insert(key) {
            *self.rereads.entry(what).or_default() += 1;
        }
    }

    fn end(&mut self, at: Timestamp, part: &Value) {
        let Some(open) = self.open.remove(part["tool_use_id"].as_str().unwrap_or_default()) else { return };
        let failed = part["is_error"] == true;
        self.calls[open.call] = if failed { Call::Failed } else { Call::Ok };
        self.steps[open.step].failed += u32::from(failed);
        self.steps[open.step].until = at;
        self.tools.entry(open.tool).or_default().failed += u32::from(failed);
        let chars = match &part["content"] {
            Value::String(text) => text.chars().count(),
            parts => parts
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| p["text"].as_str())
                .map(|t| t.chars().count())
                .sum(),
        };
        *self.chars.entry(open.purpose).or_default() += chars as u64;
        self.biggest.push(Output { what: open.what, chars, request: self.asked.len() as u32 });
        self.biggest.sort_by_key(|o| std::cmp::Reverse(o.chars));
        self.biggest.truncate(study::BIGGEST);
    }

    fn count(&mut self, id: &str, model: &str, usage: &Value) {
        let n = |key: &str| usage[key].as_u64().unwrap_or_default();
        let s = self.spend.entry(id.to_owned()).or_default();
        // У последней строки ответа выход бывает полнее.
        s.input = s.input.max(n("input_tokens"));
        s.output = s.output.max(n("output_tokens"));
        s.written = s.written.max(n("cache_creation_input_tokens"));
        s.read = s.read.max(n("cache_read_input_tokens"));
        s.hour = s.hour.max(usage["cache_creation"]["ephemeral_1h_input_tokens"].as_u64().unwrap_or_default());
        s.paid = price::paid(model, s);
        s.guessed = price::guess(model, s);
        // Строки одного ответа повторяют расход, а у первой он бывает неполным.
        let advisor = advised(usage);
        let size = |a: &Advisor| (a.calls, a.input + a.output);
        if size(&advisor) >= size(&s.advisor) {
            s.advisor = advisor;
        }
        s.paid.new += s.advisor.micros - s.advisor.answer_micros;
        s.paid.output += s.advisor.answer_micros;
        s.micros = s.paid.new + s.paid.output + s.paid.read;
    }

    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    /// Чем сессия закончила: отчёт и всё, что она сказала после него.
    pub fn report(&self) -> String {
        let last = self.steps.len().saturating_sub(1);
        let from = self.steps.iter().rposition(|s| says_ready(&s.text)).filter(|_| self.ready).unwrap_or(last);
        self.steps[from.min(self.steps.len())..].iter().map(|s| report(&s.text)).collect::<Vec<_>>().join("\n\n")
    }

    pub fn calls(&self) -> &[Call] {
        &self.calls
    }

    pub fn failed(&self) -> u32 {
        self.steps.iter().map(|s| s.failed).sum()
    }

    /// Что агент делает сейчас; пусто — думает или закончил.
    pub fn doing(&self) -> &str {
        if self.open.is_empty() { "" } else { &self.doing }
    }

    /// Последнее, что агент сделал или сказал, одной строкой; команду целиком здесь не показывают:
    /// в ней может быть ключ.
    pub fn latest(&self) -> &str {
        let said = self.steps.last().filter(|s| self.open.is_empty() && s.calls == 0);
        let line = said.and_then(|s| s.text.lines().map(str::trim).find(|l| !l.is_empty() && !says_ready(l)));
        line.unwrap_or(&self.doing)
    }

    pub fn started(&self) -> Option<Timestamp> {
        self.started
    }

    pub fn last(&self) -> Option<Timestamp> {
        self.last
    }

    /// То же, что `pulse`, но с отметкой хука `Stop`: по ней ход закончен и `READY` ищется в ней.
    /// Отметка старше последних слов — о прошлом ходе: тогда, как и без неё, говорит журнал.
    pub fn pulse_after(&self, mark: Option<&Mark>) -> Option<Pulse> {
        let mut pulse = self.pulse()?;
        if let Some((ready, at)) = self.stop(mark) {
            (pulse.ready, pulse.ended, pulse.last) = (ready, true, pulse.last.max(at));
        }
        Some(pulse)
    }

    /// То же для [`Journal::ready`] и [`Journal::ended`]. Только для копии, которую больше не
    /// дочитывают: отметка не запись журнала.
    pub fn stopped(&mut self, mark: Option<&Mark>) {
        if let Some((ready, _)) = self.stop(mark).filter(|_| self.last.is_some()) {
            (self.ready, self.ended) = (ready, true);
        }
    }

    /// Что говорит отметка о конце хода: было ли `READY` и когда он кончен.
    fn stop(&self, mark: Option<&Mark>) -> Option<(bool, Timestamp)> {
        let mark = mark.filter(|m| self.spoke.is_none_or(|spoke| m.at >= spoke))?;
        Some((says_ready(mark.message.trim()) || self.noted, mark.at))
    }

    /// `None` — журнала ещё нет.
    pub fn pulse(&self) -> Option<Pulse> {
        Some(Pulse {
            last: self.last?,
            halt: self.halt.clone(),
            micros: self.spend().micros,
            guessed: self.spend().guessed,
            tokens: self.spend().tokens(),
            context: self.context(),
            ready: self.ready,
            ended: self.ended,
            told: self.told,
            running: self.has_background() || self.has_open(),
        })
    }

    fn context(&self) -> u64 {
        if self.compacted.last().is_some_and(|n| *n as usize == self.asked.len()) {
            return 0;
        }
        self.asked.last().and_then(|id| self.spend.get(id)).map_or(0, |s| s.input + s.written + s.read)
    }

    /// Работу уже сдавали: эта сессия или та, которую она сменила. Дальше — возвраты.
    pub fn handed(&self) -> bool {
        self.handed
    }

    /// Сессия сказала, что работа готова, и больше её ни о чём не просили.
    pub fn ready(&self) -> bool {
        self.ready
    }

    /// Ход закончен по последней записи журнала.
    pub fn ended(&self) -> bool {
        self.ended
    }

    /// Модель последнего ответа.
    pub fn model(&self) -> &str {
        &self.model
    }

    /// Сколько раз сжимали контекст: после каждого он записывается заново.
    pub fn compactions(&self) -> u32 {
        self.compacted.len() as u32
    }

    /// На что ушли запросы.
    pub fn study(&self) -> Study {
        let spend = |id: &String| self.spend.get(id).copied().unwrap_or_default();
        let part = |ids: &mut dyn Iterator<Item = &String>| {
            ids.fold(Part::default(), |p, id| {
                let s = spend(id);
                Part { requests: p.requests + 1, micros: p.micros + s.micros, tokens: p.tokens + s.tokens() }
            })
        };
        let context = |s: &Spend| s.input + s.written + s.read;
        let all: Vec<Spend> = self.asked.iter().map(spend).collect();
        let misses = self.misses();
        let turns = self.turns(&all, &misses);
        let missed = misses.iter().map(|(_, m)| m.written).sum();
        let misses = misses.len() as u32;
        let counts: Vec<usize> = self.asked.iter().filter_map(|id| self.tool_ids.get(id)).map(HashSet::len).collect();
        Study {
            with_calls: counts.len() as u32,
            alone: counts.iter().filter(|n| **n == 1).count() as u32,
            all: part(&mut self.asked.iter()),
            reading: self.reading.map(|n| part(&mut self.asked.iter().take(n))),
            first_edit: self.first_edit,
            after: part(&mut self.asked.iter().filter(|id| self.after.contains(*id))),
            helpers: part(&mut self.spend.keys().filter(|id| !self.asked.contains(id))),
            returned: part(&mut self.asked.iter().filter(|id| self.returned.contains(*id))).tokens,
            misses,
            missed,
            compacted: self.compacted.clone(),
            first: all.first().map(context).unwrap_or_default(),
            peak: all.iter().map(context).max().unwrap_or_default(),
            tools: self.tools.clone(),
            purposes: self.purposes(),
            biggest: self.biggest.clone(),
            rereads: self.rereads.clone(),
            turns,
        }
    }

    fn purposes(&self) -> BTreeMap<Purpose, Spent> {
        let mut all: BTreeMap<Purpose, Spent> = BTreeMap::new();
        for (id, s) in &self.spend {
            let purpose = if self.returned.contains(id) {
                Purpose::Returns
            } else {
                self.purposes.get(id).copied().unwrap_or(Purpose::Other)
            };
            let own = all.entry(purpose).or_default();
            own.requests += 1;
            own.micros += s.micros;
            own.tokens += s.tokens();
        }
        for (purpose, chars) in &self.chars {
            all.entry(*purpose).or_default().chars += chars;
        }
        all
    }

    /// `all` — расход запросов `asked` по порядку.
    fn turns(&self, all: &[Spend], misses: &[(usize, Spend)]) -> Vec<Turn> {
        let start = Began { cause: self.start, from: 0, pause: None, compacted: false };
        let began: Vec<Began> = std::iter::once(start).chain(self.turns.iter().copied()).collect();
        let ends = began.iter().skip(1).map(|b| b.from).chain([all.len()]);
        began
            .iter()
            .zip(ends)
            .map(|(b, to)| {
                let own = &all[b.from..to];
                let mut sum = Spend::default();
                for s in own {
                    sum += *s;
                }
                Turn {
                    cause: b.cause,
                    compacted: b.compacted,
                    pause: b.pause,
                    requests: own.len() as u32,
                    fresh: sum.fresh(),
                    answered: sum.answered(),
                    read: sum.read,
                    peak: own.iter().map(|s| s.input + s.written + s.read).max().unwrap_or_default(),
                    again: misses.iter().find(|(i, _)| *i == b.from && to > b.from).map_or(0, |(_, m)| m.written),
                }
            })
            .collect()
    }

    pub fn spend(&self) -> Spend {
        let mut all = self.spend.values().fold(Spend::default(), |mut all, s| {
            all += *s;
            all
        });
        for (_, again) in self.misses() {
            all.again += again.written;
            all.paid.again += price::paid(&self.model, &again).new;
        }
        all
    }

    /// Запросы, которым кеш не достался: номер в `asked` и что из прочитанного прежде пришлось
    /// записать заново.
    fn misses(&self) -> Vec<(usize, Spend)> {
        let all: Vec<Spend> = self.asked.iter().map(|id| self.spend.get(id).copied().unwrap_or_default()).collect();
        let mut out = Vec::new();
        for (i, pair) in all.windows(2).enumerate() {
            // После сжатия контекст новый, и прежнего в кеше быть не может.
            if pair[1].read < pair[0].read && !self.compacted.contains(&(i as u32 + 1)) {
                let written = (pair[0].read + pair[0].written - pair[1].read).min(pair[1].written);
                out.push((i + 1, Spend { written, hour: written.min(pair[1].hour), ..Spend::default() }));
            }
        }
        out
    }

    /// Во что обойдётся разбудить сессию сейчас: остывший кеш записывается заново весь. `None` —
    /// кеш ещё тёплый. Кеш живёт 5 минут или час с последнего обращения:
    /// <https://platform.claude.com/docs/en/build-with-claude/prompt-caching>.
    pub fn wake(&self, now: Timestamp) -> Option<u64> {
        let s = self.spend.get(self.asked.last()?)?;
        let lives = if s.hour > 0 { SignedDuration::from_hours(1) } else { SignedDuration::from_mins(5) };
        if now.duration_since(self.last?) < lives {
            return None;
        }
        let all = s.input + s.written + s.read + s.output;
        let again = Spend { written: all, hour: if s.hour > 0 { all } else { 0 }, ..Spend::default() };
        Some(price::paid(&self.model, &again).new)
    }
}

/// Вызовы советника в ответе. Верхний `usage` их токенов не содержит: они только в записях
/// `advisor_message` внутри `iterations`, со своей моделью.
fn advised(usage: &Value) -> Advisor {
    let mut all = Advisor::default();
    for i in usage["iterations"].as_array().into_iter().flatten().filter(|i| i["type"] == "advisor_message") {
        let n = |key: &str| i[key].as_u64().unwrap_or_default();
        let s = Spend {
            input: n("input_tokens"),
            output: n("output_tokens"),
            written: n("cache_creation_input_tokens"),
            read: n("cache_read_input_tokens"),
            hour: i["cache_creation"]["ephemeral_1h_input_tokens"].as_u64().unwrap_or_default(),
            ..Spend::default()
        };
        let paid = price::paid(i["model"].as_str().unwrap_or_default(), &s);
        all.calls += 1;
        all.input += s.input + s.written + s.read;
        all.output += s.output;
        all.micros += paid.new + paid.read + paid.output;
        all.answer_micros += paid.output;
    }
    all
}

/// Отказ API из записи журнала: вид — отдельным полем, время сброса лимита — в тексте.
fn halt(r: &Value, at: Timestamp) -> Halt {
    let kind = match r["error"].as_str().unwrap_or_default() {
        "rate_limit" => HaltKind::Limit,
        // Виды — из code.claude.com/docs/en/hooks, 22.12.2026. С этими не пойдёт ни одна задача.
        "authentication_failed"
        | "oauth_org_not_allowed"
        | "account_on_hold"
        | "billing_error"
        | "model_not_found"
        | "cloud_credential_error" => HaltKind::Access,
        // Остальное касается одной сессии: её будят, а после нескольких неудач зовут человека.
        _ => HaltKind::Server,
    };
    let text = r["message"]["content"][0]["text"].as_str().unwrap_or_default();
    let until = text.split_once("resets ").filter(|_| kind == HaltKind::Limit).and_then(|(_, t)| pace::reset(t, at));
    Halt { kind, at, until, said: text.to_owned() }
}

/// Файлы сессии: ушедшая в другую папку продолжает журнал там, субагенты пишут рядом.
fn find(account: &Path, session: &str) -> Vec<PathBuf> {
    let projects = fs::read_dir(account.join("projects")).into_iter().flatten().flatten();
    let mut all = Vec::new();
    for dir in projects.map(|p| p.path()) {
        let main = dir.join(format!("{session}.jsonl"));
        if main.is_file() {
            all.push(main);
        }
        let helpers = fs::read_dir(dir.join(session).join("subagents")).into_iter().flatten().flatten();
        all.extend(helpers.map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "jsonl")));
    }
    all
}

/// Команда для сводки, без перехода в папку: он есть почти у каждой. Сводка хранится дольше журнала,
/// а в команде может быть ключ, поэтому целиком видна только первая команда чтения, у прочих — имя
/// программы.
fn short(command: &str) -> String {
    let line = command.lines().next().unwrap_or_default();
    let line = line.strip_prefix("cd ").and_then(|l| l.split_once("&& ")).map_or(line, |(_, rest)| rest);
    let first = line.split([';', '|', '&']).next().unwrap_or_default().trim();
    let assigned = |w: &&str| w.split_once('=').is_some_and(|(name, _)| !name.contains('/'));
    let program = first.split_whitespace().find(|w| !assigned(w)).unwrap_or_default();
    if first.starts_with(program) && READERS.contains(&program) {
        first.chars().take(COMMAND).collect()
    } else {
        program.rsplit('/').next().unwrap_or_default().to_owned()
    }
}

/// Вызов словами: описание команды, файл или имя инструмента.
/// `None` — о вызове нечего сказать человеку: имя инструмента ему ничего не говорит.
fn action(tool: &str, input: &Value) -> Option<Action> {
    let word = |key: &str| input[key].as_str().map(str::trim).filter(|s| !s.is_empty());
    let path = word("file_path").or_else(|| word("notebook_path"));
    let file = path.and_then(|p| Path::new(p).file_name()?.to_str()).map(str::to_owned);
    match tool {
        "Read" => file.map(|f| Action::Read(vec![f])),
        "Write" => {
            let lines = input["content"].as_str().unwrap_or_default().lines().count();
            file.map(|file| Action::Wrote { file, lines })
        }
        "Edit" | "MultiEdit" | "NotebookEdit" => file.map(Action::Edited),
        "Grep" | "Glob" => word("pattern").map(|p| Action::Searched(p.to_owned())),
        _ => match word("description") {
            Some(said) => Some(Action::Ran(said.to_owned())),
            None => word("command").map(|_| Action::Command),
        },
    }
}

fn doing(tool: &str, input: &Value) -> String {
    let word = |key: &str| input[key].as_str().map(str::trim).filter(|s| !s.is_empty());
    let file = word("file_path").and_then(|p| Path::new(p).file_name()?.to_str());
    match (word("description"), file) {
        (Some(d), _) => d.to_owned(),
        (_, Some(f)) => format!("{tool} {f}"),
        _ => match word("pattern") {
            Some(p) => format!("{tool} {p}"),
            // Имя инструмента ничего не говорит, а в тексте команды может быть ключ.
            None if word("command").is_some() => words::RUNS_COMMAND.to_owned(),
            None => tool.to_owned(),
        },
    }
}
