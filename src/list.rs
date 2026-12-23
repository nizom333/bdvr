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

/// Как смотреть на список: что человек раскрыл и свернул сам и что отобрал. Спеки — по ID, пустой —
/// «Без спеки»; в виде по группам вместо спек строки `group:<имя>`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Fold {
    /// Где спека не названа, решает сам список.
    pub specs: HashMap<String, bool>,
    /// Раскрытые «сделано».
    pub done: HashSet<String>,
    /// Раскрытые «ещё».
    pub more: HashSet<String>,
    /// Показывать закрытые: «сделано» раскрыто, а целиком закрытые спеки видны. «Сделано» из `done`
    /// тогда, наоборот, свёрнуто.
    pub closed: bool,
    /// Только те, что очередь возьмёт сейчас.
    pub ready: bool,
    /// Часть ID или заголовка задачи или спеки, без учёта регистра.
    pub find: String,
    /// По группам вместо спек.
    pub groups: bool,
    /// Выбранная задача: свёртка её не прячет, и сделанная не уходит из-под курсора.
    pub keep: Option<String>,
}

impl Fold {
    /// С отбором видно всё найденное: раскрывать руками было бы нечего.
    fn filtering(&self) -> bool {
        self.ready || !self.find.is_empty()
    }
}

/// ID строки группы: префикс метки, поэтому с ID задачи его не спутать.
const GROUP_ROW: &str = "group:";

/// Имя группы, если это ID строки группы; пустое — «без группы».
pub fn group_of(id: &str) -> Option<&str> {
    id.strip_prefix(GROUP_ROW)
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

impl Row {
    /// Чем строка отличается от других: свой ID и спека, под которой она стоит.
    pub fn key(&self) -> (&str, &str) {
        match self {
            Self::Spec { id, .. } => (id, id),
            Self::Task { spec, id, .. } => (id, spec),
            Self::Done { spec, .. } => ("done:", spec),
            Self::More { spec, .. } => ("more:", spec),
        }
    }
}

#[derive(Clone)]
struct Task<'a> {
    is: &'a Issue,
    mark: Mark,
    words: String,
}

/// Спека или группа со своими задачами.
struct Bunch<'a> {
    id: String,
    title: String,
    /// Её саму видно и без незаконченных задач: открытая спека и закрытая, когда просят закрытые.
    standing: bool,
    tasks: Vec<Task<'a>>,
}

pub fn rows(forest: &Forest, queue: Option<&Queue>, agents: &[Agent], view: &Fold) -> Vec<Row> {
    let tasks = tasks(forest, queue, agents);
    let mut bunches = if view.groups { by_group(forest, tasks) } else { by_spec(forest, tasks, view) };
    let find = view.find.to_lowercase();
    let found = |id: &str, title: &str| id.to_lowercase().contains(&find) || title.to_lowercase().contains(&find);
    let kept = |t: &Task| view.keep.as_ref() == Some(&t.is.id);
    for b in &mut bunches {
        // Найденная по названию спека показывает все свои задачи.
        let whole = !view.groups && !b.id.is_empty() && found(&b.id, &b.title);
        if view.filtering() {
            b.tasks.retain(|t| {
                (whole || find.is_empty() || found(&t.is.id, &t.is.title))
                    && (view.closed || !t.is.closed())
                    && (!view.ready || forest.hold(&t.is.id).is_none())
            });
        }
    }
    bunches.retain(|b| {
        let unfinished = b.tasks.iter().any(|t| t.mark != Mark::Done || kept(t));
        let any = !b.tasks.is_empty();
        unfinished || any && (b.standing || view.closed || view.filtering())
    });
    let busy = |tasks: &[Task]| tasks.iter().any(|t| t.mark.pinned());
    let first = if bunches.iter().any(|b| busy(&b.tasks)) {
        None
    } else {
        bunches.iter().find(|b| b.tasks.iter().any(|t| t.mark == Mark::Ready)).map(|b| b.id.clone())
    };
    let mut out = Vec::new();
    for b in bunches {
        let open = view.filtering()
            || view.specs.get(&b.id).copied().unwrap_or_else(|| busy(&b.tasks) || first.as_ref() == Some(&b.id));
        put(&mut out, view, open, b);
    }
    out
}

/// Задача, которой нужен человек.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Yours {
    pub id: String,
    pub title: String,
    pub words: String,
}

/// Все такие задачи, в порядке списка: свёртка и отбор на них не влияют.
pub fn yours(forest: &Forest, queue: Option<&Queue>, agents: &[Agent]) -> Vec<Yours> {
    let bunches = by_spec(forest, tasks(forest, queue, agents), &Fold::default());
    let all = bunches.into_iter().flat_map(|b| b.tasks).filter(|t| t.mark == Mark::Yours);
    all.map(|t| Yours { id: t.is.id.clone(), title: t.is.title.clone(), words: t.words }).collect()
}

