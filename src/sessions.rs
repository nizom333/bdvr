//! Все сессии Claude Code проекта и задачи «в работе» без сессии — для `bdvr status --sessions`.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use jiff::{SignedDuration, Timestamp};
use serde::Serialize;

use crate::claude::{Agent, Claude};
use crate::driver;
use crate::engine::{Queue, State};
use crate::journal::Journal;
use crate::model::{Issue, Status};
use crate::shelf;
use crate::{stop, work};

/// Сколько занятая сессия не пишет в журнал, прежде чем сказать «молчит»: как `silent` у bdv
/// (`bdv status --help`).
pub const SILENT: SignedDuration = SignedDuration::from_mins(5);

/// Сессии закрытых задач с доски, которые никто не держит: ни процесса, ни работы. `true` — сессия ещё
/// числится фоновой и ждёт `claude rm`. `listed` — все сессии, вместе с открытыми человеком.
pub fn unneeded<'a>(
    listed: &[Agent],
    board: &'a HashMap<String, String>,
    closed: &HashSet<String>,
) -> Vec<(&'a str, bool)> {
    let own = |a: &Agent, session: &str| a.id == session || shelf::names(session, &a.session_id);
    let held = |session: &str| listed.iter().any(|a| own(a, session) && (a.pid.is_some() || a.state == "working"));
    let background = |session: &str| listed.iter().any(|a| a.kind == "background" && a.id == session);
    let ended = board.iter().filter(|(session, issue)| closed.contains(*issue) && !held(session));
    let mut all: Vec<_> = ended.map(|(session, _)| (session.as_str(), background(session))).collect();
    all.sort_unstable();
    all
}

/// Сессии из `own`, что закончили ход: их останавливают, даже если процесс ещё жив. Работающую и ту, что
/// человек продолжил в своём терминале, не трогают. `handed` — сдала ли работу сессия, показанная занятой.
pub fn ended<'a>(listed: &'a [Agent], own: &HashSet<&str>, mut handed: impl FnMut(&str) -> bool) -> Vec<&'a str> {
    let resumed =
        |id: &str| listed.iter().any(|a| a.kind != "background" && a.pid.is_some() && shelf::names(id, &a.session_id));
    let ours = listed.iter().filter(|a| a.kind == "background" && own.contains(a.id.as_str()) && !resumed(&a.id));
    ours.filter(|a| driver::over(Some(a.state()), || handed(&a.id))).map(|a| a.id.as_str()).collect()
}

/// Порядок вариантов — порядок в списке: ждущие человека первыми.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Doing {
    WaitsForUser,
    Silent,
    Working,
    WaitsForCommand,
    Done,
}

#[derive(Debug, Serialize)]
pub struct Row {
    pub id: String,
    pub issue: Option<String>,
    pub state: Doing,
    pub name: String,
}

/// Список не прочитался — `sessions` и `without_session` пусты не списком, а `null`.
#[derive(Debug, Serialize)]
pub struct Overview {
    pub sessions: Option<Vec<Row>>,
    pub without_session: Option<Vec<String>>,
    pub error: Option<String>,
}

/// Что известно очереди и доске проекта.
pub struct Known<'a> {
    pub issues: &'a [Issue],
    pub queue: Option<&'a Queue>,
    /// Задачи сессий, которые запускала очередь: имя сессии человек мог и сменить.
    pub started: HashMap<String, String>,
    /// Папка доски с отметками о конце хода.
    pub marks: &'a Path,
}

