//! Журнал сессии Claude Code: что агент делает и чего это стоит.
//!
//! Формат журнала внутренний и может поменяться с любым обновлением, поэтому о нём знает
//! только этот файл, а непонятная запись — не ошибка: её просто нет на экране. Решений по
//! журналу очередь не принимает, кроме одного: отказ API виден только здесь (`Halt`).

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::ops::AddAssign;
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{pace, price};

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
}

impl AddAssign for Spend {
    fn add_assign(&mut self, o: Self) {
        self.input += o.input;
        self.output += o.output;
        self.written += o.written;
        self.hour += o.hour;
        self.read += o.read;
        self.micros += o.micros;
    }
}

/// Отказ API, на котором оборвался ход.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Halt {
    pub kind: HaltKind,
    pub at: Timestamp,
    /// Лимит: когда сбросится, если сказано.
    pub until: Option<Timestamp>,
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
    /// Сессия сказала, что работа готова.
    pub ready: bool,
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

/// Вызов инструмента: для полоски на карточке.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Call {
    Running,
    Ok,
    Failed,
}

/// Журнал одной сессии; дочитывается с того места, где остановились.
#[derive(Debug, Clone, Default)]
pub struct Journal {
    files: HashMap<PathBuf, u64>,
    /// Ответ модели записан несколькими строками с одним расходом: считается раз, по id.
    spend: HashMap<String, Spend>,
    steps: Vec<Step>,
    calls: Vec<Call>,
    /// Незаконченные вызовы: id → место в `calls` и шаг.
    open: HashMap<String, (usize, usize)>,
    /// Последнее начатое действие.
    doing: String,
    started: Option<Timestamp>,
    last: Option<Timestamp>,
    compactions: u32,
    model: String,
    halt: Option<Halt>,
    /// Последние слова сессии — отчёт с `READY`.
    ready: bool,
}

/// Последняя строка отчёта, которой сессия объявляет работу готовой. Без неё замолчавшая на
/// полпути сессия выглядела бы закончившей.
pub const READY: &str = "READY";

fn says_ready(text: &str) -> bool {
    text.lines().next_back().is_some_and(|l| l.trim_matches(|c: char| !c.is_alphanumeric()) == READY)
}

/// Отчёт без служебной строки.
pub fn report(text: &str) -> &str {
    if says_ready(text) { text.rsplit_once('\n').map_or("", |(report, _)| report.trim_end()) } else { text }
}

impl Journal {
    /// Дочитывает журнал сессии `session` (полный id) аккаунта `account`.
    pub fn read(&mut self, account: &Path, session: &str) {
        let known: HashSet<PathBuf> = self.files.keys().cloned().collect();
        for path in find(account, session) {
            if !known.contains(&path) {
                self.files.insert(path, 0);
            }
        }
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
        if let Some(usage) = message.get("usage") {
            let id = message["id"].as_str().or(r["uuid"].as_str()).unwrap_or_default();
            self.count(id, message["model"].as_str().unwrap_or_default(), usage);
        }
        if helper || r["isSidechain"] == true {
            return;
        }
        if r["subtype"] == "compact_boundary" {
            self.compactions += 1;
        }
        // «<synthetic>» — слова самой программы, а не модели.
        if let Some(model) = message["model"].as_str().filter(|m| !m.starts_with('<')) {
            model.clone_into(&mut self.model);
        }
        let Some(at) = r["timestamp"].as_str().and_then(|t| t.parse().ok()) else { return };
        self.started.get_or_insert(at);
        self.last = Some(at);
        // Любые следующие слова человека или модели значат, что ход пошёл дальше.
        if r["type"] == "user" || r["type"] == "assistant" {
            self.halt = (r["isApiErrorMessage"] == true).then(|| halt(r, at));
        }
        // Новое сообщение сессии: прежнее «готово» было о прежней работе.
        self.ready &= !(r["type"] == "user" && message["content"].is_string());
        for part in message["content"].as_array().into_iter().flatten() {
            match part["type"].as_str() {
                Some("text") if r["type"] == "user" => self.ready = false,
                Some("text") if r["type"] == "assistant" => {
                    let text = part["text"].as_str().unwrap_or_default().trim();
                    if !text.is_empty() {
                        self.ready = says_ready(text);
                        self.steps.push(Step { at, until: at, text: text.to_owned(), calls: 0, failed: 0 });
                    }
                }
                Some("tool_use") => self.begin(at, part),
                Some("tool_result") => self.end(at, part),
                _ => {}
            }
        }
    }

    fn begin(&mut self, at: Timestamp, part: &Value) {
        self.ready = false;
        if self.steps.is_empty() {
            self.steps.push(Step { at, until: at, text: String::new(), calls: 0, failed: 0 });
        }
        let step = self.steps.len() - 1;
        self.steps[step].calls += 1;
        self.calls.push(Call::Running);
        self.open.insert(part["id"].as_str().unwrap_or_default().to_owned(), (self.calls.len() - 1, step));
        self.doing = doing(part["name"].as_str().unwrap_or_default(), &part["input"]);
    }

    fn end(&mut self, at: Timestamp, part: &Value) {
        let Some((call, step)) = self.open.remove(part["tool_use_id"].as_str().unwrap_or_default()) else { return };
        let failed = part["is_error"] == true;
        self.calls[call] = if failed { Call::Failed } else { Call::Ok };
        self.steps[step].failed += u32::from(failed);
        self.steps[step].until = at;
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
        s.micros = price::micros(model, s);
    }

    pub fn steps(&self) -> &[Step] {
        &self.steps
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

    pub fn started(&self) -> Option<Timestamp> {
        self.started
    }

    pub fn last(&self) -> Option<Timestamp> {
        self.last
    }

    /// `None` — журнала ещё нет.
    pub fn pulse(&self) -> Option<Pulse> {
        Some(Pulse { last: self.last?, halt: self.halt.clone(), micros: self.spend().micros, ready: self.ready })
    }

    /// Модель последнего ответа.
    pub fn model(&self) -> &str {
        &self.model
    }

    /// Сколько раз сжимали контекст: после каждого он записывается заново.
    pub fn compactions(&self) -> u32 {
        self.compactions
    }

    pub fn spend(&self) -> Spend {
        self.spend.values().fold(Spend::default(), |mut all, s| {
            all += *s;
            all
        })
    }
}

/// Отказ API из записи журнала: вид — отдельным полем, время сброса лимита — в тексте.
fn halt(r: &Value, at: Timestamp) -> Halt {
    let kind = match r["error"].as_str().unwrap_or_default() {
        "rate_limit" => HaltKind::Limit,
        "server_error" | "unknown" | "" => HaltKind::Server,
        _ => HaltKind::Access,
    };
    let text = r["message"]["content"][0]["text"].as_str().unwrap_or_default();
    let until = text.split_once("resets ").filter(|_| kind == HaltKind::Limit).and_then(|(_, t)| pace::reset(t, at));
    Halt { kind, at, until }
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

/// Вызов словами: описание команды, файл или имя инструмента.
fn doing(tool: &str, input: &Value) -> String {
    let word = |key: &str| input[key].as_str().map(str::trim).filter(|s| !s.is_empty());
    let file = word("file_path").and_then(|p| Path::new(p).file_name()?.to_str());
    match (word("description"), file) {
        (Some(d), _) => d.to_owned(),
        (_, Some(f)) => format!("{tool} {f}"),
        _ => word("pattern").map_or_else(|| tool.to_owned(), |p| format!("{tool} {p}")),
    }
}
