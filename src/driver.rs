//! Цикл очереди: смотрит на мир, спрашивает движок и выполняет его решения.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use anyhow::{Result, bail};
use jiff::{SignedDuration, Timestamp};

use crate::board::Demand;
use crate::claude::Agent;
use crate::engine::{Decision, Engine, Queue, Session, State, View};
use crate::forest::Forest;
use crate::model::Issue;

const TICK: Duration = Duration::from_secs(2);
const TASKS_EVERY: SignedDuration = SignedDuration::from_secs(10);
const SESSIONS_EVERY: SignedDuration = SignedDuration::from_secs(5);

/// Сколько решений подряд возможно на одном шаге: больше — ошибка в движке, а не работа.
const MAX_DECISIONS: usize = 100;

/// Всё, что вне очереди.
pub trait World {
    fn now(&self) -> Timestamp;
    fn sleep(&mut self, d: Duration);
    fn tasks(&mut self) -> Result<Vec<Issue>>;
    fn agents(&mut self) -> Result<Vec<Agent>>;
    /// Поручения человека, которые ещё не выполнены.
    fn demands(&mut self) -> Result<Vec<(i64, Demand)>>;
    fn settle(&mut self, demand: i64) -> Result<()>;
    fn launch(&mut self, issue: &Issue) -> Result<String>;
    fn wake(&mut self, issue: &str, session: &str) -> Result<String>;
    /// Задача сделана: записать, чего стоила её сессия и что сказал агент.
    fn finished(&mut self, issue: &str, session: &str) -> Result<()>;
    /// Закрыть сессию сделанной задачи: она держит память.
    fn retire(&mut self, session: &str) -> Result<()>;
    fn overloaded(&mut self) -> bool;
    fn save(&mut self, queue: &Queue) -> Result<()>;
    /// Сказать человеку, что произошло с задачей, а без неё — с очередью.
    fn say(&mut self, issue: Option<&str>, text: &str);
}

#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub parallel: usize,
    pub ask: bool,
    /// Общей ветки нет: задачи идут по одной, прямо в папке проекта.
    pub alone: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Finished,
    /// Причина — в `Queue::pause`.
    Paused,
}

/// Ведёт очередь, пока она не закончится или не встанет на паузу.
pub fn run(engine: &mut Engine, world: &mut impl World, opt: Options) -> Result<Outcome> {
    let mut eyes = Eyes::open(world)?;
    engine.sessions(eyes.sessions(), eyes.agents_at);
    loop {
        eyes.obey(engine, world)?;
        for n in 0.. {
            if n == MAX_DECISIONS {
                bail!("движок очереди зациклился: {:?}", engine.queue());
            }
            let before = engine.queue().clone();
            let view = eyes.view(world, engine.queue(), opt);
            let decision = engine.step(&view);
            // До запуска, а не после: упавший посреди него процесс оставит об этом запись.
            if engine.queue() != &before {
                world.save(engine.queue())?;
                eyes.close_done(world, &before, engine.queue());
            }
            match decision {
                Decision::Wait => break,
                Decision::Finished => return Ok(Outcome::Finished),
                Decision::Paused => return Ok(Outcome::Paused),
                Decision::ReloadTasks => eyes.read_tasks(world)?,
                Decision::ListSessions => {
                    eyes.read_agents(world);
                    engine.sessions(eyes.sessions(), eyes.agents_at);
                }
                Decision::Launch { issue } => {
                    let Some(is) = eyes.forest.get(&issue) else { break };
                    let answer = world.launch(is);
                    settle(engine, world, &issue, "запущена", answer)?;
                }
                Decision::Wake { issue, session } => {
                    let answer = world.wake(&issue, &session);
                    settle(engine, world, &issue, "продолжена", answer)?;
                }
            }
        }
        if engine.queue().pause.is_some() {
            return Ok(Outcome::Paused);
        }
        eyes.tell_waiting(world, engine.queue());
        world.sleep(TICK);
        if eyes.refresh(world) {
            engine.sessions(eyes.sessions(), eyes.agents_at);
        }
    }
}

/// Отдаёт движку ответ запуска и записывает очередь.
fn settle(engine: &mut Engine, world: &mut impl World, issue: &str, done: &str, answer: Result<String>) -> Result<()> {
    match answer {
        Ok(session) => {
            world.say(Some(issue), &format!("сессия {session} {done}"));
            engine.launched(issue, session, world.now());
        }
        Err(e) => engine.launch_failed(issue, format!("{e:#}")),
    }
    world.save(engine.queue())
}

/// Последнее увиденное — с временем, когда его запросили.
struct Eyes {
    forest: Forest,
    tasks_at: Timestamp,
    /// `None` — список сессий не прочитался.
    agents: Option<Vec<Agent>>,
    agents_at: Timestamp,
    /// Сессии, о вопросе которых человеку уже сказано.
    told: HashSet<String>,
}