/// `claude` — с основной папкой проекта. `asked` — задача ждёт ответа на вопрос в комментарии.
pub fn overview(claude: &Claude, known: &Known, now: Timestamp, mut asked: impl FnMut(&str) -> bool) -> Overview {
    let all = match claude.all_agents() {
        Ok(all) => all,
        Err(e) => return Overview { sessions: None, without_session: None, error: Some(format!("{e:#}")) },
    };
    let root = canonical(&claude.project);
    // Рабочая копия задачи — тоже проект, даже если лежит не внутри его папки.
    let ours = |cwd: &Path| {
        let cwd = canonical(cwd);
        cwd.starts_with(&root) || canonical(&work::main_tree(&cwd)) == root
    };
    let mut rows = Vec::new();
    let mut alive = Vec::new();
    for a in all.iter().filter(|a| !a.cwd.as_os_str().is_empty() && ours(&a.cwd)) {
        // У сессии, открытой в терминале, короткого ID нет.
        let id = if a.id.is_empty() { a.session_id.chars().take(8).collect() } else { a.id.clone() };
        let issue = issue_of(a, &id, known);
        let state = doing(claude, a, &id, issue.as_deref(), known, now, &mut asked);
        // Закрытая сессия без процесса задачу уже не ведёт, а открытый диалог ещё ждёт ответа.
        if a.pid.is_some() || state != Doing::Done {
            alive.extend(issue.clone());
        }
        rows.push(Row { id, issue, state, name: a.name.clone() });
    }
    rows.sort_by_key(|r| r.state);
    let without = known.issues.iter().filter(|is| is.status == Status::InProgress && !alive.contains(&is.id));
    Overview { sessions: Some(rows), without_session: Some(without.map(|is| is.id.clone()).collect()), error: None }
}

fn canonical(dir: &Path) -> std::path::PathBuf {
    dir.canonicalize().unwrap_or_else(|_| dir.to_owned())
}

fn issue_of(a: &Agent, id: &str, known: &Known) -> Option<String> {
    let queued = known.queue.and_then(|q| {
        let jobs = q.jobs.iter().map(|j| (&j.issue, &j.session));
        let mut all = jobs.chain(q.parked.iter().map(|p| (&p.issue, &p.session)));
        all.find(|(_, s)| s.as_deref() == Some(id)).map(|(issue, _)| issue.clone())
    });
    let named = || known.issues.iter().find(|is| is.id == a.issue());
    // После `bd rename` в имени прежний ID: узнаём по заголовку, если он такой один.
    let titled = || {
        let mut same = known.issues.iter().filter(|is| !is.closed() && a.titled(is));
        same.next().filter(|_| same.next().is_none())
    };
    queued.or_else(|| known.started.get(id).cloned()).or_else(|| named().or_else(titled).map(|is| is.id.clone()))
}

fn doing(
    claude: &Claude,
    a: &Agent,
    id: &str,
    issue: Option<&str>,
    known: &Known,
    now: Timestamp,
    asked: &mut impl FnMut(&str) -> bool,
) -> Doing {
    let parked =
        known.queue.is_some_and(|q| q.parked.iter().any(|p| p.session.as_deref() == Some(id) && !p.why.returns()));
    if parked || !a.waiting_for.is_empty() {
        return Doing::WaitsForUser;
    }
    let full = if a.session_id.is_empty() { claude.full_id(id) } else { Some(a.session_id.clone()) };
    let mut journal = Journal::default();
    let pulse = full.and_then(|full| {
        journal.read(&claude.of(id).account_dir(), &full);
        journal.pulse_after(stop::read(known.marks, &full).as_ref())
    });
    let ended = pulse.as_ref().is_some_and(|p| p.ended);
    // Свои команды сессии умирают вместе с её процессом.
    if a.pid.is_some() && ended && journal.has_background() {
        return Doing::WaitsForCommand;
    }
    // Ход закончен по журналу, а в списке сессия простаивает «в работе».
    if a.state() == State::Working && !(ended && a.status != "busy") {
        let quiet = journal.active().is_some_and(|at| now.duration_since(at) >= SILENT);
        return if quiet { Doing::Silent } else { Doing::Working };
    }
    let open = issue.filter(|id| known.issues.iter().any(|is| is.id == *id && !is.closed()));
    if open.is_some_and(asked) { Doing::WaitsForUser } else { Doing::Done }
}
