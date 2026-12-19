//! Цикл очереди в поддельном мире с виртуальными часами: час работы — миллисекунды.

use std::time::Duration;

use anyhow::{Result, bail};
use bdvr::board::Demand;
use bdvr::claude::Agent;
use bdvr::driver::{self, Options, Outcome, World};
use bdvr::engine::{Engine, Pause, Queue};
use bdvr::forest::Target;
use bdvr::model::{Issue, Status};
use jiff::{SignedDuration, Timestamp};
use serde_json::json;

/// Что делает сессия задачи: через сколько секунд после запуска меняет состояние.
#[derive(Clone, Copy)]
enum Plan {
    /// Закрывает задачу и заканчивает.
    Closes,
    /// Первый раз заканчивает, не закрыв; после продолжения закрывает.
    ClosesWhenWoken,
    /// Всегда заканчивает, не закрыв.
    NeverCloses,
    /// Спрашивает человека и стоит; на второй минуте человек ответил.
    Asks,
}

struct Fake {
    now: Timestamp,
    issues: Vec<Issue>,
    plans: Vec<Plan>,
    agents: Vec<(Agent, Timestamp)>,
    said: Vec<String>,
    launches: usize,
    wakes: usize,
    list_fails: bool,
    /// Поручения и секунда, на которой человек их оставил.
    demands: Vec<(i64, Demand)>,
    finished: Vec<String>,
}

impl Fake {
    fn new(plans: &[Plan]) -> Self {
        let issues = (0..plans.len())
            .map(|i| json!({"id": format!("t-{i}"), "status": "open", "title": "задача"}))
            .collect::<Vec<_>>();
        Self {
            now: "2026-12-19T12:00:00Z".parse().unwrap(),
            issues: serde_json::from_value(json!(issues)).unwrap(),
            plans: plans.to_vec(),
            agents: Vec::new(),
            said: Vec::new(),
            launches: 0,
            wakes: 0,
            list_fails: false,
            demands: Vec::new(),
            finished: Vec::new(),
        }
    }

    /// Мир живёт: сессии работают 30 секунд.
    fn live(&mut self) {
        for (agent, since) in &mut self.agents {
            let age = self.now.duration_since(*since);
            let n: usize = agent.id[1..].parse().unwrap();
            let closes = match self.plans[n] {
                Plan::Closes => true,
                Plan::ClosesWhenWoken => self.wakes > 0,
                Plan::NeverCloses => false,
                Plan::Asks => age >= SignedDuration::from_secs(120),
            };
            if agent.state == "done" || age < SignedDuration::from_secs(30) {
                continue;
            }
            if closes {
                self.issues[n].status = Status::Closed;
            }
            agent.state = if matches!(self.plans[n], Plan::Asks) && !closes { "blocked" } else { "done" }.into();
        }
    }

    fn run(&mut self, parallel: usize) -> (Outcome, Queue) {
        let mut engine = Engine::new(Queue::new(Target::Project, self.now));
        let out = driver::run(&mut engine, self, Options { parallel, ask: false, alone: false }).unwrap();
        (out, engine.queue().clone())
    }
}

