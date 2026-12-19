//! Движок очереди: по тому, что видно (задачи, сессии, время), решает, что делать дальше.
//! Ничего не запускает и не читает сам — это делает `driver`, один хозяин очереди.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use crate::forest::{Forest, Set, Target};
use crate::model::HUMAN_LABEL;

/// Сколько после запуска отсутствие сессии в списке не значит, что она закончила.
pub const LAUNCH_GRACE: SignedDuration = SignedDuration::from_secs(20);

/// Сколько место закрытой задачи ждёт, пока её сессия доделает слияние и уборку.
pub const CLOSED_HOLD: SignedDuration = SignedDuration::from_mins(10);

/// Сколько раз очередь запускает одну задачу, прежде чем позвать человека: каждый запуск
/// платит за начало заново, а задача, которая ждёт человека, от них не сдвинется.
pub const MAX_LAUNCHES: u32 = 3;

/// Сколько раз подряд очередь сама продолжает сессию, которая закончила ход, не закрыв
/// задачу: дальше та, похоже, не может.
pub const MAX_NUDGES: u32 = 2;

/// Сколько молчит закончившая сессия, прежде чем её продолжать: с ней мог говорить человек.
pub const QUIET: SignedDuration = SignedDuration::from_mins(1);

/// Почему очередь стоит.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum Pause {
    /// Человек поставил на паузу.
    User,
    /// Человек остановил агента очереди.
    Stopped,
    /// Сессия раз за разом заканчивает, а задача открыта.
    SessionEnded { issue: String },
    /// Открытые задачи есть, но все чего-то ждут.
    NothingReady,
    /// Сессия не запустилась.
    LaunchFailed { issue: String, error: String },
    /// Оркестратор закрылся посреди запуска: неизвестно, появилась ли сессия.
    LaunchLost { issue: String },
    /// Задачу запускали `MAX_LAUNCHES` раз, а она всё открыта.
    TooManyLaunches { issue: String },
    /// Эпика или группы больше нет.
    TargetGone,
    /// Над задачей `issue` уже работает агент `by` не из очереди.
    Busy { issue: String, by: String },
    /// У задачи уже есть свободная сессия: нужна ли новая?
    HasSession { issue: String },
    /// Просили спрашивать перед каждой следующей задачей.
    Ask { issue: String },
}

/// Задача в работе и её сессия.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Job {
    pub issue: String,
    /// `None` — запускается, или сессии не стало.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    pub since: Timestamp,
    /// Сессия остановлена или закончила, а задача открыта: её надо продолжить.
    #[serde(default)]
    pub stopped: bool,
}

/// Очередь проекта — всё, что переживает перезапуск.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Queue {
    pub target: Target,
    pub started: Timestamp,
    /// `None` — очередь идёт.
    #[serde(default)]
    pub pause: Option<Pause>,
    #[serde(default)]
    pub jobs: Vec<Job>,
    #[serde(default)]
    pub done: Vec<String>,
    /// Задачи, убранные из очереди.
    #[serde(default)]
    pub dropped: BTreeSet<String>,
    /// Сколько раз запускали каждую задачу.
    #[serde(default)]
    pub launches: BTreeMap<String, u32>,
    /// Сколько раз очередь сама продолжала сессию каждой задачи.
    #[serde(default)]
    pub nudges: BTreeMap<String, u32>,
}

impl Queue {
    pub fn new(target: Target, now: Timestamp) -> Self {
        Self {
            target,
            started: now,
            pause: None,
            jobs: Vec::new(),
            done: Vec::new(),
            dropped: BTreeSet::new(),
            launches: BTreeMap::new(),
            nudges: BTreeMap::new(),
        }
    }

    pub fn job(&self, issue: &str) -> Option<&Job> {
        self.jobs.iter().find(|j| j.issue == issue)
    }

    fn job_mut(&mut self, issue: &str) -> Option<&mut Job> {
        self.jobs.iter_mut().find(|j| j.issue == issue)
    }
}