impl Eyes {
    fn open(world: &mut impl World) -> Result<Self> {
        let mut eyes = Self {
            forest: Forest::default(),
            tasks_at: Timestamp::MIN,
            agents: None,
            agents_at: Timestamp::MIN,
            told: HashSet::new(),
        };
        eyes.read_tasks(world)?;
        eyes.read_agents(world);
        if eyes.agents.is_none() {
            // Вслепую не начинаем: у задачи уже может быть сессия.
            bail!("claude agents не отвечает: без списка сессий очередь не запускается");
        }
        Ok(eyes)
    }

    fn read_tasks(&mut self, world: &mut impl World) -> Result<()> {
        let at = world.now();
        self.forest = Forest::new(world.tasks()?);
        self.tasks_at = at;
        Ok(())
    }

    fn read_agents(&mut self, world: &mut impl World) {
        self.agents_at = world.now();
        self.agents = world.agents().map_err(|e| world.say(None, &format!("{e:#}"))).ok();
    }

    /// Перечитывает устаревшее; `true` — список сессий новый. Сбой чтения задач не
    /// останавливает очередь: она работает по прежнему списку и спросит снова.
    fn refresh(&mut self, world: &mut impl World) -> bool {
        if world.now().duration_since(self.tasks_at) >= TASKS_EVERY
            && let Err(e) = self.read_tasks(world)
        {
            world.say(None, &format!("{e:#}"));
        }
        let stale = world.now().duration_since(self.agents_at) >= SESSIONS_EVERY;
        if stale {
            self.read_agents(world);
        }
        stale
    }

    /// Выполняет поручения человека.
    fn obey(&self, engine: &mut Engine, world: &mut impl World) -> Result<()> {
        for (id, demand) in world.demands()? {
            match demand {
                Demand::Pause => engine.pause(),
                Demand::Drop { issue } => {
                    let text = match (engine.toggle_drop(&issue), engine.queue().dropped.contains(&issue)) {
                        (false, _) => "осталась в очереди: её сейчас делает агент",
                        (true, true) => "убрана из очереди",
                        (true, false) => "снова в очереди",
                    };
                    world.say(Some(&issue), text);
                }
            }
            // Сначала дело, потом снятие: упавшая посреди очередь выполнит его ещё раз.
            world.save(engine.queue())?;
            world.settle(id)?;
        }
        Ok(())
    }

    fn state_of(&self, session: &str) -> Option<State> {
        self.agents.iter().flatten().find(|a| a.id == session).map(Agent::state)
    }

    /// Записывает цену только что сделанных задач и закрывает их сессии. Занятую не трогает:
    /// в ней человек.
    fn close_done(&self, world: &mut impl World, before: &Queue, after: &Queue) {
        for job in before.jobs.iter().filter(|j| after.job(&j.issue).is_none() && after.done.contains(&j.issue)) {
            let Some(session) = job.session.as_deref() else { continue };
            let mut closed = world.finished(&job.issue, session);
            if self.state_of(session) == Some(State::Done) {
                closed = closed.and(world.retire(session));
            }
            if let Err(e) = closed {
                world.say(Some(&job.issue), &format!("{e:#}"));
            }
        }
    }

    /// Говорит о сессиях, которые ждут ответа, — один раз на каждый вопрос.
    fn tell_waiting(&mut self, world: &mut impl World, queue: &Queue) {
        for job in &queue.jobs {
            let Some(session) = &job.session else { continue };
            if self.state_of(session) != Some(State::Waiting) {
                self.told.remove(session);
            } else if self.told.insert(session.clone()) {
                world.say(Some(&job.issue), &format!("агент ждёт вашего ответа. Открыть: claude attach {session}"));
            }
        }
    }

    fn sessions(&self) -> Option<Vec<Session>> {
        let all = self.agents.as_ref()?;
        Some(all.iter().map(|a| Session { id: a.id.clone(), state: a.state() }).collect())
    }

    fn view(&self, world: &mut impl World, queue: &Queue, opt: Options) -> View<'_> {
        let now = world.now();
        let mut busy = HashMap::new();
        let mut idle = HashSet::new();
        for a in self.agents.iter().flatten() {
            let ours = queue.jobs.iter().any(|j| j.session.as_ref() == Some(&a.id));
            if ours || self.forest.get(a.issue()).is_none() {
                continue;
            }
            if a.state() == State::Done {
                idle.insert(a.issue().to_owned());
            } else {
                busy.insert(a.issue().to_owned(), a.id.clone());
            }
        }
        View {
            forest: &self.forest,
            listed: self.tasks_at,
            now,
            parallel: opt.parallel,
            ask: opt.ask,
            // Без списка сессий неизвестно, нет ли у задачи уже своей.
            hold: self.agents.is_none() || world.overloaded(),
            busy,
            idle,
            alone: opt.alone,
        }
    }
}