impl World for Fake {
    fn now(&self) -> Timestamp {
        self.now
    }
    fn sleep(&mut self, d: Duration) {
        self.now += SignedDuration::try_from(d).unwrap();
        self.live();
        assert!(self.now < "2026-12-20T12:00:00Z".parse().unwrap(), "очередь зависла");
    }
    fn tasks(&mut self) -> Result<Vec<Issue>> {
        Ok(self.issues.clone())
    }
    fn agents(&mut self) -> Result<Vec<Agent>> {
        if self.list_fails {
            bail!("claude agents упал");
        }
        Ok(self.agents.iter().map(|(a, _)| a.clone()).collect())
    }
    fn launch(&mut self, is: &Issue) -> Result<String> {
        self.launches += 1;
        let id = is.id.replace("t-", "s");
        let agent = Agent {
            id: id.clone(),
            name: format!("{} {}", is.id, is.title),
            state: "working".into(),
            ..Agent::default()
        };
        self.agents.push((agent, self.now));
        Ok(id)
    }
    fn demands(&mut self) -> Result<Vec<(i64, Demand)>> {
        let secs = self.now.duration_since("2026-12-19T12:00:00Z".parse().unwrap()).as_secs();
        Ok(self.demands.iter().filter(|(at, _)| *at <= secs).cloned().collect())
    }
    fn settle(&mut self, demand: i64) -> Result<()> {
        self.demands.retain(|(id, _)| *id != demand);
        Ok(())
    }
    fn finished(&mut self, issue: &str, session: &str) -> Result<()> {
        assert!(self.agents.iter().any(|(a, _)| a.id == session), "итог снимается до закрытия сессии");
        self.finished.push(issue.to_owned());
        Ok(())
    }
    fn wake(&mut self, _: &str, session: &str) -> Result<String> {
        self.wakes += 1;
        let now = self.now;
        for (a, since) in self.agents.iter_mut().filter(|(a, _)| a.id == session) {
            (a.state, *since) = ("working".into(), now);
        }
        Ok(session.to_owned())
    }
    fn retire(&mut self, session: &str) -> Result<()> {
        self.agents.retain(|(a, _)| a.id != session);
        Ok(())
    }
    fn overloaded(&mut self) -> bool {
        false
    }
    fn save(&mut self, _: &Queue) -> Result<()> {
        Ok(())
    }
    fn say(&mut self, issue: Option<&str>, text: &str) {
        self.said.push(format!("{} {text}", issue.unwrap_or("-")));
    }
}

#[test]
fn does_every_task_once_and_closes_the_sessions() {
    for parallel in 1..=3 {
        let mut w = Fake::new(&[Plan::Closes; 5]);
        let (out, q) = w.run(parallel);
        assert_eq!((out, q.done.len(), w.launches, w.wakes), (Outcome::Finished, 5, 5, 0));
        assert!(w.agents.is_empty(), "остались сессии: {:?}", w.agents);
        assert_eq!(w.finished.len(), 5);
    }
}

#[test]
fn continues_a_session_that_stopped_halfway() {
    let mut w = Fake::new(&[Plan::ClosesWhenWoken]);
    let (out, _) = w.run(1);
    assert_eq!((out, w.launches, w.wakes), (Outcome::Finished, 1, 1));
}

#[test]
fn calls_the_user_when_continuing_does_not_help() {
    let mut w = Fake::new(&[Plan::NeverCloses]);
    let (out, q) = w.run(1);
    assert_eq!(out, Outcome::Paused);
    assert_eq!(q.pause, Some(Pause::SessionEnded { issue: "t-0".into() }));
    assert_eq!((w.launches, w.wakes), (1, 2));
}

#[test]
fn tells_about_a_question_once() {
    let mut w = Fake::new(&[Plan::Asks]);
    let (out, _) = w.run(1);
    assert_eq!((out, w.wakes), (Outcome::Finished, 0));
    assert_eq!(w.said.iter().filter(|s| s.contains("ждёт вашего ответа")).count(), 1, "{:?}", w.said);
}

#[test]
fn does_not_start_blind() {
    let mut w = Fake::new(&[Plan::Closes]);
    w.list_fails = true;
    let mut engine = Engine::new(Queue::new(Target::Project, w.now));
    assert!(driver::run(&mut engine, &mut w, Options { parallel: 1, ask: false, alone: false }).is_err());
    assert_eq!(w.launches, 0);
}

#[test]
fn obeys_demands_on_the_go() {
    let mut w = Fake::new(&[Plan::Closes; 3]);
    w.demands =
        vec![(4, Demand::Drop { issue: "t-2".into() }), (5, Demand::Drop { issue: "t-0".into() }), (40, Demand::Pause)];
    let (out, q) = w.run(1);
    assert_eq!((out, &q.pause), (Outcome::Paused, &Some(Pause::User)));
    assert!(q.dropped.contains("t-2"), "ждущую задачу убрать можно");
    assert!(!q.dropped.contains("t-0"), "ту, что делает агент, — нельзя: {:?}", w.said);
    assert!(w.demands.is_empty(), "выполненное снято");
}