/// Сессия Claude Code из общего списка.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub id: String,
    pub state: State,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Working,
    /// Ждёт человека: вопрос или разрешение.
    Waiting,
    /// Закончила ход. Из списка Claude Code такая сессия не пропадает.
    Done,
}

/// Что видно на этом шаге.
#[derive(Debug)]
pub struct View<'a> {
    pub forest: &'a Forest,
    /// Когда запрошен список задач, из которого `forest`.
    pub listed: Timestamp,
    pub now: Timestamp,
    pub parallel: usize,
    /// Спрашивать перед следующей задачей.
    pub ask: bool,
    /// Компьютер перегружен: новых сессий пока не запускать.
    pub hold: bool,
    /// Задачи, над которыми работают агенты не из очереди: задача → её агент.
    pub busy: HashMap<String, String>,
    /// Задачи, у которых уже есть свободная сессия.
    pub idle: HashSet<String>,
    /// У задач нет общей ветки: их агент работает прямо в папке проекта, по одному.
    pub alone: bool,
}

/// Что сделать. После каждого решения, кроме `Wait`, `Paused` и `Finished`, движок
/// спрашивают снова.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Wait,
    /// Запустить задаче новую сессию; ответ — `launched` или `launch_failed`.
    Launch {
        issue: String,
    },
    /// Продолжить остановленную сессию; ответ — тот же.
    Wake {
        issue: String,
        session: String,
    },
    /// Получить список сессий и отдать его `sessions`.
    ListSessions,
    /// Перечитать задачи.
    ReloadTasks,
    Paused,
    Finished,
}

/// Список сессий; `sessions: None` — прочитать не вышло.
#[derive(Debug)]
struct Listing {
    at: Timestamp,
    sessions: Option<Vec<Session>>,
}

/// Когда замечены закрытие задачи и пропажа её сессии.
#[derive(Debug, Default)]
struct Seen {
    closed: Option<Timestamp>,
    ended: Option<Timestamp>,
}

#[derive(Debug)]
pub struct Engine {
    queue: Queue,
    live: Option<Listing>,
    seen: HashMap<String, Seen>,
    /// Человек только что сказал «дальше»: не спрашивать.
    told: bool,
    /// Задача, которой человек разрешил новую сессию рядом со свободной.
    anyway: Option<String>,
}

impl Engine {
    /// Движок очереди — новой или прочитанной с диска после перезапуска.
    pub fn new(mut queue: Queue) -> Self {
        if queue.pause.is_none()
            && let Some(lost) = queue.jobs.iter().find(|j| j.session.is_none() && !j.stopped)
        {
            queue.pause = Some(Pause::LaunchLost { issue: lost.issue.clone() });
        }
        Self { queue, live: None, seen: HashMap::new(), told: true, anyway: None }
    }

    pub fn queue(&self) -> &Queue {
        &self.queue
    }

    /// Человек ставит очередь на паузу; сессии работают дальше.
    pub fn pause(&mut self) {
        self.stop_at(Pause::User);
    }

    /// Человек продолжает очередь.
    pub fn resume(&mut self) {
        match self.queue.pause.take() {
            Some(Pause::HasSession { issue }) => self.anyway = Some(issue),
            Some(Pause::TooManyLaunches { issue }) => {
                self.queue.launches.remove(&issue);
            }
            Some(Pause::SessionEnded { issue }) => {
                self.queue.nudges.remove(&issue);
            }
            _ => {}
        }
        // Запуск, чей ответ потерян: задача снова ждёт в очереди.
        self.queue.jobs.retain(|j| j.session.is_some() || j.stopped);
        self.seen.clear();
        // Остановленную сессию могли продолжить в терминале: будить — только по свежему списку.
        self.live = None;
        self.told = true;
    }

    /// Убирает задачу из очереди, а убранную возвращает. `false` — её делает живой агент.
    pub fn toggle_drop(&mut self, issue: &str) -> bool {
        if self.queue.dropped.remove(issue) {
            return true;
        }
        if self.queue.job(issue).is_some_and(|j| !j.stopped) {
            return false;
        }
        self.forget(issue);
        self.queue.dropped.insert(issue.to_owned());
        true
    }

