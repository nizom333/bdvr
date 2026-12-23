//! Список задач по спекам: всегда два уровня, порядок `bdvr next`, ожидание словами. Чистая функция от леса и
//! очереди: экран только рисует её строки.

use std::collections::{HashMap, HashSet};

use crate::claude::Agent;
use crate::engine::{Pause, Queue, State};
use crate::forest::{Forest, Hold, Target};
use crate::model::{HUMAN_LABEL, Issue, Status};
use crate::words;

/// Сколько незаконченных задач спеки видно сразу: число из критериев bdvr-0bv.1.
const NEAREST: usize = 5;

/// Что человек раскрыл и свернул сам. Спеки — по ID, пустой — «Без спеки».
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Fold {
    /// Где спека не названа, решает сам список.
    pub specs: HashMap<String, bool>,
    /// Раскрытые «сделано».
    pub done: HashSet<String>,
    /// Раскрытые «ещё».
    pub more: HashSet<String>,
}

/// Что с задачей, коротко: по этому считают и красят, подробности — в словах.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// Нужен человек.
    Yours,
    Works,
    Ready,
    Waits,
    Done,
}

impl Mark {
    /// Такую задачу не прячет ни одна свёртка.
    fn pinned(self) -> bool {
        matches!(self, Self::Yours | Self::Works)
    }
}

/// Строка списка; `spec` — ID спеки, под которой она стоит.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    /// Счёт — без задач в работе и ждущих человека: их видно и в свёрнутой.
    Spec {
        id: String,
        title: String,
        open: bool,
        ready: usize,
        waiting: usize,
        closed: usize,
    },
    Task {
        spec: String,
        id: String,
        title: String,
        mark: Mark,
        words: String,
    },
    Done {
        spec: String,
        count: usize,
        open: bool,
    },
    More {
        spec: String,
        count: usize,
        open: bool,
    },
}

struct Task<'a> {
    is: &'a Issue,
    mark: Mark,
    words: String,
}

pub fn rows(forest: &Forest, queue: Option<&Queue>, agents: &[Agent], fold: &Fold) -> Vec<Row> {
    let mut specs = specs(forest, queue, agents);
    // Без спеки — последними.
    specs.sort_by_key(|(id, _)| id.is_empty());
    let busy = |tasks: &[Task]| tasks.iter().any(|t| t.mark.pinned());
    let first = if specs.iter().any(|(_, tasks)| busy(tasks)) {
        None
    } else {
        specs.iter().find(|(_, tasks)| tasks.iter().any(|t| t.mark == Mark::Ready)).map(|(id, _)| *id)
    };
    let mut out = Vec::new();
    for (spec, tasks) in specs {
        let open = fold.specs.get(spec).copied().unwrap_or_else(|| busy(&tasks) || first == Some(spec));
        put(&mut out, forest, fold, spec, open, tasks);
    }
    out
}

/// Спеки по порядку ID и их задачи по порядку выполнения.
fn specs<'a>(forest: &'a Forest, queue: Option<&Queue>, agents: &[Agent]) -> Vec<(&'a str, Vec<Task<'a>>)> {
    // Порядок `bdvr next`; отложенных в наборе нет, они встают после него.
    let order = forest.set(&Target::Project).unwrap_or_default().0;
    let place: HashMap<&str, usize> = order.iter().enumerate().map(|(i, r)| (r.id.as_str(), i)).collect();
    let mut all = forest.listed();
    all.sort_by_key(|id| place.get(id).copied().unwrap_or(usize::MAX));

    let mut inside: HashMap<&str, Vec<Task>> = HashMap::new();
    for id in all {
        let Some(is) = forest.get(id) else { continue };
        let led = queue.is_some_and(|q| q.job(id).is_some() || q.parked(id).is_some());
        // Задачу с подзадачами очередь сама не берёт, но начатую прятать нельзя.
        if !forest.is_task(id) && (is.closed() || !(led || is.status == Status::InProgress)) {
            continue;
        }
        let (mark, words) = state(forest, queue, agents, is);
        inside.entry(forest.spec(id).unwrap_or_default()).or_default().push(Task { is, mark, words });
    }
    let mut ids: Vec<&str> = forest.roots_and_epics();
    ids.retain(|id| forest.spec(id) == Some(id));
    ids.push("");
    ids.into_iter()
        .filter_map(|id| {
            let tasks = inside.remove(id).unwrap_or_default();
            let unfinished = tasks.iter().any(|t| t.mark != Mark::Done);
            // Сделанная, но не закрытая спека ещё на виду.
            let shown = unfinished || !tasks.is_empty() && forest.get(id).is_some_and(|x| !x.closed());
            shown.then_some((id, tasks))
        })
        .collect()
}