/// Всё, что стоит в списке, по порядку выполнения.
fn tasks<'a>(forest: &'a Forest, queue: Option<&Queue>, agents: &[Agent]) -> Vec<Task<'a>> {
    // Порядок `bdvr next`; отложенных в наборе нет, они встают после него.
    let order = forest.set(&Target::Project).unwrap_or_default().0;
    let place: HashMap<&str, usize> = order.iter().enumerate().map(|(i, r)| (r.id.as_str(), i)).collect();
    let mut all = forest.listed();
    all.sort_by_key(|id| place.get(id).copied().unwrap_or(usize::MAX));

    let mut out = Vec::new();
    for id in all {
        let Some(is) = forest.get(id) else { continue };
        let led = queue.is_some_and(|q| q.job(id).is_some() || q.parked(id).is_some());
        // Задачу с подзадачами очередь сама не берёт, но начатую прятать нельзя.
        if !forest.is_task(id) && (is.closed() || !(led || is.status == Status::InProgress)) {
            continue;
        }
        let (mark, words) = state(forest, queue, agents, is);
        out.push(Task { is, mark, words });
    }
    out
}

/// Спеки по порядку ID, «Без спеки» — последними.
fn by_spec<'a>(forest: &'a Forest, tasks: Vec<Task<'a>>, view: &Fold) -> Vec<Bunch<'a>> {
    let mut inside: HashMap<&str, Vec<Task>> = HashMap::new();
    for t in tasks {
        inside.entry(forest.spec(&t.is.id).unwrap_or_default()).or_default().push(t);
    }
    let mut ids: Vec<&str> = forest.roots_and_epics();
    ids.retain(|id| forest.spec(id) == Some(id));
    ids.push("");
    ids.into_iter()
        .filter_map(|id| {
            let tasks = inside.remove(id)?;
            let spec = forest.get(id);
            let title = spec.map_or(words::NO_SPEC, |x| &x.title).to_owned();
            // Сделанная, но не закрытая спека ещё на виду.
            let standing = spec.is_some_and(|x| !x.closed() || view.closed);
            Some(Bunch { id: id.to_owned(), title, standing, tasks })
        })
        .collect()
}

/// Группы по именам, «Без группы» — последней; задача с двумя метками стоит под обеими.
fn by_group<'a>(forest: &'a Forest, tasks: Vec<Task<'a>>) -> Vec<Bunch<'a>> {
    let bunch = |(name, ids): (&str, Vec<&str>)| {
        let inside: HashSet<&str> = ids.into_iter().collect();
        let title = if name.is_empty() { words::NO_GROUP } else { name };
        let tasks = tasks.iter().filter(|t| inside.contains(t.is.id.as_str())).cloned().collect();
        Bunch { id: format!("{GROUP_ROW}{name}"), title: title.to_owned(), standing: false, tasks }
    };
    forest.groups().into_iter().map(bunch).collect()
}

fn put(out: &mut Vec<Row>, view: &Fold, open: bool, bunch: Bunch) {
    let Bunch { id: spec, title, tasks, .. } = bunch;
    let count = |mark| tasks.iter().filter(|t| t.mark == mark).count();
    let closed = count(Mark::Done);
    let (ready, waiting) = (count(Mark::Ready), count(Mark::Waits));
    out.push(Row::Spec { id: spec.clone(), title, open, ready, waiting, closed });

    let row = |t: Task| Row::Task {
        spec: spec.clone(),
        id: t.is.id.clone(),
        title: t.is.title.clone(),
        mark: t.mark,
        words: t.words,
    };
    let kept = |t: &Task| view.keep.as_ref() == Some(&t.is.id);
    let pinned = |t: &Task| t.mark.pinned() || kept(t);
    // Найденное идёт подряд, без «сделано» и «ещё».
    if view.filtering() {
        out.extend(tasks.into_iter().map(row));
        return;
    }
    let (done, left): (Vec<_>, Vec<_>) = tasks.into_iter().partition(|t| t.mark == Mark::Done);
    if !open {
        out.extend(done.into_iter().chain(left).filter(pinned).map(row));
        return;
    }
    if closed > 0 {
        let open = view.done.contains(&spec) != view.closed;
        out.push(Row::Done { spec: spec.clone(), count: closed, open });
        out.extend(done.into_iter().filter(|t| open || kept(t)).map(row));
    }
    let all = view.more.contains(&spec);
    let mut hidden = 0;
    for (i, t) in left.into_iter().enumerate() {
        let far = i >= NEAREST && !pinned(&t);
        hidden += usize::from(far);
        if all || !far {
            out.push(row(t));
        }
    }
    if hidden > 0 {
        out.push(Row::More { spec: spec.clone(), count: hidden, open: all });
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