    /// Человек остановил агента задачи: очередь стоит, остальные агенты работают.
    pub fn halted(&mut self, issue: &str) {
        if let Some(j) = self.queue.job_mut(issue) {
            j.stopped = true;
            self.stop_at(Pause::Stopped);
        }
    }

    /// Ответ на `ListSessions`; `None` — список не прочитался.
    pub fn sessions(&mut self, sessions: Option<Vec<Session>>, at: Timestamp) {
        self.live = Some(Listing { at, sessions });
    }

    /// Сессия задачи появилась или продолжена.
    pub fn launched(&mut self, issue: &str, session: String, now: Timestamp) {
        if let Some(j) = self.queue.job_mut(issue) {
            *j = Job { issue: j.issue.clone(), session: Some(session), since: now, stopped: false };
        }
    }

    /// Сессия не запустилась. Не разбудить старую — следующая попытка начнёт новую.
    pub fn launch_failed(&mut self, issue: &str, error: String) {
        match self.queue.job_mut(issue) {
            Some(j) if j.stopped => j.session = None,
            _ => self.forget(issue),
        }
        self.stop_at(Pause::LaunchFailed { issue: issue.to_owned(), error });
    }

    pub fn step(&mut self, v: &View) -> Decision {
        let set = v.forest.set(&self.queue.target);
        if self.queue.pause.is_some() {
            // Задачи могли закрыть и без очереди.
            return match set {
                Some(s) if self.left(&s).all_closed() => Decision::Finished,
                _ => Decision::Wait,
            };
        }
        let Some(set) = set else {
            return self.stop_at(Pause::TargetGone);
        };
        for job in self.queue.jobs.clone() {
            match self.follow(&job, v) {
                Decision::Wait => {}
                d => return d,
            }
        }
        self.take(&self.left(&set), v)
    }

    /// Набор без убранных задач.
    fn left(&self, set: &Set) -> Set {
        set.without(|id| self.queue.dropped.contains(id))
    }

    /// Шаг задачи, которая уже в работе.
    fn follow(&mut self, job: &Job, v: &View) -> Decision {
        let issue = job.issue.as_str();
        let Some(is) = v.forest.get(issue) else {
            self.forget(issue); // задачу удалили
            return Decision::Wait;
        };
        if !is.closed() {
            return if job.stopped { self.wake(job) } else { self.check_alive(job, v) };
        }
        if job.session.is_some() {
            let noticed = *self.seen.entry(issue.to_owned()).or_default().closed.get_or_insert(v.now);
            if self.live.as_ref().is_none_or(|l| l.at < noticed) {
                return Decision::ListSessions;
            }
            // Отсчёт — от закрытия в bd: перезапуск его не начинает заново.
            let since = is.closed_at.map_or(noticed, |at| at.min(noticed));
            match self.session_of(job) {
                None => return Decision::Wait, // список не прочитался
                Some(Some(s)) if s != State::Done && v.now.duration_since(since) < CLOSED_HOLD => {
                    return Decision::Wait;
                }
                _ => {}
            }
        }
        self.forget(issue);
        self.queue.done.push(issue.to_owned());
        Decision::Wait
    }

    /// Задача открыта: её сессия ещё есть?
    fn check_alive(&mut self, job: &Job, v: &View) -> Decision {
        let fresh = self.live.as_ref().is_some_and(|l| l.at.duration_since(job.since) >= LAUNCH_GRACE);
        let session = self.session_of(job).filter(|_| fresh);
        let done = session == Some(Some(State::Done));
        let seen = self.seen.entry(job.issue.clone()).or_default();
        if !done && session != Some(None) {
            seen.ended = None;
            return Decision::Wait;
        }
        let ended = *seen.ended.get_or_insert(v.now);
        // Закрытие могло ещё не дойти: решаем по задачам, прочитанным после конца сессии.
        if v.listed < ended {
            return Decision::ReloadTasks;
        }
        if done && v.now.duration_since(ended) < QUIET {
            return Decision::Wait;
        }
        if let Some(j) = self.queue.job_mut(&job.issue) {
            j.stopped = true;
        }
        let n = self.queue.nudges.entry(job.issue.clone()).or_default();
        if *n >= MAX_NUDGES {
            return self.stop_at(Pause::SessionEnded { issue: job.issue.clone() });
        }
        *n += 1;
        self.wake(job)
    }