fn put(out: &mut Vec<Row>, forest: &Forest, fold: &Fold, spec: &str, open: bool, tasks: Vec<Task>) {
    let count = |mark| tasks.iter().filter(|t| t.mark == mark).count();
    let closed = count(Mark::Done);
    let title = forest.get(spec).map_or(words::NO_SPEC, |x| &x.title).to_owned();
    let (ready, waiting) = (count(Mark::Ready), count(Mark::Waits));
    out.push(Row::Spec { id: spec.to_owned(), title, open, ready, waiting, closed });

    let row = |t: Task| Row::Task {
        spec: spec.to_owned(),
        id: t.is.id.clone(),
        title: t.is.title.clone(),
        mark: t.mark,
        words: t.words,
    };
    let (done, left): (Vec<_>, Vec<_>) = tasks.into_iter().partition(|t| t.mark == Mark::Done);
    if !open {
        out.extend(left.into_iter().filter(|t| t.mark.pinned()).map(row));
        return;
    }
    if closed > 0 {
        let open = fold.done.contains(spec);
        out.push(Row::Done { spec: spec.to_owned(), count: closed, open });
        if open {
            out.extend(done.into_iter().map(row));
        }
    }
    let all = fold.more.contains(spec);
    let mut hidden = 0;
    for (i, t) in left.into_iter().enumerate() {
        let far = i >= NEAREST && !t.mark.pinned();
        hidden += usize::from(far);
        if all || !far {
            out.push(row(t));
        }
    }
    if hidden > 0 {
        out.push(Row::More { spec: spec.to_owned(), count: hidden, open: all });
    }
}

/// Что с задачей сейчас: сначала то, что знает о ней очередь, потом то, что видно по bd.
fn state(forest: &Forest, queue: Option<&Queue>, agents: &[Agent], is: &Issue) -> (Mark, String) {
    let say = |mark, words: &str| (mark, words.to_owned());
    if is.closed() {
        return say(Mark::Done, words::DONE);
    }
    if let Some(p) = queue.and_then(|q| q.parked(&is.id)) {
        let mark = if p.why.returns() { Mark::Works } else { Mark::Yours };
        return (mark, words::parked_task(&p.why));
    }
    if let Some((q, job)) = queue.and_then(|q| Some((q, q.job(&is.id)?))) {
        let agent = job.session.as_ref().and_then(|s| agents.iter().find(|a| &a.id == s));
        return match agent.map(Agent::state) {
            Some(State::Waiting) => say(Mark::Yours, words::ASKS_PERMISSION),
            _ if job.stopped && q.pause == Some(Pause::Stopped) => say(Mark::Yours, words::HALTED_BY_YOU),
            Some(State::Working) => say(Mark::Works, words::AGENT_WORKS),
            Some(_) => say(Mark::Works, words::TURN_OVER),
            None => say(Mark::Works, words::SESSION_STARTS),
        };
    }
    let human = is.labels.iter().any(|l| l == HUMAN_LABEL);
    if is.status == Status::InProgress {
        return if human { say(Mark::Yours, words::YOU_DO_IT) } else { say(Mark::Works, words::WORKS_ELSEWHERE) };
    }
    if queue.is_some_and(|q| q.dropped.contains(&is.id)) {
        return say(Mark::Waits, words::DROPPED);
    }
    match forest.hold(&is.id) {
        None => say(Mark::Ready, words::CAN_START),
        Some(Hold::Human) => say(Mark::Yours, words::DO_IT),
        Some(Hold::Waits(_) | Hold::ParentWaits(..)) => {
            let all = forest.waits_for(&is.id);
            let first = all.first().copied().unwrap_or_default();
            let title = forest.get(first).map_or(first, |x| &x.title);
            (Mark::Waits, words::waits_for(title, all.len().saturating_sub(1)))
        }
        Some(Hold::Deferred(Some(top))) => {
            let title = forest.get(&top).map_or(top.as_str(), |x| &x.title);
            (Mark::Waits, words::deferred_with(title))
        }
        Some(Hold::Status) => say(Mark::Waits, words::NOT_OPEN),
        Some(hold) => (Mark::Waits, words::hold(&hold)),
    }
}