    /// Продолжает остановленную сессию; её не стало — начинает новую.
    fn wake(&mut self, job: &Job) -> Decision {
        let Some(session) = job.session.clone() else {
            return self.launch(&job.issue);
        };
        if self.live.is_none() {
            return Decision::ListSessions;
        }
        match self.session_of(job) {
            None => Decision::Wait,
            Some(Some(s)) if s != State::Done => {
                // Её уже продолжили: вторая копия правила бы то же самое.
                if let Some(j) = self.queue.job_mut(&job.issue) {
                    j.stopped = false;
                }
                Decision::Wait
            }
            Some(_) => Decision::Wake { issue: job.issue.clone(), session },
        }
    }

    /// Берёт следующую задачу, если есть место.
    fn take(&mut self, set: &Set, v: &View) -> Decision {
        let jobs = &self.queue.jobs;
        let places = if v.alone { 1 } else { v.parallel.max(1) };
        if jobs.len() >= places {
            return self.settled();
        }
        // Рядом идут только независимые задачи: не вложенные друг в друга.
        let free = set.without(|id| {
            jobs.iter().any(|j| v.forest.within(id, &j.issue) || v.forest.within(&j.issue, id))
                || v.forest.get(id).is_some_and(|x| x.labels.iter().any(|l| l == HUMAN_LABEL))
        });
        let Some(next) = free.next().map(str::to_owned) else {
            return if !jobs.is_empty() {
                self.settled()
            } else if set.0.is_empty() || set.all_closed() {
                Decision::Finished
            } else {
                self.stop_at(Pause::NothingReady)
            };
        };
        if let Some(by) = v.busy.get(&next) {
            return self.stop_at(Pause::Busy { issue: next, by: by.clone() });
        }
        if v.idle.contains(&next) && self.anyway.as_ref() != Some(&next) {
            return self.stop_at(Pause::HasSession { issue: next });
        }
        if v.hold {
            return Decision::Wait;
        }
        if v.ask && !self.told {
            return self.stop_at(Pause::Ask { issue: next });
        }
        self.queue.jobs.push(Job { issue: next.clone(), session: None, since: v.now, stopped: false });
        self.launch(&next)
    }

    /// Больше брать нечего или некуда. «Дальше» от человека было обо всех местах, свободных
    /// тогда; место задачи, чья сессия заканчивает, — тоже из них.
    fn settled(&mut self) -> Decision {
        if !self.queue.jobs.iter().any(|j| self.seen.get(&j.issue).is_some_and(|s| s.closed.is_some())) {
            self.told = false;
        }
        Decision::Wait
    }

    fn launch(&mut self, issue: &str) -> Decision {
        let n = self.queue.launches.entry(issue.to_owned()).or_default();
        if *n >= MAX_LAUNCHES {
            self.forget(issue);
            return self.stop_at(Pause::TooManyLaunches { issue: issue.to_owned() });
        }
        *n += 1;
        self.anyway = None;
        Decision::Launch { issue: issue.to_owned() }
    }

    /// Состояние сессии задачи в последнем списке: `None` — списка нет, `Some(None)` — её в нём нет.
    fn session_of(&self, job: &Job) -> Option<Option<State>> {
        let all = self.live.as_ref()?.sessions.as_ref()?;
        Some(all.iter().find(|s| Some(&s.id) == job.session.as_ref()).map(|s| s.state))
    }

    fn forget(&mut self, issue: &str) {
        self.queue.jobs.retain(|j| j.issue != issue);
        self.seen.remove(issue);
    }

    fn stop_at(&mut self, why: Pause) -> Decision {
        self.queue.pause = Some(why);
        Decision::Paused
    }
}
