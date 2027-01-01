//! Цикл очереди в поддельном мире с виртуальными часами: час работы — миллисекунды.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use bdvr::board::{Delay, Demand, Reason};
use bdvr::claude::Agent;
use bdvr::claude::Unlisted;
use bdvr::decided::{Case, Decided};
use bdvr::dolt::Down;
use bdvr::driver::{self, End, Memory, Options, Outcome, Parted, World};
use bdvr::engine::{Cost, Engine, MAX_NUDGES, Patience, Pause, Queue, Raise, State, Tried, WholeRun, Why, Words};
use bdvr::finish::Flaw;
use bdvr::forest::Target;
use bdvr::hours::{Habits, Week};
use bdvr::journal::{Halt, HaltKind, Pulse};
use bdvr::kinds::{Answer, Kind, Past, Rule, Rules, Touched};
use bdvr::machine::Strain;
use bdvr::model::{Issue, Status};
use bdvr::pace::{Limits, Span, Window};
use bdvr::rate::Level;
use bdvr::report::{Report, Status as Handed};
use bdvr::spans::Phase;
use bdvr::words;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use serde_json::json;

/// Что делает сессия задачи: через сколько секунд после запуска меняет состояние.
#[derive(Clone, Copy, PartialEq)]
enum Plan {
    /// Говорит READY: задачу закрывает очередь.
    Ready,
    /// Закрывает задачу сама и заканчивает: так работали сессии bdv.
    Closes,
    /// Первый раз заканчивает, не закрыв; после продолжения закрывает.
    ClosesWhenWoken,
    /// Закрывает, только когда её вернул человек: «продолжай» очереди не помогают.
    ClosesAfterRetry,
    /// Всегда заканчивает, не закрыв.
    NeverCloses,
    /// Открывает диалог; на пятой минуте человек ответил в самой сессии.
    Asks,
    /// Пишет вопрос комментарием и заканчивает; после ответа закрывает.
    Questions,
    /// На первом ходу упирается в лимит, который сбросится через три часа.
    Limited,
    /// Claude Code отказывает на первом же ходу: такой модели нет.
    Refused,
    /// Пишет одну запись и молчит.
    Hangs,
    /// Говорит READY и кончает ход, а список Claude Code так и держит её занятой.
    ReadyBusy,
}

struct Fake {
    /// Файл программы заменили.
    replaced: bool,
    now: Timestamp,
    issues: Vec<Issue>,
    plans: Vec<Plan>,
    agents: Vec<(Agent, Timestamp)>,
    said: Vec<String>,
    /// Ответы модели на просьбы о плане по порядку; чьи просьбы ждут ответа и с чем приходили.
    drafts: Vec<Result<Vec<String>, String>>,
    drafting: Vec<String>,
    replanned: Vec<bdvr::plan::Plan>,
    /// Другие аккаунты, где есть запас.
    spare: Vec<String>,
    phases: Vec<(String, Phase, Timestamp)>,
    decided: Vec<Decided>,
    sleeps: Vec<(Timestamp, Timestamp)>,
    launches: usize,
    wakes: usize,
    list_fails: bool,
    /// Поручения и секунда, на которой человек их оставил.
    demands: Vec<(i64, Demand)>,
    /// Что изменила спросившая задача; `None` — git не отвечает. И сколько раз об этом спросили.
    past: Option<Past>,
    looks: u32,
    /// Ответ, который человек дал, когда решать уже велели агенту, но ещё не сказали ему.
    late: Option<Demand>,
    /// В ту же минуту задаче ставят высокий риск.
    risen: bool,
    remembered: BTreeSet<String>,
    finished: Vec<String>,
    pulses: HashMap<String, Pulse>,
    /// Вопросы без ответа.
    questions: HashMap<String, String>,
    answers: Vec<String>,
    words: Vec<Words>,
    /// Сменённые сессии: какая, что сказано новой и что нашла прежняя проверка.
    renewed: Vec<(String, Words, Option<Flaw>)>,
    /// Модель, которую задачам выбрала очередь, и подъёмы, с которыми меняли сессии.
    chosen: Option<&'static str>,
    raised: Vec<Raise>,
    /// Задачи, начатые с подъёмом прежней очереди.
    lifted: Vec<String>,
    limits: Limits,
    /// Показание, оставшееся от прежнего запуска.
    last_limits: Option<Limits>,
    /// Сколько секунд отвечает `/usage`, с какого по счёту запроса он не отвечает вовсе, когда о
    /// лимитах спрашивали и на сколько запросов уже ответили.
    usage_takes: i64,
    usage_fails_from: Option<usize>,
    asked: Vec<i64>,
    answered: usize,
    /// Каждая запись задержек на доску по порядку.
    delays: Vec<Vec<Delay>>,
    retired: Vec<String>,
    /// Человек пишет в сессию, пока её работу вливают.
    joined: bool,
    awake: bool,
    stayed_awake: bool,
    /// Секунды, в которые `bd` не отвечает.
    tasks_fail: std::ops::Range<i64>,
    /// claude запускает сессию, но не успевает ответить.
    slow_launch: bool,
    /// С этой секунды первое чтение задач длится час: закрыли крышку.
    nap: Option<i64>,
    /// С этой секунды первое чтение задач висит до срока `bd` и отваливается; компьютер не спит.
    hang: Option<i64>,
    /// Сколько всего проспал компьютер: этого `uptime` не считает.
    slept: SignedDuration,
    /// Секунды, после которых компьютер засыпает на час между шагами.
    naps: Vec<i64>,
    /// У сессий идёт команда.
    busy: bool,
    /// Как часто спрашивать список сессий вместо пяти секунд.
    poll: Option<i64>,
    /// Что найдут ближайшие проверки; дальше работа проходит.
    flaws: Vec<Flaw>,
    /// Идущие проверки.
    checking: Vec<String>,
    /// Проверки, которым вливать ещё не разрешили, и отброшенные.
    held: Vec<String>,
    dropped: Vec<String>,
    /// Агент изменил работу после начала проверки.
    edited: bool,
    checks_at: Vec<i64>,
    merges_at: Vec<i64>,
    checks: usize,
    /// Код закрытых задач не дошёл до общей ветки.
    lost: bool,
    /// Чем отвечает проверка целого; дальше всё готово.
    ends: Vec<End>,
    /// Можно ли было начинать прогон, по вызовам `end`.
    starts: Vec<bool>,
    /// `End::More` не заводит новую задачу, а открывает снова первую.
    reopens: bool,
    /// Сколько секунд после конца хода идёт проверка безопасности, а потом нашла ли она что-то.
    guard: Option<(i64, bool)>,
    /// Список процессов не читается.
    ps_fails: bool,
    /// Пока идёт проверка безопасности, сессия разок берётся за работу: так её будит хук.
    flicker: bool,
    /// Пока идёт проверка безопасности, уведомление стирает READY из журнала (остаётся отчёт), агент
    /// меняет работу и кончает ход, а список так и держит сессию занятой.
    noted: bool,
    /// Чьей проверки безопасности ждала записанная очередь.
    reviewed: BTreeSet<String>,
    /// Проверка кончилась сразу после ответа «идёт»: очередь увидит уже работающего агента.
    unseen: bool,
    /// Как менялся этот список.
    reviews: Vec<BTreeSet<String>>,
    /// Расходы с доски не читаются.
    spent_fails: bool,
    /// Секунды, в которые `claude agents` отвечает `null`.
    unlisted: std::ops::Range<i64>,
    /// Секунды, в которые `bd list` отвечает пустым списком.
    no_tasks: std::ops::Range<i64>,
    /// Секунды, в которые на диске тесно.
    cramped: std::ops::Range<i64>,
    /// Секунды, в которые компьютер перегружен.
    strained: Vec<std::ops::Range<i64>>,
    /// Чего тогда не хватает: без памяти ждут все, а процессора — только рядом с работающей сессией.
    strain: Strain,
    /// Секунды, в которые сервер базы Dolt остановлен; удачный запуск их обрывает.
    dolt_down: std::ops::Range<i64>,
    /// `bd dolt start` отказывает.
    dolt_stuck: bool,
    /// Запуск удаётся, а сервер не отвечает, пока не выйдут его секунды.
    dolt_deaf: bool,
    /// На каких секундах запускали сервер.
    dolt_starts: Vec<i64>,
    /// На какой секунде запущена первая сессия.
    first_launch: Option<i64>,
    /// Сессии, запущенные прежней очередью.
    former: HashMap<String, (String, Timestamp)>,
    /// Сессии на другом аккаунте.
    away: HashSet<String>,
    /// Что доска помнит о сессиях задач.
    costs: HashMap<String, Vec<(String, Cost)>>,
    /// Что человек сам делает с задачей: на какой секунде, с какой по счёту, какой она стала.
    hand: Vec<(i64, usize, Status)>,
    /// Задачи, чей расход очередь обнулила, не сделав их.
    started_over: Vec<String>,
    /// Отчёты, сданные командой.
    reports: HashMap<String, Report>,
    /// О чём позвали уведомлением.
    called: Vec<String>,
    /// Влитое не уходит на сервер, и отправить его может только человек.
    unsent: bool,
    calls: Vec<String>,
    /// Уведомления не показываются.
    mute: bool,
    habits: Habits,
    /// На каких секундах компьютер работает от батареи; `None` — питание не узнать.
    battery: Option<std::ops::Range<i64>>,
    /// Когда позвали.
    called_at: Vec<Timestamp>,
    /// Журнал каждой сессии вместо того, что даёт её план.
    keep: Option<Pulse>,
    /// Модель, которую назовёт только оценка задачи; `None` — известна сразу.
    hidden: Option<&'static str>,
    /// Задачи, чью сложность спросили.
    sized: Vec<String>,
    /// Задачи, которые очередь велела поделить.
    parted: Vec<String>,
    /// Сколько раз ни поделить, ни вернуть целой не выйдет.
    stuck: u32,
    /// На что делится задача или почему не делится.
    parts: Result<Vec<&'static str>, &'static str>,
    /// Метка, которую ставит оценка; без неё оценить не выходит.
    grade: Option<&'static str>,
    /// Копии, приготовленные человеку, и сколько сессий к тому времени закрыли.
    prepared: Vec<(String, usize)>,
    /// Отпечаток сохранённого и секунда, с которой он такой.
    saves: Vec<(i64, u64)>,
    trying: Vec<String>,
    /// Ответы проверок сохранённого по порядку.
    trials: Vec<(Option<bool>, String)>,
    /// Чью работу сдали проверять как написанную человеком.
    by_person: Vec<String>,
}

const OPT: Options = Options {
    parallel: 1,
    ahead: false,
    ask: false,
    hours: Week::ALWAYS,
    alone: false,
    pace: false,
    week_limit: 85,
    cap: Cost { micros: 40_000_000, tokens: 20_000_000 },
    cap_bug_tokens: 3_000_000,
    min_free: 5_000_000_000,
    fresh_above: None,
    patience: Patience {
        launches: 3,
        fixes: 3,
        silence: 60,
        stronger: true,
        whole_fixes: 2,
        remerges: 2,
        split: false,
    },
    stay: false,
};

impl Fake {
    fn new(plans: &[Plan]) -> Self {
        let issues = (0..plans.len())
            .map(|i| json!({"id": format!("t-{i}"), "status": "open", "title": "задача", "acceptance_criteria": "готово"}))
            .collect::<Vec<_>>();
        Self {
            replaced: false,
            now: "2026-12-19T12:00:00Z".parse().unwrap(),
            issues: serde_json::from_value(json!(issues)).unwrap(),
            plans: plans.to_vec(),
            agents: Vec::new(),
            said: Vec::new(),
            drafts: Vec::new(),
            drafting: Vec::new(),
            replanned: Vec::new(),
            spare: Vec::new(),
            phases: Vec::new(),
            decided: Vec::new(),
            sleeps: Vec::new(),
            launches: 0,
            wakes: 0,
            list_fails: false,
            demands: Vec::new(),
            past: Some(Past::default()),
            looks: 0,
            late: None,
            risen: false,
            remembered: BTreeSet::new(),
            finished: Vec::new(),
            pulses: HashMap::new(),
            reports: HashMap::new(),
            called: Vec::new(),
            unsent: false,
            calls: Vec::new(),
            mute: false,
            habits: Habits::default(),
            battery: Some(0..0),
            called_at: Vec::new(),
            questions: HashMap::new(),
            answers: Vec::new(),
            words: Vec::new(),
            renewed: Vec::new(),
            chosen: None,
            raised: Vec::new(),
            lifted: Vec::new(),
            limits: Limits::default(),
            last_limits: None,
            usage_takes: 0,
            usage_fails_from: None,
            asked: Vec::new(),
            answered: 0,
            delays: Vec::new(),
            retired: Vec::new(),
            joined: false,
            awake: false,
            stayed_awake: false,
            tasks_fail: 0..0,
            slow_launch: false,
            nap: None,
            hang: None,
            slept: SignedDuration::ZERO,
            naps: Vec::new(),
            busy: false,
            poll: None,
            flaws: Vec::new(),
            checking: Vec::new(),
            held: Vec::new(),
            dropped: Vec::new(),
            edited: false,
            checks_at: Vec::new(),
            merges_at: Vec::new(),
            checks: 0,
            lost: false,
            reopens: false,
            ends: Vec::new(),
            starts: Vec::new(),
            guard: None,
            ps_fails: false,
            flicker: false,
            noted: false,
            reviewed: BTreeSet::new(),
            unseen: false,
            reviews: Vec::new(),
            spent_fails: false,
            unlisted: 0..0,
            no_tasks: 0..0,
            cramped: 0..0,
            strained: Vec::new(),
            strain: Strain::Memory,
            dolt_down: 0..0,
            dolt_stuck: false,
            dolt_deaf: false,
            dolt_starts: Vec::new(),
            first_launch: None,
            former: HashMap::new(),
            away: HashSet::new(),
            costs: HashMap::new(),
            keep: None,
            hand: Vec::new(),
            started_over: Vec::new(),
            hidden: None,
            sized: Vec::new(),
            parted: Vec::new(),
            stuck: 0,
            parts: Err("bd отказал"),
            grade: None,
            prepared: Vec::new(),
            saves: Vec::new(),
            trying: Vec::new(),
            trials: Vec::new(),
            by_person: Vec::new(),
        }
    }

    fn secs(&self) -> i64 {
        self.now.duration_since("2026-12-19T12:00:00Z".parse().unwrap()).as_secs()
    }

    fn sleep_an_hour(&mut self) {
        self.now += SignedDuration::from_hours(1);
        self.slept += SignedDuration::from_hours(1);
    }

    /// Мир живёт: сессии работают 30 секунд.
    fn live(&mut self) {
        for (agent, since) in &mut self.agents {
            let age = self.now.duration_since(*since);
            let n: usize = agent.id[1..].parse().unwrap();
            let closes = match self.plans[n] {
                Plan::Closes => true,
                Plan::ClosesWhenWoken => self.wakes > 0,
                Plan::ClosesAfterRetry => self.wakes > MAX_NUDGES as usize,
                Plan::NeverCloses | Plan::Ready | Plan::ReadyBusy | Plan::Refused => false,
                Plan::Asks => age >= SignedDuration::from_mins(5),
                Plan::Questions => {
                    self.words.iter().any(|w| matches!(w, Words::Answer(_) | Words::Hint | Words::Decide { .. }))
                }
                Plan::Limited => self.words.contains(&Words::Halted),
                Plan::Hangs => continue,
            };
            if agent.state == "done" || age < SignedDuration::from_secs(30) {
                continue;
            }
            if closes {
                self.issues[n].status = Status::Closed;
                (agent.state, agent.waiting_for) = ("done".into(), String::new());
                continue;
            }
            match self.plans[n] {
                Plan::Ready => {
                    agent.state = "done".into();
                    self.pulses.insert(
                        agent.id.clone(),
                        Pulse {
                            last: self.now,
                            halt: None,
                            micros: 0,
                            guessed: 0,
                            tokens: 0,
                            context: 157_000,
                            ready: true,
                            ended: true,
                            told: None,
                            running: false,
                        },
                    );
                }
                Plan::ReadyBusy => {
                    let ended = Pulse {
                        last: self.now,
                        halt: None,
                        micros: 0,
                        guessed: 0,
                        tokens: 0,
                        context: 157_000,
                        ready: true,
                        ended: true,
                        told: None,
                        running: false,
                    };
                    self.pulses.entry(agent.id.clone()).or_insert(ended);
                }
                Plan::Asks => (agent.state, agent.waiting_for) = ("blocked".into(), "permission prompt".into()),
                Plan::Limited => {
                    let until = Some(self.now + SignedDuration::from_hours(3));
                    let halt = Halt { kind: HaltKind::Limit, at: self.now, until, said: String::new() };
                    let cut = Pulse {
                        last: self.now,
                        halt: Some(halt),
                        micros: 0,
                        guessed: 0,
                        tokens: 0,
                        context: 157_000,
                        ready: false,
                        ended: false,
                        told: None,
                        running: false,
                    };
                    self.pulses.entry(agent.id.clone()).or_insert(cut);
                }
                Plan::Refused => {
                    let said = "There's an issue with the selected model (glm-x).".into();
                    let halt = Halt { kind: HaltKind::Access, at: self.now, until: None, said };
                    let cut = Pulse {
                        last: self.now,
                        halt: Some(halt),
                        micros: 0,
                        guessed: 0,
                        tokens: 0,
                        context: 0,
                        ready: false,
                        ended: false,
                        told: None,
                        running: false,
                    };
                    self.pulses.entry(agent.id.clone()).or_insert(cut);
                }
                Plan::Questions => {
                    self.questions.entry(format!("t-{n}")).or_insert("синий?".into());
                    agent.state = "done".into();
                }
                _ => agent.state = "done".into(),
            }
        }
    }

    fn run(&mut self, parallel: usize) -> (Outcome, Queue) {
        let mut engine = Engine::new(Queue::new(Target::Project, self.now));
        let out = driver::run(&mut engine, self, Options { parallel, ..OPT }).unwrap();
        (out, engine.queue().clone())
    }
}

impl Memory for Fake {
    fn start_over(&mut self, issue: &str) -> Result<()> {
        self.started_over.push(issue.to_owned());
        self.costs.remove(issue);
        // Как настоящая память: законченная сессия задачи останавливается, работающая остаётся.
        self.agents.retain(|(a, _)| a.issue() != issue || a.state() != State::Done);
        Ok(())
    }
}

impl World for Fake {
    fn zone(&self) -> TimeZone {
        TimeZone::UTC
    }

    fn decided(&mut self, one: Decided) {
        self.decided.push(one);
    }
    fn report(&mut self, issue: &str) -> Option<Report> {
        self.reports.get(issue).cloned()
    }
    /// Каждая запущенная сессия стоит доллар.
    fn spent(&mut self, _: Timestamp) -> Result<u64> {
        if self.spent_fails {
            bail!("доска занята");
        }
        Ok(self.launches as u64 * 1_000_000)
    }
    fn costs(&mut self) -> Result<HashMap<String, Vec<(String, Cost)>>> {
        Ok(self.costs.clone())
    }
    fn now(&self) -> Timestamp {
        self.now
    }
    fn uptime(&self) -> Duration {
        Duration::from_secs(u64::try_from(self.secs() - self.slept.as_secs()).unwrap())
    }
    fn every(&self, d: SignedDuration) -> SignedDuration {
        self.poll.filter(|_| d == SignedDuration::from_secs(5)).map_or(d, SignedDuration::from_secs)
    }
    fn sleep(&mut self, d: Duration) {
        self.now += SignedDuration::try_from(d).unwrap();
        let secs = self.secs();
        for (_, n, status) in self.hand.extract_if(.., |(at, ..)| *at <= secs) {
            self.issues[n].status = status;
        }
        if self.naps.first().is_some_and(|at| self.secs() >= *at) {
            self.naps.remove(0);
            self.sleep_an_hour();
        }
        self.live();
        assert!(self.secs() < 24 * 3600, "очередь зависла");
    }
    fn tasks(&mut self) -> Result<Vec<Issue>> {
        if self.tasks_fail.contains(&self.secs()) {
            bail!("bd не отвечает");
        }
        if self.dolt_down.contains(&self.secs()) {
            // Порт в тексте меняется от раза к разу: повтором это быть не перестаёт.
            return Err(Down(format!("dial tcp 127.0.0.1:{}: connection refused", self.secs())).into());
        }
        if self.nap.is_some_and(|at| self.secs() >= at) {
            self.nap = None;
            self.sleep_an_hour();
        }
        if self.hang.is_some_and(|at| self.secs() >= at) {
            self.hang = None;
            self.now += SignedDuration::from_secs(60);
            bail!("bd не ответил за 60 с");
        }
        if self.no_tasks.contains(&self.secs()) {
            return Ok(Vec::new());
        }
        Ok(self.issues.clone())
    }
    fn start_dolt(&mut self) -> Result<()> {
        self.dolt_starts.push(self.secs());
        if self.dolt_stuck {
            bail!("порт занят");
        }
        if !self.dolt_deaf {
            self.dolt_down.end = self.dolt_down.end.min(self.secs() + 3);
        }
        Ok(())
    }
    fn agents(&mut self) -> Result<Vec<Agent>> {
        if self.list_fails {
            bail!("claude agents упал");
        }
        if self.unlisted.contains(&self.secs()) {
            return Err(Unlisted.into());
        }
        Ok(self.agents.iter().map(|(a, _)| a.clone()).collect())
    }
    fn launch(&mut self, is: &Issue, raised: Option<Level>) -> Result<String> {
        self.lifted.extend(raised.map(|_| is.id.clone()));
        self.first_launch.get_or_insert(self.secs());
        self.launches += 1;
        let id = is.id.replace("t-", "s");
        let agent = Agent {
            id: id.clone(),
            name: format!("{} {}", is.id, is.title),
            state: "working".into(),
            ..Agent::default()
        };
        self.agents.push((agent, self.now));
        if matches!(self.plans[id[1..].parse::<usize>()?], Plan::Hangs) {
            self.pulses.insert(
                id.clone(),
                Pulse {
                    last: self.now,
                    halt: None,
                    micros: 0,
                    guessed: 0,
                    tokens: 0,
                    context: 157_000,
                    ready: false,
                    ended: false,
                    told: None,
                    running: false,
                },
            );
        }
        if self.slow_launch {
            bail!("claude не ответил за 120 с");
        }
        Ok(id)
    }
    fn pulse(&mut self, session: &str) -> Option<Pulse> {
        self.keep.clone().or_else(|| self.pulses.get(session).cloned())
    }
    fn landed(&mut self, _: &str) -> Result<bool> {
        Ok(!self.lost)
    }
    fn prepare(&mut self, issue: &Issue) -> Result<()> {
        self.prepared.push((issue.id.clone(), self.retired.len()));
        Ok(())
    }
    fn saved(&mut self, _: &str) -> Option<(u64, bool)> {
        let secs = self.secs();
        let mark = self.saves.iter().rfind(|(at, _)| *at <= secs).map_or(0, |(_, mark)| *mark);
        Some((mark, mark < 2))
    }
    fn trial(&mut self, issue: &Issue) {
        self.trying.push(issue.id.clone());
    }
    fn tried(&mut self) -> Vec<(String, Tried)> {
        let ids = std::mem::take(&mut self.trying);
        ids.into_iter().map(|id| (id, Some(self.trials.remove(0)))).collect()
    }
    fn check(&mut self, is: &Issue, _: Vec<String>, hold: bool, mine: bool) {
        self.by_person.extend(mine.then(|| is.id.clone()));
        if hold {
            self.held.push(is.id.clone());
        } else {
            self.checking.push(is.id.clone());
        }
        self.edited = false;
        self.checks += 1;
        self.checks_at.push(self.secs());
    }
    fn merge(&mut self, issue: &str, _: bool) {
        assert!(!self.edited, "вливают не то, что проверили");
        self.held.retain(|i| i != issue);
        self.checking.push(issue.to_owned());
        self.merges_at.push(self.secs());
        if self.joined {
            self.pulses.values_mut().for_each(|p| (p.ready, p.ended, p.told) = (false, false, Some(self.now)));
        }
    }
    fn drop_check(&mut self, issue: &str) {
        self.held.retain(|i| i != issue);
        self.dropped.push(issue.to_owned());
    }
    fn changed(&mut self, _: &str) -> Result<bool> {
        Ok(self.edited)
    }
    fn checked(&mut self) -> Vec<(String, Result<(), Flaw>)> {
        let gone = |i| (i, Err(Flaw::Failed { error: "остановлена".into() }));
        let mut done: Vec<_> = std::mem::take(&mut self.dropped).into_iter().map(gone).collect();
        for issue in std::mem::take(&mut self.checking) {
            let flaw = if self.flaws.is_empty() { None } else { Some(self.flaws.remove(0)) };
            if flaw.is_none() {
                self.issues.iter_mut().filter(|i| i.id == issue).for_each(|i| i.status = Status::Closed);
                self.calls.extend(self.unsent.then(|| "ветка rel не отправлена".into()));
            }
            done.push((issue, flaw.map_or(Ok(()), Err)));
        }
        done
    }
    fn plan(&mut self, issue: &Issue, before: &bdvr::plan::Plan) {
        self.drafting.push(issue.id.clone());
        self.replanned.push(before.clone());
    }
    fn planned(&mut self) -> Vec<(String, Result<Vec<String>, String>)> {
        std::mem::take(&mut self.drafting).into_iter().map(|id| (id, self.drafts.remove(0))).collect()
    }
    fn calls(&mut self) -> Vec<String> {
        std::mem::take(&mut self.calls)
    }
    fn end(&mut self, may_start: bool) -> End {
        self.starts.push(may_start);
        assert!(self.issues.iter().all(Issue::closed), "целое проверяют, когда всё сделано");
        self.calls.extend(self.unsent.then(|| "ветка develop не отправлена".into()));
        let end = if self.ends.is_empty() { End::Done } else { self.ends.remove(0) };
        if end == End::More && self.reopens {
            self.issues[0].status = Status::Open;
        } else if end == End::More {
            let id = format!("t-{}", self.issues.len());
            self.issues.push(
                serde_json::from_value(
                    json!({"id": id, "status": "open", "title": "ошибка", "acceptance_criteria": "готово"}),
                )
                .unwrap(),
            );
            self.plans.push(Plan::Ready);
            // Сразу после этого bd не отвечает: прежний список не должен начать проверку заново.
            self.tasks_fail = self.secs()..self.secs() + 60;
        }
        end
    }
    fn delays(&mut self, delays: &[Delay]) -> Result<()> {
        self.delays.push(delays.to_vec());
        Ok(())
    }
    fn last_limits(&mut self) -> Option<Limits> {
        self.last_limits.clone()
    }
    fn ask_limits(&mut self) {
        assert_eq!(self.asked.len(), self.answered, "два запроса лимитов сразу");
        self.asked.push(self.secs());
    }
    fn limits(&mut self) -> Option<Result<Limits>> {
        let at = *self.asked.get(self.answered)?;
        if self.secs() - at < self.usage_takes {
            return None;
        }
        self.answered += 1;
        let failed = self.usage_fails_from.is_some_and(|from| self.answered >= from);
        Some(if failed { Err(anyhow!("claude не ответила за 300 с")) } else { Ok(self.limits.clone()) })
    }
    fn spare(&mut self, issue: Option<&str>, _model: Option<&str>, _week_limit: u32) {
        if !self.spare.is_empty() {
            let text = bdvr::words::spare(&self.spare);
            self.say(issue, &text);
        }
    }
    fn question(&mut self, issue: &str) -> Result<Option<String>> {
        Ok(self.questions.get(issue).cloned())
    }
    fn touched(&mut self, _: &Issue) -> Result<Past> {
        self.looks += 1;
        self.past.clone().ok_or_else(|| anyhow!("git молчит"))
    }
    fn answer(&mut self, issue: &str, text: &str) -> Result<()> {
        self.questions.remove(issue);
        self.answers.push(text.to_owned());
        Ok(())
    }
    fn size(&mut self, is: &Issue) {
        self.sized.push(is.id.clone());
        let rated = self.issues.iter_mut().filter(|i| i.id == is.id);
        rated.for_each(|i| i.labels.extend(self.grade.map(str::to_owned)));
    }
    fn split(&mut self, issue: &str) -> Result<Parted> {
        self.parted.push(issue.to_owned());
        if self.stuck > 0 {
            self.stuck -= 1;
            self.issues[0].status = Status::Deferred;
            self.issues[0].labels = vec!["splitting:12345678".into()];
            bail!("bd молчит");
        }
        self.issues[0].status = Status::Open;
        self.issues[0].labels.clear();
        let ids = match &self.parts {
            Ok(ids) => ids.clone(),
            Err(why) => return Ok(Parted::Whole((*why).to_owned())),
        };
        self.issues.retain(|is| !ids.contains(&is.id.as_str()));
        for id in &ids {
            let part = json!({"id": id, "status": "open", "title": "часть", "description": "- [ ] а"});
            self.issues.push(serde_json::from_value(part)?);
        }
        let ids = ids.into_iter().map(str::to_owned).collect();
        Ok(Parted::Into(ids))
    }
    fn chosen(&self, _: &Issue, _: &str) -> Option<String> {
        self.chosen.map(str::to_owned)
    }
    fn model(&self, is: &Issue, _: Option<Level>) -> Option<String> {
        match self.hidden {
            None => Some("opus".into()),
            Some(model) => self.sized.contains(&is.id).then(|| model.into()),
        }
    }
    fn started(&mut self, _: &str, _: &str) -> Result<()> {
        Ok(())
    }
    fn away(&self) -> HashSet<String> {
        self.away.clone()
    }
    fn former(&mut self, _: Timestamp) -> Result<HashMap<String, (String, Timestamp)>> {
        Ok(self.former.clone())
    }
    fn running(&mut self, _: &Agent) -> Result<bool> {
        if self.ps_fails {
            bail!("ps не отвечает");
        }
        Ok(self.busy)
    }
    fn replaced(&self) -> bool {
        self.replaced
    }
    fn keep_awake(&mut self, on: bool) {
        self.awake = on;
        self.stayed_awake |= on;
    }
    fn habits(&self) -> Habits {
        self.habits
    }
    fn on_battery(&mut self) -> Option<bool> {
        self.battery.as_ref().map(|secs| secs.contains(&self.secs()))
    }
    fn demands(&mut self) -> Result<Vec<(i64, Demand)>> {
        let secs = self.secs();
        Ok(self.demands.iter().filter(|(at, _)| *at <= secs).cloned().collect())
    }
    fn dropped_before(&mut self) -> Result<BTreeSet<String>> {
        Ok(self.remembered.clone())
    }
    fn forget_dropped(&mut self, issue: &str) -> Result<()> {
        self.remembered.remove(issue);
        Ok(())
    }
    fn settle(&mut self, demand: i64) -> Result<()> {
        self.demands.retain(|(id, _)| *id != demand);
        Ok(())
    }
    fn finished(&mut self, issue: &str, session: Option<&str>) -> Result<()> {
        if let Some(session) = session {
            assert!(self.agents.iter().any(|(a, _)| a.id == session), "итог снимается до закрытия сессии");
        }
        self.finished.push(issue.to_owned());
        // Как доска: сделанная начинает счёт с нуля.
        self.costs.remove(issue);
        Ok(())
    }
    fn wake(&mut self, issue: &str, session: &str, words: &Words) -> Result<String> {
        self.wakes += 1;
        self.words.push(words.clone());
        // Зависающая и продолженная пишет в тот же журнал слова очереди и снова молчит.
        match self.pulses.get_mut(session).filter(|_| self.plans[session[1..].parse::<usize>().unwrap()] == Plan::Hangs)
        {
            Some(pulse) => pulse.last = self.now,
            None => {
                self.pulses.remove(session);
            }
        }
        if !self.agents.iter().any(|(a, _)| a.id == session) {
            let agent = Agent { id: session.into(), name: issue.into(), ..Agent::default() };
            self.agents.push((agent, self.now));
        }
        let now = self.now;
        for (a, since) in self.agents.iter_mut().filter(|(a, _)| a.id == session) {
            (a.state, *since) = ("working".into(), now);
        }
        Ok(session.to_owned())
    }
    /// Новая сессия задачи t-0 — «r0»: от прежней отличается только буквой.
    fn renew(
        &mut self,
        issue: &Issue,
        old: &str,
        words: &Words,
        flaw: Option<&Flaw>,
        raised: Option<&Raise>,
    ) -> Result<String> {
        self.raised.extend(raised.cloned());
        self.renewed.push((old.to_owned(), words.clone(), flaw.cloned()));
        self.retire(old)?;
        let id = issue.id.replace("t-", "r");
        let agent = Agent { id: id.clone(), name: issue.id.clone(), state: "working".into(), ..Agent::default() };
        self.agents.push((agent, self.now));
        if self.slow_launch {
            bail!("claude не ответил за 120 с");
        }
        Ok(id)
    }
    fn retire(&mut self, session: &str) -> Result<()> {
        self.agents.retain(|(a, _)| a.id != session);
        self.retired.push(session.to_owned());
        Ok(())
    }
    fn guarded(&mut self, agent: &Agent) -> Result<bool> {
        if self.ps_fails {
            bail!("ps упал");
        }
        let Some((secs, finds)) = self.guard else { return Ok(false) };
        let secs_now = self.secs();
        let pulse = self.pulses.get_mut(&agent.id).unwrap();
        if self.checks > 0 && std::mem::take(&mut self.noted) {
            (pulse.ready, pulse.last, self.edited) = (false, self.now, true);
            self.reports.insert("t-0".into(), handed(secs_now, Handed::Ready));
        }
        if self.now.duration_since(pulse.last).as_secs() < secs {
            if std::mem::take(&mut self.flicker) {
                for (a, since) in self.agents.iter_mut().filter(|(a, _)| a.id == agent.id) {
                    (a.state, *since) = ("working".into(), self.now);
                }
            }
            return Ok(true);
        }
        // Слова проверки попадают в журнал чуть позже, чем она заканчивается.
        if finds {
            // Агент сразу правит найденное.
            (pulse.ready, pulse.last, self.edited) = (false, self.now, true);
            for (a, since) in self.agents.iter_mut().filter(|(a, _)| a.id == agent.id) {
                (a.state, *since) = ("working".into(), self.now);
            }
        }
        self.guard = None;
        Ok(std::mem::take(&mut self.unseen))
    }
    fn overloaded(&mut self) -> Option<Strain> {
        self.strained.iter().any(|r| r.contains(&self.secs())).then_some(self.strain)
    }
    fn free_space(&mut self) -> Option<u64> {
        Some(if self.cramped.contains(&self.secs()) { 1_200_000_000 } else { 100_000_000_000 })
    }
    fn save(&mut self, queue: &Queue) -> Result<()> {
        if queue.jobs.iter().any(|j| matches!(j.words, Words::Decide { .. })) {
            self.demands.extend(self.late.take().map(|demand| (0, demand)));
            if std::mem::take(&mut self.risen) {
                self.issues[0].labels.push("risk:high".into());
            }
        }
        self.reviewed.extend(queue.reviewing.iter().cloned());
        if self.reviews.last().map_or(!queue.reviewing.is_empty(), |last| *last != queue.reviewing) {
            self.reviews.push(queue.reviewing.clone());
        }
        Ok(())
    }
    fn call(&mut self, issue: Option<&str>, why: &str) -> Result<()> {
        self.called.push(format!("{} {why}", issue.unwrap_or("-")));
        self.called_at.push(self.now);
        if self.mute {
            bail!("нет osascript");
        }
        Ok(())
    }
    fn phase(&mut self, issue: &str, at: Timestamp, phase: Phase) {
        self.phases.push((issue.to_owned(), phase, at));
    }
    fn slept(&mut self, from: Timestamp, to: Timestamp) {
        self.sleeps.push((from, to));
    }
    fn say(&mut self, issue: Option<&str>, text: &str) {
        self.said.push(format!("{} {text}", issue.unwrap_or("-")));
    }
}

#[test]
fn finished_set_is_checked_as_a_whole() {
    let mut w = Fake::new(&[Plan::Ready]);
    w.ends = vec![End::Running, End::Running, End::More, End::Running, End::Done];
    let (out, q) = w.run(1);
    assert_eq!((out, q.done, w.launches), (Outcome::Finished, vec!["t-0".to_owned(), "t-1".into()], 2));
    assert!(w.ends.is_empty());

    let mut w = Fake::new(&[Plan::Ready]);
    w.ends = vec![End::Running, End::Stuck("нет Docker".into()), End::Running];
    let mut engine = Engine::new(Queue::new(Target::Project, w.now));
    assert_eq!(driver::run(&mut engine, &mut w, OPT).unwrap(), Outcome::Paused);
    assert_eq!(engine.queue().pause, Some(Pause::Whole { error: "нет Docker".into() }));
    assert_eq!(w.ends.len(), 1, "без человека проверка не повторяется");
    engine.resume();
    assert_eq!(driver::run(&mut engine, &mut w, OPT).unwrap(), Outcome::Finished);
    assert_eq!(w.launches, 1);
}

/// Своя пауза стёрла бы ожидание слова человека, а очередь с задачами позади тут же закончила бы
/// эпик: `end()` звать нельзя. Заменённой программе пауза нужна, чтобы выйти, не трогая причину.
#[test]
fn a_pause_does_not_replace_the_wait_for_a_word_about_the_whole() {
    let waits = [Pause::Whole { error: "влейте сами".into() }, Pause::Closed, Pause::Unmerged { issue: "t-0".into() }];
    let cases =
        waits.iter().flat_map(|wait| [(false, false), (false, true), (true, false), (true, true)].map(|c| (wait, c)));
    for (wait, (ask, replaced)) in cases {
        let mut w = Fake::new(&[Plan::Ready]);
        let (_, mut queue) = w.run(1);
        queue.pause = Some(wait.clone());
        let mut engine = Engine::new(queue);
        w.replaced = replaced;
        w.ends = vec![End::Stuck("конец позвали без слова".into())];
        w.demands = vec![(w.secs() + 1, Demand::Pause), (w.secs() + 7200, Demand::Stop)];
        let out = driver::run(&mut engine, &mut w, Options { ask, stay: true, ..OPT }).unwrap();
        // На новую версию переходят паузой: такая очередь выходит, остальные ждут дальше.
        let left = if replaced { Outcome::Paused } else { Outcome::Stopped };
        assert_eq!((out, engine.queue().pause.as_ref()), (left, Some(wait)), "{wait:?} {replaced}");
        assert_eq!(w.ends.len(), 1, "{wait:?} {replaced}");
    }
}

/// «Пауза» после «Влить», пока идёт полный прогон: его ответ всё равно разбирают, и остановка снова
/// ждёт «Влить», а не «Продолжить».
#[test]
fn a_pause_during_the_final_run_does_not_hide_its_answer() {
    let stuck = Pause::Whole { error: "не уложился".into() };
    for (last, stands, stay, ask) in [
        (End::Stuck("не уложился".into()), stuck.clone(), false, true),
        (End::Stuck("не уложился".into()), stuck.clone(), true, true),
        (End::Stuck("не уложился".into()), stuck.clone(), false, false),
        (End::Stuck("не уложился".into()), stuck, true, false),
        // Нужен новый прогон: ждут слова, а не начинают его.
        (End::Held, Pause::Closed, true, true),
        (End::Held, Pause::Closed, true, false),
        // Заведена задача: закрыто уже не всё, и это обычная пауза.
        (End::More, Pause::User, true, true),
        (End::More, Pause::User, true, false),
    ] {
        let case = format!("{last:?} {stay} {ask}");
        let mut w = Fake::new(&[Plan::Ready]);
        let (_, queue) = w.run(1);
        let mut engine = Engine::new(queue);
        w.ends = vec![End::Running, End::Running, End::Running, last];
        w.demands = vec![(w.secs() + 1, Demand::Pause), (w.secs() + 7200, Demand::Stop)];
        w.starts.clear();
        let out = driver::run(&mut engine, &mut w, Options { ask, stay, ..OPT }).unwrap();
        // Первый вызов начинает прогон, а на паузе новый не начинают.
        assert_eq!(w.starts, [true, false, false, false], "{case}");
        assert_eq!(out, if stay { Outcome::Stopped } else { Outcome::Paused }, "{case}");
        assert_eq!(engine.queue().pause, Some(stands), "{case}");
        assert_eq!((engine.queue().whole, w.launches), (WholeRun::Ran, 1), "{case}");
    }
}

/// Человек завёл задачу и тут же пустил очередь: о конце набора судят по списку, прочитанному после его слова,
/// а не по тому, что прочитан раньше (его обновляют раз в десять секунд).
#[test]
fn the_word_to_go_on_is_answered_by_a_list_read_after_it() {
    let go = Demand::Resume {
        parallel: None,
        ask: None,
        week_limit: None,
        patience: None,
        hours: None,
        budget: None,
        day_budget: None,
        accept: false,
    };
    let whole = Some(Pause::Whole { error: "влейте сами".into() });
    let begin = Demand::Begin { at: None, parallel: 1, alone: false };
    // Пауза до слова, слово, заведена ли перед ним задача, сколько секунд после него `bd` молчит.
    for (pause, word, filed, silent) in [
        (whole.clone(), &go, true, 0),
        (whole.clone(), &go, true, 60),
        (whole.clone(), &go, false, 0),
        (whole, &go, false, 60),
        (Some(Pause::Closed), &go, true, 0),
        (None, &begin, true, 0),
        (None, &begin, false, 0),
    ] {
        let case = format!("{pause:?} {word:?} {filed} {silent}");
        let mut w = Fake::new(&[Plan::Ready, Plan::Ready]);
        let (_, mut queue) = w.run(1);
        let start = w.secs();
        queue.begin = pause.is_none().then(|| w.now + SignedDuration::from_hours(1));
        queue.pause = pause;
        let mut engine = Engine::new(queue);
        w.demands = vec![(start + 1, word.clone())];
        if filed {
            // Задача появляется после того, как очередь прочла список, и до того, как прочла слово.
            w.hand = vec![(start + 1, 1, Status::Open)];
        }
        w.tasks_fail = start + 1..start + 1 + silent;
        w.ends = vec![End::Done];
        w.starts.clear();
        // `end` у подделки падает, если его позвали при незакрытой задаче.
        let out = driver::run(&mut engine, &mut w, Options { stay: true, ..OPT }).unwrap();
        assert_eq!((out, &w.starts[..]), (Outcome::Finished, &[true][..]), "{case}: {:?}", w.said);
        assert_eq!(w.launches, 2 + usize::from(filed), "{case}");
        assert!(w.secs() >= start + silent, "{case}: конец набора решён без списка");
    }
}

/// Пока прогон идёт, пауза — слово самого человека, и звать его не о чем (`docs/waits.md`).
#[test]
fn a_pause_during_the_final_run_calls_nobody_and_lets_a_replaced_program_leave() {
    for replaced in [false, true] {
        let mut w = Fake::new(&[Plan::Ready]);
        let (_, queue) = w.run(1);
        let mut engine = Engine::new(queue);
        w.replaced = replaced;
        w.ends = vec![End::Running; 50];
        w.demands = vec![(w.secs() + 1, Demand::Pause), (w.secs() + 20, Demand::Stop)];
        w.called.clear();
        driver::run(&mut engine, &mut w, Options { stay: true, ..OPT }).unwrap();
        assert_eq!((&engine.queue().pause, engine.queue().whole), (&Some(Pause::Closed), WholeRun::Goes));
        assert!(w.called.is_empty(), "{:?}", w.called);

        w.ends = vec![End::Running, End::Running, End::Running, End::Stuck("не уложился".into())];
        engine.resume();
        w.demands = vec![(w.secs() + 1, Demand::Pause), (w.secs() + 7200, Demand::Stop)];
        let out = driver::run(&mut engine, &mut w, Options { stay: true, ..OPT }).unwrap();
        assert_eq!(out, if replaced { Outcome::Paused } else { Outcome::Stopped });
        assert_eq!(engine.queue().pause, Some(Pause::Whole { error: "не уложился".into() }));
    }
}

/// Задачу прогона закрыли на паузе руками: очередь записывает, ждёт ли готовое «Влить», и сама не вливает.
#[test]
fn work_finished_again_on_a_pause_waits_for_a_word() {
    let mut w = Fake::new(&[Plan::Ready]);
    let (_, mut queue) = w.run(1);
    (queue.pause, queue.whole) = (Some(Pause::User), WholeRun::Ran);
    let mut engine = Engine::new(queue);
    w.ends = vec![End::Held];
    w.demands = vec![(w.secs() + 60, Demand::Stop)];
    w.starts.clear();
    driver::run(&mut engine, &mut w, Options { stay: true, ..OPT }).unwrap();
    assert_eq!((&w.starts[..], &engine.queue().pause), (&[false][..], &Some(Pause::Closed)), "спрашивают один раз");
}

/// Приёмка в конце эпика открыла сделанную задачу снова: вторая её сессия тоже не нужна после сдачи.
#[test]
fn a_task_is_rated_before_the_plan_when_a_rule_depends_on_it() {
    for (kind, grade, sized, launches) in [
        (bdvr::kinds::Kind::Hard, Some("complexity:hard"), 1, 0),
        (bdvr::kinds::Kind::Hard, None, 1, 1),
        (bdvr::kinds::Kind::Bug, None, 0, 1),
    ] {
        let mut w = Fake::new(&[Plan::Ready]);
        w.grade = grade;
        // План ждёт согласия: без этого очередь не кончится.
        w.demands = vec![(4000, Demand::Stop)];
        w.drafts = vec![Ok(["раз", "два", "три"].map(str::to_owned).to_vec())];
        let mut queue = Queue::new(Target::Project, w.now);
        queue.rules.set(kind, bdvr::kinds::Rule { code: true, ..Default::default() });
        driver::run(&mut Engine::new(queue), &mut w, OPT).unwrap();
        assert_eq!((w.sized.len(), w.launches), (sized, launches), "{kind:?} {grade:?}: {:?}", w.said);
    }
}

const SPLITS: Options = Options { patience: Patience { split: true, ..OPT.patience }, ..OPT };

/// Одна готовая задача с семью критериями — больше шести, что помещаются в сессию.
fn big() -> Fake {
    // Второй план — для будущей части.
    let mut w = Fake::new(&[Plan::Ready, Plan::Ready]);
    w.issues.truncate(1);
    w.issues[0].description = "- [ ] к\n".repeat(7);
    w
}

fn part_all(w: &mut Fake, target: Target, opt: Options) -> (Outcome, Queue) {
    let mut engine = Engine::new(Queue::new(target, w.now));
    let out = driver::run(&mut engine, w, opt).unwrap();
    (out, engine.queue().clone())
}

#[test]
fn a_task_too_big_is_split_once_before_it_starts() {
    let mut w = big();
    w.parts = Ok(vec!["t-0", "t-1"]);
    let (out, q) = part_all(&mut w, Target::Project, SPLITS);
    assert_eq!((out, w.launches), (Outcome::Finished, 2), "{:?}", w.said);
    assert_eq!((&w.parted[..], &q.done[..]), (&["t-0".to_owned()][..], &["t-0".to_owned(), "t-1".into()][..]));
    assert!(w.said.iter().any(|s| s.contains("t-0 → t-1")), "{:?}", w.said);
}

#[test]
fn a_task_that_could_not_be_split_goes_whole() {
    let mut w = big();
    let (out, _) = part_all(&mut w, Target::Project, SPLITS);
    assert_eq!((out, w.launches, w.parted.len()), (Outcome::Finished, 1, 1), "{:?}", w.said);
    assert!(w.said.iter().any(|s| s.contains("иду с целой: bd отказал")), "{:?}", w.said);
}

/// Не вышло и вернуть как было: об этом говорят один раз, а пробуют, пока не выйдет.
#[test]
fn a_task_left_hidden_by_a_split_is_put_back_later() {
    let mut w = big();
    w.stuck = 2;
    let (out, _) = part_all(&mut w, Target::Project, SPLITS);
    assert_eq!((out, w.launches, w.parted.len()), (Outcome::Finished, 1, 3), "{:?}", w.said);
    let told = w.called.iter().filter(|c| c.contains("bd молчит")).count();
    assert!(told == 1 && (120..300).contains(&w.secs()), "{told} {}", w.secs());
}

#[test]
fn only_a_big_task_the_queue_has_not_begun_is_split() {
    let none = |mut w: Fake, target, opt, what: &str| {
        w.parts = Ok(vec!["t-0", "t-1"]);
        part_all(&mut w, target, opt);
        assert!(w.parted.is_empty(), "{what}: {:?}", w.said);
    };
    none(big(), Target::Project, OPT, "выключено");
    none(big(), Target::Epic("t-0".into()), SPLITS, "очередь запущена на неё одну");
    let mut small = big();
    small.issues[0].description = "- [ ] к\n".repeat(6);
    none(small, Target::Project, SPLITS, "шесть критериев");
    let mut part = big();
    part.issues[0].labels.push("part:t-9:12345678:2".into());
    none(part, Target::Project, SPLITS, "уже часть");
}

/// У сложной задачи предел — три критерия, а сложность называет только оценка.
#[test]
fn a_task_is_rated_before_it_is_split() {
    let mut w = big();
    w.issues[0].description = "- [ ] к\n".repeat(4);
    (w.grade, w.parts) = (Some("complexity:hard"), Ok(vec!["t-0", "t-1"]));
    part_all(&mut w, Target::Project, SPLITS);
    assert_eq!((w.sized.first(), w.parted.len()), (Some(&"t-0".to_owned()), 1), "{:?}", w.said);
}

/// Процесс упал посреди деления: задача спрятана, в наборе её нет, и без доделки она пропала бы.
#[test]
fn a_split_cut_short_is_finished_by_the_next_queue() {
    let mut w = big();
    w.issues[0].status = Status::Deferred;
    w.issues[0].labels.push("splitting:12345678".into());
    w.parts = Ok(vec!["t-0", "t-1"]);
    let (_, q) = part_all(&mut w, Target::Project, SPLITS);
    assert_eq!((w.parted.len(), q.done.len()), (1, 2), "{:?}", w.said);
}

#[test]
fn a_task_done_again_has_its_second_session_closed() {
    let mut w = Fake::new(&[Plan::Ready]);
    // Полный прогон идёт минуты, и список сессий к его концу уже перечитан.
    let mut ends = vec![End::Running; 20];
    ends.push(End::More);
    (w.ends, w.reopens) = (ends, true);
    let (out, q) = w.run(1);
    assert_eq!((out, w.launches, q.done), (Outcome::Finished, 2, vec!["t-0".to_owned()]), "{:?} {:?}", q.pause, w.said);
    assert_eq!((&w.retired[..], w.agents.len()), (&["s0".to_owned(), "s0".into()][..], 0), "{:?}", w.said);
    assert_eq!(w.finished.len(), 2);
}

/// Закрытая сессия уносит с собой идущую проверку безопасности и всё, что та нашла бы.
#[test]
fn work_waits_for_the_security_review_of_its_commit() {
    let waits = |w: &Fake| w.said.iter().filter(|s| s.contains("проверку безопасности")).count();

    let mut w = Fake::new(&[Plan::Ready]);
    w.guard = Some((60, false));
    assert_eq!(w.run(1).0, Outcome::Finished);
    assert!((90..110).contains(&w.secs()), "{}", w.secs());
    assert_eq!((w.checks, w.wakes, waits(&w)), (1, 0, 1));
    // Проверка проекта идёт вместе с проверкой безопасности, а слияние — после обеих.
    let (check, merge) = (w.checks_at[0], w.merges_at[0]);
    assert!(merge - check >= 55, "{check} {merge}");

    // Нашла: агент исправляет и сдаёт снова, и вливается уже исправленное.
    let mut w = Fake::new(&[Plan::Ready]);
    w.guard = Some((60, true));
    assert_eq!(w.run(1).0, Outcome::Finished);
    assert!((120..145).contains(&w.secs()), "{}", w.secs());
    assert_eq!((w.checks, w.wakes), (2, 0), "исправленное проверяют заново");
    assert!(w.said.iter().any(|s| s.contains("её результат отброшен")), "{:?}", w.said);

    // Список держит законченную сессию занятой: её проверку безопасности всё равно ждут.
    let mut w = Fake::new(&[Plan::ReadyBusy]);
    w.guard = Some((180, false));
    assert_eq!(w.run(1).0, Outcome::Finished);
    assert_eq!((w.checks, waits(&w)), (1, 1), "{:?}", w.said);

    // Хук разбудил сессию посреди проверки: ждём той же, второй строки о ней нет.
    let mut w = Fake::new(&[Plan::Ready]);
    (w.guard, w.flicker) = (Some((60, false)), true);
    assert_eq!(w.run(1).0, Outcome::Finished);
    assert_eq!((w.checks, waits(&w)), (1, 1), "{:?}", w.said);

    // Зависшая и неизвестная не держат работу вечно, но и молча её не вливают.
    let late = |w: &Fake| w.said.iter().filter(|s| s.contains("без вас не волью")).count();
    for ps_fails in [false, true] {
        let mut w = Fake::new(&[Plan::Ready]);
        (w.guard, w.ps_fails) = (Some((10 * 3600, false)), ps_fails);
        let (_, queue) = w.run(1);
        assert_unreviewed(&w, &queue);
        assert_eq!((late(&w), waits(&w)), (1, 1));
        assert_eq!(w.said.iter().filter(|s| s.contains("ps упал")).count(), usize::from(ps_fails));
    }
}

/// Проверка нашла дыру и разбудила агента: пока он исправляет, ждать нечего, и так его и называют.
#[test]
fn an_agent_woken_by_the_security_review_is_shown_working() {
    let mut w = Fake::new(&[Plan::Ready]);
    (w.guard, w.unseen) = (Some((60, true)), true);
    assert_eq!(w.run(1).0, Outcome::Finished);
    let phases: Vec<Phase> = w.phases.iter().map(|p| p.1).collect();
    assert_eq!(phases[..3], [Phase::Works, Phase::Checks, Phase::Works], "{:?}", w.phases);
    assert_eq!(w.reviews[..2], [BTreeSet::from(["t-0".to_owned()]), BTreeSet::new()], "{:?}", w.reviews);
}

/// Задача стоит и ждёт согласия: не влита, а чего не проверили, сказано.
fn assert_unreviewed(w: &Fake, queue: &Queue) {
    assert!((300..400).contains(&w.secs()), "{}", w.secs());
    assert_eq!((w.merges_at.len(), &queue.done[..]), (0, &[][..]), "{:?}", w.said);
    let why = &queue.parked[0].why;
    assert!(why.consent() && matches!(why, Why::Check { flaw: Flaw::Unreviewed, .. }), "{why:?}");
}

/// Случай `bdvr-work.5` 26.12.2026: проверка безопасности разбудила сессию, та изменила работу и кончила ход
/// без READY. Очередь не переспрашивала начатое ожидание, и готовое стояло, пока список не списал сессию.
#[test]
fn work_changed_under_a_security_review_is_not_held_past_its_term() {
    let mut w = Fake::new(&[Plan::ReadyBusy]);
    (w.guard, w.noted) = (Some((10 * 3600, false)), true);
    let (_, queue) = w.run(1);
    assert!(w.said.iter().any(|s| s.contains("её результат отброшен")), "{:?}", w.said);
    assert_unreviewed(&w, &queue);
    // Ждали именно проверку безопасности, и очередь это записала.
    assert_eq!(w.reviewed, BTreeSet::from(["t-0".to_owned()]));
}

/// Claude Code показывает сданный ход занятым минуту и дольше: проверке работы это не мешает.
#[test]
fn work_is_checked_while_the_list_still_says_busy() {
    let mut w = Fake::new(&[Plan::ReadyBusy]);
    assert_eq!(w.run(1).0, Outcome::Finished);
    // Сдаёт она на тридцатой секунде.
    let (check, merge) = (w.checks_at[0], w.merges_at[0]);
    assert!(check < 45 && merge - check >= 45, "{check} {merge}");
    assert!(!w.said.iter().any(|s| s.contains("безопасности")), "проверки безопасности и не было: {:?}", w.said);
    // И время с этой секунды идёт проверке, а не агенту.
    let (.., since) = w.phases.iter().find(|(_, phase, _)| *phase == Phase::Checks).unwrap();
    assert_eq!(w.secs() - w.now.duration_since(*since).as_secs(), check, "{:?}", w.phases);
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

/// Случай bdvr-cbk: ход закончен, а команда, ушедшая в фон, ещё 16 минут держала сессию «занятой».
#[test]
fn a_session_kept_busy_by_its_own_command_is_closed_after_the_merge() {
    let mut w = Fake::new(&[Plan::ReadyBusy]);
    assert_eq!(w.run(1).0, Outcome::Finished);
    assert_eq!((&w.retired[..], w.agents.len()), (&["s0".to_owned()][..], 0), "{:?}", w.said);

    // После READY в неё написал человек: разговор не обрываем.
    let mut w = Fake::new(&[Plan::ReadyBusy]);
    w.joined = true;
    assert_eq!(w.run(1).0, Outcome::Finished);
    assert_eq!((w.finished.len(), w.retired.len(), w.agents.len()), (1, 0, 1), "{:?}", w.said);
}

#[test]
fn ready_work_is_merged_by_the_queue() {
    let mut w = Fake::new(&[Plan::Ready; 3]);
    let flaw = Flaw::Accept { what: "- скидка".into(), both: String::new() };
    w.flaws = vec![flaw.clone()];
    let (out, q) = w.run(2);
    assert_eq!((out, q.done.len(), w.launches, w.checks), (Outcome::Finished, 3, 3, 4));
    assert_eq!(w.words, [Words::Fix(flaw)], "непрошедшую исправляет та же сессия");
    assert!(w.said.iter().any(|s| s == "t-0 возвращаю агенту: не прошла приёмка\n- скидка"), "{:?}", w.said);
    assert!(w.agents.is_empty());
}

#[test]
fn continues_a_session_that_stopped_halfway() {
    let mut w = Fake::new(&[Plan::ClosesWhenWoken]);
    let (out, _) = w.run(1);
    assert_eq!((out, w.launches, w.wakes), (Outcome::Finished, 1, 1));
}

#[test]
fn parks_the_task_when_continuing_does_not_help() {
    let mut w = Fake::new(&[Plan::NeverCloses, Plan::Closes]);
    let (out, q) = w.run(1);
    assert_eq!((out, &q.pause), (Outcome::Paused, &Some(Pause::NothingReady)));
    assert_eq!((q.parked("t-0").map(|p| &p.why), q.done.len()), (Some(&Why::Ended), 1), "вторая сделана");
    assert_eq!((w.launches, w.wakes), (2, 2));
    assert!(w.retired.contains(&"s0".into()), "отложенная не держит память");
}

#[test]
fn tells_about_a_dialog_once_and_goes_on_beside_it() {
    let mut w = Fake::new(&[Plan::Asks, Plan::Closes]);
    let (out, q) = w.run(1);
    assert_eq!((out, w.wakes), (Outcome::Finished, 0));
    assert_eq!(q.done, ["t-1", "t-0"], "вторая не ждала ответа");
    assert_eq!(w.said.iter().filter(|s| s.contains("claude attach s0")).count(), 1, "{:?}", w.said);
    assert_eq!(w.retired, ["s1", "s0"], "сессию с открытым диалогом не закрывают");
}

#[test]
fn answer_goes_to_the_session_that_asked() {
    let mut w = Fake::new(&[Plan::Questions, Plan::Closes]);
    w.demands = vec![(1000, Demand::Answer { issue: "t-0".into(), text: "синий".into() })];
    let (out, q) = w.run(1);
    assert_eq!((out, q.done.len()), (Outcome::Finished, 2));
    assert_eq!((w.words, w.answers), (vec![Words::Answer("синий".into())], vec!["синий".to_owned()]));
    assert!(w.said.iter().any(|s| s.contains("спрашивает: синий?")), "{:?}", w.said);
}

/// Вопросы средних задач агент решает сам через столько минут.
fn decides_after(minutes: u32) -> Rules {
    let mut rules = Rules::default();
    rules.set(Kind::Medium, Rule { answer: Some(Answer::After(minutes)), ..Rule::default() });
    rules
}

fn run_with(w: &mut Fake, rules: Rules) -> (Outcome, Queue) {
    let mut engine = Engine::new(Queue::new(Target::Project, w.now));
    engine.call_rules(rules);
    let out = driver::run(&mut engine, w, OPT).unwrap();
    (out, engine.queue().clone())
}

fn told_to_decide(w: &Fake) -> usize {
    w.words.iter().filter(|w| matches!(w, Words::Decide { question, .. } if question.starts_with("синий?"))).count()
}

#[test]
fn a_question_nobody_answers_goes_back_to_its_agent_to_decide() {
    let mut w = Fake::new(&[Plan::Questions]);
    let options = ["синий", "красный"];
    let report: Report = serde_json::from_value(json!({
        "at": w.now, "status": "question", "why": [], "changed": [], "verified": [], "not_verified": [], "question": "синий?", "options": options
    }))
    .unwrap();
    // Варианты пишутся в комментарий вместе с вопросом.
    w.questions.insert("t-0".into(), report.asked());
    w.reports.insert("t-0".into(), report);
    let (out, _) = run_with(&mut w, decides_after(30));
    assert_eq!((out, w.wakes, told_to_decide(&w)), (Outcome::Finished, 1, 1), "{:?}", w.said);
    assert_eq!(w.looks, 1, "git спрашивают один раз на вопрос");
    let [comment] = &w.answers[..] else { panic!("{:?}", w.answers) };
    for part in ["Человек не ответил за 30 минут", "«синий»", "DECISION:", "«Решать вам:»"]
    {
        assert!(comment.contains(part), "{part}: {comment}");
    }
    assert_eq!(told(&w, "агент решит сам"), 1, "{:?}", w.said);
    assert_eq!(told(&w, "Человек не ответил за 30 минут: агент решает сам; он советовал: синий"), 1, "{:?}", w.said);
    let [Decided { issue: Some(issue), case: Case::Answered { question, advised, waited, .. }, .. }] = &w.decided[..]
    else {
        panic!("{:?}", w.decided)
    };
    assert!(issue == "t-0" && question.starts_with("синий?") && *waited >= 1800, "{:?}", w.decided);
    assert_eq!(advised.as_deref(), Some("синий"));
}

#[test]
fn an_answer_of_the_person_wins_up_to_the_last_moment() {
    // Срок наступает где-то здесь: ответ на любой секунде рядом с ним доходит один.
    let mut w = Fake::new(&[Plan::Questions]);
    run_with(&mut w, decides_after(1));
    let over = w.secs();
    let (mut person, mut own) = (0, 0);
    for at in (over - 60..over + 10).step_by(2) {
        let mut w = Fake::new(&[Plan::Questions]);
        w.demands = vec![(at, Demand::Answer { issue: "t-0".into(), text: "красный".into() })];
        let (out, _) = run_with(&mut w, decides_after(1));
        assert_eq!((out, w.wakes, w.words.len(), w.answers.len()), (Outcome::Finished, 1, 1, 1), "{at}: {:?}", w.said);
        match &w.words[0] {
            Words::Answer(text) => person += usize::from(text == "красный" && w.answers == ["красный"]),
            _ => own += 1,
        }
    }
    assert_eq!(person + own, 35);
    assert!(person > 0 && own > 0, "{person} {own}");
}

#[test]
fn an_answer_given_while_the_agent_is_being_told_to_decide_still_wins() {
    let mut w = Fake::new(&[Plan::Questions]);
    w.late = Some(Demand::Answer { issue: "t-0".into(), text: "красный".into() });
    let (out, _) = run_with(&mut w, decides_after(1));
    assert!(w.late.is_none(), "ответ пришёл между решением и побудкой");
    assert_eq!(
        (out, w.words, w.answers),
        (Outcome::Finished, vec![Words::Answer("красный".into())], vec!["красный".into()])
    );
}

#[test]
fn a_task_that_became_risky_before_the_agent_was_told_waits_for_the_person() {
    let mut w = Fake::new(&[Plan::Questions]);
    w.risen = true;
    w.demands = vec![(20_000, Demand::Answer { issue: "t-0".into(), text: "красный".into() })];
    let (out, _) = run_with(&mut w, decides_after(1));
    assert!(!w.risen, "метку поставили между решением и побудкой");
    assert_eq!(
        (out, w.words, w.answers),
        (Outcome::Finished, vec![Words::Answer("красный".into())], vec!["красный".into()])
    );
}

#[test]
fn a_question_decided_at_once_does_not_call_the_person() {
    let mut w = Fake::new(&[Plan::Questions]);
    let (out, _) = run_with(&mut w, decides_after(0));
    assert_eq!((out, told_to_decide(&w)), (Outcome::Finished, 1), "{:?}", w.said);
    assert!(w.called.is_empty(), "{:?}", w.called);
    assert!(w.answers[0].starts_with("По правилу этого вида задач ответа человека не ждут"), "{:?}", w.answers);
}

#[test]
fn a_question_of_a_risky_task_and_one_git_cannot_judge_wait_for_the_person() {
    let moved = Touched { paths: vec!["db/migrations/1.sql".into()], checks: false };
    for past in [Some(Past { touched: moved, ..Past::default() }), None] {
        let mut w = Fake::new(&[Plan::Questions]);
        w.past = past;
        w.demands = vec![(20_000, Demand::Answer { issue: "t-0".into(), text: "красный".into() })];
        let (out, _) = run_with(&mut w, decides_after(30));
        assert_eq!(out, Outcome::Finished, "{:?}", w.said);
        assert_eq!((w.words, w.answers), (vec![Words::Answer("красный".into())], vec!["красный".to_owned()]));
        assert!(w.looks < 400, "не чаще раза в минуту: {}", w.looks);
    }
}

#[test]
fn big_session_gives_its_fixes_to_a_new_one() {
    let flaw = Flaw::Accept { what: "a.rs:1 — ошибка".into(), both: String::new() };
    for slow in [false, true] {
        let mut w = Fake::new(&[Plan::Ready]);
        w.flaws = vec![flaw.clone()];
        let mut engine = Engine::new(Queue::new(Target::Project, w.now));
        w.slow_launch = slow;
        let opt = Options { fresh_above: Some(100_000), ..OPT };
        assert_eq!(driver::run(&mut engine, &mut w, opt).unwrap(), Outcome::Finished, "{:?}", w.said);
        assert_eq!((w.launches, w.wakes), (1, 0));
        assert_eq!(w.renewed, [("s0".to_owned(), Words::Fix(flaw.clone()), None)]);
        assert_eq!(w.retired, ["s0", "r0"], "прежняя закрыта до новой");
        assert_eq!(told(&w, "новая сессия r0 вместо продолжения s0: контекст 157 тыс."), 1, "{:?}", w.said);
    }
}

#[test]
fn a_stronger_model_takes_over_after_the_same_error_twice() {
    let flaw = Flaw::Check { code: Some(1), tail: "нет скидки".into(), minutes: 20, both: String::new() };
    let mut w = Fake::new(&[Plan::Ready]);
    (w.flaws, w.chosen) = (vec![flaw.clone(); 2], Some("sonnet"));
    let (out, q) = w.run(1);
    assert_eq!((out, w.launches, w.wakes), (Outcome::Finished, 1, 1), "{:?}", w.said);
    assert_eq!(w.renewed, [("s0".to_owned(), Words::Fix(flaw.clone()), None)]);
    assert_eq!(w.raised, [Raise { level: Level::Hard, from: "s0".into(), tried: vec![flaw] }]);
    assert_eq!(w.retired, ["s0", "r0"], "прежняя закрыта до новой");
    assert_eq!(told(&w, "sonnet не справился, дальше opus: новая сессия r0 вместо s0"), 1, "{:?}", w.said);
    assert!(q.raised.is_empty(), "сделанной подъём не нужен");
    let [Decided { case: Case::Stronger { level: Level::Hard, from, .. }, .. }] = &w.decided[..] else {
        panic!("{:?}", w.decided)
    };
    assert_eq!(from, "s0");
}

#[test]
fn answer_after_the_session_was_stopped_still_knows_its_context() {
    let mut w = Fake::new(&[Plan::Ready]);
    // Решает человек: сессию останавливают, и её журнал читают уже у отложенной задачи.
    w.flaws = vec![Flaw::UserFiles];
    w.demands = vec![
        (1000, Demand::Answer { issue: "t-0".into(), text: "убрал".into() }),
        (
            1001,
            Demand::Resume {
                parallel: None,
                ask: None,
                week_limit: None,
                patience: None,
                hours: None,
                budget: None,
                day_budget: None,
                accept: false,
            },
        ),
    ];
    let mut engine = Engine::new(Queue::new(Target::Project, w.now));
    let opt = Options { fresh_above: Some(100_000), stay: true, ..OPT };
    assert_eq!(driver::run(&mut engine, &mut w, opt).unwrap(), Outcome::Finished, "{:?}", w.said);
    assert_eq!(w.renewed, [("s0".to_owned(), Words::Answer("убрал".into()), Some(Flaw::UserFiles))]);
}

#[test]
fn answer_left_in_the_comments_is_noticed() {
    let mut w = Fake::new(&[Plan::Questions]);
    let mut engine = Engine::new(Queue::new(Target::Project, w.now));
    w.demands = vec![(600, Demand::Pause)];
    assert_eq!(driver::run(&mut engine, &mut w, OPT).unwrap(), Outcome::Paused);
    w.questions.remove("t-0");
    w.issues[0].comment_count = 2;
    engine.resume();
    assert_eq!(driver::run(&mut engine, &mut w, OPT).unwrap(), Outcome::Finished);
    assert_eq!(w.words, [Words::Hint], "чьи это слова, неизвестно");
}

#[test]
fn night_goes_on_after_the_limit_resets() {
    let mut w = Fake::new(&[Plan::Limited, Plan::Closes]);
    let (out, q) = w.run(1);
    assert_eq!((out, q.done), (Outcome::Finished, vec!["t-0".to_owned(), "t-1".into()]));
    assert_eq!((w.launches, w.words), (2, vec![Words::Halted]));
    assert!(w.now > "2026-12-19T15:00:00Z".parse().unwrap());
    assert!(matches!(w.decided[..], [Decided { issue: None, case: Case::AfterLimit { .. }, .. }]), "{:?}", w.decided);
}

#[test]
fn a_start_by_the_clock_is_a_decision_and_a_word_of_the_person_is_not() {
    for (word, decisions) in [(None, 1), (Some(Demand::Begin { at: None, parallel: 1, alone: false }), 0)] {
        let mut w = Fake::new(&[Plan::Closes]);
        w.demands = word.into_iter().map(|word| (600, word)).collect();
        let mut queue = Queue::new(Target::Project, w.now);
        queue.begin = Some(w.now + SignedDuration::from_hours(1));
        let mut engine = Engine::new(queue);
        assert_eq!(driver::run(&mut engine, &mut w, OPT).unwrap(), Outcome::Finished, "{:?}", w.said);
        let by_clock = |one: &&Decided| matches!(one.case, Case::ByClock { .. });
        assert_eq!(w.decided.iter().filter(by_clock).count(), decisions, "{:?}", w.decided);
        assert_eq!(engine.queue().begin, None);
    }
}

#[test]
fn limit_of_a_session_on_another_account_does_not_stop_new_tasks() {
    let mut w = Fake::new(&[Plan::Limited, Plan::Closes]);
    w.away.insert("s0".into());
    let (out, q) = w.run(1);
    assert_eq!((out, q.done), (Outcome::Finished, vec!["t-1".to_owned(), "t-0".into()]), "{:?}", w.said);
}

/// Переход на аккаунт с запасом такой сессии не поможет: будят её на прежнем.
#[test]
fn another_account_is_not_advised_for_a_session_of_another_account() {
    for (away, advised) in [(false, true), (true, false)] {
        let mut w = Fake::new(&[Plan::Limited, Plan::Closes]);
        w.spare = vec!["spare".into()];
        if away {
            w.away.insert("s0".into());
        }
        w.run(1);
        let said = w.said.iter().any(|s| s.contains("--account spare"));
        assert_eq!(said, advised, "away: {away}; {:?}", w.said);
    }
}

#[test]
fn what_claude_code_said_about_a_refused_model_reaches_the_feed() {
    let mut w = Fake::new(&[Plan::Refused]);
    w.demands = vec![(3600, Demand::Stop)];
    w.run(1);
    let want = "t-0 Claude Code ответил: There's an issue with the selected model (glm-x).";
    assert_eq!(w.said.iter().filter(|s| *s == want).count(), 1, "{:?}", w.said);
}

#[test]
fn says_when_a_session_goes_quiet_then_gives_its_place() {
    let mut w = Fake::new(&[Plan::Hangs, Plan::Closes]);
    w.demands = vec![(2 * 3600, Demand::Stop)];
    let (out, q) = w.run(1);
    assert_eq!((out, q.done), (Outcome::Stopped, vec!["t-1".to_owned()]));
    let said = |what: &str| w.said.iter().filter(|s| s.contains(what)).count();
    assert_eq!((said("полчаса ничего не пишет"), said("давно ничего не пишет")), (1, 1), "{:?}", w.said);
    assert!(!w.retired.contains(&"s0".into()), "вдруг там долгая команда");
}

#[test]
fn what_the_task_is_doing_is_marked_for_the_breakdown_of_its_time() {
    let mut w = Fake::new(&[Plan::Hangs, Plan::Closes]);
    w.demands = vec![(2 * 3600, Demand::Stop)];
    w.run(1);
    let of: Vec<_> = w.phases.iter().filter(|p| p.0 == "t-0").collect();
    let phases: Vec<Phase> = of.iter().map(|p| p.1).collect();
    // Отмечается только смена: молчит с последней записи журнала, потом место отдают.
    assert_eq!(phases, [Phase::Works, Phase::Silent, Phase::Human], "{of:?}");
    assert!(of[1].2.duration_since(of[0].2) < SignedDuration::from_mins(1), "{of:?}");
    assert!(w.sleeps.is_empty());

    let mut w = Fake::new(&[Plan::Hangs]);
    w.naps = vec![600];
    w.demands = vec![(4500, Demand::Stop)];
    w.run(1);
    let long: Vec<_> = w.sleeps.iter().map(|(from, to)| to.duration_since(*from)).collect();
    assert_eq!(long, [SignedDuration::from_hours(1)]);
}

#[test]
fn sleep_during_a_read_is_not_silence() {
    let mut w = Fake::new(&[Plan::Hangs]);
    w.nap = Some(600);
    w.demands = vec![(4500, Demand::Stop)];
    let (_, q) = w.run(1);
    assert!(!w.said.iter().any(|s| s.contains("ничего не пишет")), "{:?}", w.said);
    assert!(q.stuck.is_empty());
}

#[test]
fn a_hung_read_of_tasks_is_not_sleep() {
    let (words, said, _) = slept_with_a_hung_session(|w| w.hang = Some(120));
    assert_eq!((words, said), (vec![], 0));
}

/// Зависшая сессия и вторая задача; сколько раз продолжали и что сказано в ленте о сне.
fn slept_with_a_hung_session(prepare: impl FnOnce(&mut Fake)) -> (Vec<Words>, usize, Queue) {
    let mut w = Fake::new(&[Plan::Hangs, Plan::Closes]);
    prepare(&mut w);
    w.demands = vec![(15_000, Demand::Stop)];
    let (_, q) = w.run(1);
    let said = w.said.iter().filter(|s| s.contains("после сна компьютера")).count();
    (w.words, said, q)
}

#[test]
fn session_dead_after_sleep_is_stopped_and_continued_and_then_parked_as_usual() {
    for mid_call in [false, true] {
        let (words, said, q) = slept_with_a_hung_session(|w| {
            if mid_call {
                w.nap = Some(600);
            } else {
                w.naps = vec![600];
            }
        });
        assert_eq!((words, said), (vec![Words::Slept], 1), "{mid_call}");
        assert_eq!(q.parked("t-0").map(|p| &p.why), Some(&Why::Silent));
        assert_eq!(q.done, ["t-1"], "остальные идут дальше");
    }
}

#[test]
fn every_new_sleep_gives_one_more_try() {
    let (words, said, _) = slept_with_a_hung_session(|w| w.naps = vec![600, 5_400]);
    assert_eq!((words.len(), said), (2, 2));
}

#[test]
fn shortest_silence_does_not_park_before_the_try_after_sleep() {
    let mut w = Fake::new(&[Plan::Hangs]);
    // Опрос сессий не попадает ровно в десятую минуту после сна.
    (w.naps, w.poll) = (vec![300], Some(13));
    w.demands = vec![(6_000, Demand::Stop)];
    let patience = Patience { silence: 10, ..OPT.patience };
    let mut engine = Engine::new(Queue::new(Target::Project, w.now));
    driver::run(&mut engine, &mut w, Options { patience, ..OPT }).unwrap();
    assert_eq!(w.words, [Words::Slept]);
}

#[test]
fn command_that_runs_or_cannot_be_seen_is_not_cut_after_sleep() {
    for ps_fails in [false, true] {
        let (words, said, _) = slept_with_a_hung_session(|w| {
            w.naps = vec![600];
            (w.busy, w.ps_fails) = (!ps_fails, ps_fails);
        });
        assert_eq!((words, said), (vec![], 0), "{ps_fails}");
    }
}

#[test]
fn dropped_quiet_task_stops_its_session() {
    let mut w = Fake::new(&[Plan::Hangs, Plan::Closes]);
    w.demands = vec![(5400, Demand::Drop { issue: "t-0".into() }), (5400, Demand::Stop)];
    let (_, q) = w.run(1);
    assert!(q.dropped.contains("t-0"));
    assert!(w.retired.contains(&"s0".into()), "убранная задача не тратит дальше: {:?}", w.said);
}

#[test]
fn spent_limit_delays_new_tasks_and_pace_only_when_asked() {
    for (used, pace, starts_at) in [(100.0, false, 3600), (60.0, false, 0), (60.0, true, 1800)] {
        let mut w = Fake::new(&[Plan::Closes]);
        // До конца пятичасового окна час: по времени прошло 80%.
        let resets = w.now + SignedDuration::from_hours(if pace { 4 } else { 1 });
        w.limits = Limits(vec![Window { span: Span::Session, model: None, used, resets }]);
        let mut engine = Engine::new(Queue::new(Target::Project, w.now));
        driver::run(&mut engine, &mut w, Options { pace, ..OPT }).unwrap();
        assert!(w.secs() >= starts_at && (starts_at > 0 || w.secs() < 300), "{used} {pace}: {}", w.secs());
        assert_eq!(w.said.iter().filter(|s| s.contains("лимит")).count(), usize::from(starts_at > 0), "{:?}", w.said);
    }
}

/// bdvr-4kp.1: пока `/usage` отвечает, задача начинается, вливается и начинается следующая; пришедший
/// ответ держит те, что ещё не начаты.
#[test]
fn a_slow_usage_holds_nothing_and_its_answer_holds_the_next_task() {
    for (takes, held) in [(120, false), (10, true)] {
        let mut w = Fake::new(&[Plan::Closes; 2]);
        w.usage_takes = takes;
        let resets = w.now + SignedDuration::from_hours(1);
        w.limits = Limits(vec![Window { span: Span::Session, model: None, used: 100.0, resets }]);
        let (out, _) = w.run(1);
        assert_eq!((out, w.launches), (Outcome::Finished, 2), "{:?}", w.said);
        assert_eq!(w.first_launch, Some(0), "показания ещё нет — запускать можно");
        assert_eq!((w.secs() >= 3600, w.secs() < takes), (held, !held), "{takes}: {}", w.secs());
    }
}

#[test]
fn a_reading_left_by_the_former_run_holds_tasks_until_the_new_one_comes() {
    let mut w = Fake::new(&[Plan::Closes]);
    w.usage_takes = 120;
    let resets = w.now + SignedDuration::from_hours(1);
    w.last_limits = Some(Limits(vec![Window { span: Span::Session, model: None, used: 100.0, resets }]));
    let (out, _) = w.run(1);
    assert_eq!(out, Outcome::Finished, "{:?}", w.said);
    assert!(w.first_launch.is_some_and(|at| (120..150).contains(&at)), "{:?}", w.first_launch);
}

#[test]
fn limits_are_asked_one_at_a_time_and_ten_minutes_apart() {
    for (takes, apart) in [(60, 600), (900, 900)] {
        let mut w = Fake::new(&[Plan::Hangs]);
        w.usage_takes = takes;
        w.demands = vec![(3600, Demand::Stop)];
        w.run(1);
        let gaps: Vec<_> = w.asked.windows(2).map(|p| p[1] - p[0]).collect();
        assert!(gaps.len() >= 2 && gaps.iter().all(|g| (apart..apart + 30).contains(g)), "{takes}: {gaps:?}");
    }
}

#[test]
fn an_unanswered_usage_keeps_the_last_reading_and_is_told_once() {
    let mut w = Fake::new(&[Plan::Closes]);
    w.usage_fails_from = Some(2);
    let resets = w.now + SignedDuration::from_hours(1);
    w.limits = Limits(vec![Window { span: Span::Session, model: None, used: 100.0, resets }]);
    let (out, _) = w.run(1);
    assert_eq!(out, Outcome::Finished, "{:?}", w.said);
    assert!(w.first_launch.is_some_and(|at| at >= 3600), "{:?}", w.first_launch);
    assert!(w.asked.len() > 2, "{:?}", w.asked);
    assert_eq!(told(&w, "лимиты: claude не ответила за 300 с"), 1, "{:?}", w.said);
}

/// Упёрлась в лимит — называет аккаунт с запасом один раз: и когда ждут новые задачи, и когда лимит
/// остановил сессию.
#[test]
fn the_queue_names_the_account_with_room_when_a_limit_stops_it() {
    let told = |w: &Fake| w.said.iter().filter(|s| s.contains("запас есть на аккаунте: work")).count();

    let mut w = Fake::new(&[Plan::Closes]);
    w.spare = vec!["work".into()];
    let resets = w.now + SignedDuration::from_hours(1);
    w.limits = Limits(vec![Window { span: Span::Session, model: None, used: 100.0, resets }]);
    w.run(1);
    assert_eq!(told(&w), 1, "{:?}", w.said);

    let mut w = Fake::new(&[Plan::Limited, Plan::Closes]);
    w.spare = vec!["work".into()];
    w.run(1);
    assert_eq!(told(&w), 1, "{:?}", w.said);
}

/// Случай bdvr-weq.1: очередь перезапустили с `--pace` посреди работы сессии, и READY она не услышала.
#[test]
fn restarted_queue_hears_ready_of_a_former_session_whatever_the_pace() {
    for plan in [Plan::Ready, Plan::ReadyBusy] {
        let mut w = Fake::new(&[plan]);
        let agent =
            Agent { id: "s0".into(), name: "t-0 задача".into(), state: "working".into(), ..Agent::default() };
        w.agents.push((agent, w.now));
        w.former.insert("t-0".into(), ("s0".into(), w.now - SignedDuration::from_mins(3)));
        w.guard = Some((60, false));
        let resets = w.now + SignedDuration::from_hours(4);
        w.limits = Limits(vec![Window { span: Span::Session, model: None, used: 60.0, resets }]);
        let mut engine = Engine::new(Queue::new(Target::Project, w.now));
        let out = driver::run(&mut engine, &mut w, Options { pace: true, ..OPT }).unwrap();
        assert_eq!((out, w.launches, w.wakes, w.checks), (Outcome::Finished, 0, 0, 1), "{:?}", w.said);
        assert!((90..1800).contains(&w.secs()), "проверку безопасности ждут, а темп — нет: {}", w.secs());
        assert_eq!(w.finished, ["t-0"]);
    }
}

/// Предел расходов исчерпан раньше, чем прежняя сессия сказала READY: `run` её дожидается.
#[test]
fn spent_budget_does_not_leave_a_former_session_unheard() {
    for (plan, merged) in [(Plan::Ready, 1), (Plan::NeverCloses, 0), (Plan::Hangs, 0)] {
        let mut w = Fake::new(&[plan, Plan::Ready]);
        let agent =
            Agent { id: "s0".into(), name: "t-0 задача".into(), state: "working".into(), ..Agent::default() };
        w.agents.push((agent, w.now));
        w.former.insert("t-0".into(), ("s0".into(), w.now - SignedDuration::from_mins(3)));
        let mut queue = Queue::new(Target::Project, w.now);
        queue.budget = Some(0);
        let mut engine = Engine::new(queue);
        let out = driver::run(&mut engine, &mut w, OPT).unwrap();
        assert_eq!((out, w.launches, w.checks), (Outcome::Paused, 0, merged), "{:?}", w.said);
        assert_eq!(engine.queue().done.len(), merged);
        assert!(matches!(engine.queue().pause, Some(Pause::Budget { .. })));
        assert!(w.secs() < 2 * 3600, "молчащую вечно не ждут: {}", w.secs());
    }
}

/// Список сессий не прочитался: это не значит, что прежней сессии нет.
#[test]
fn unread_session_list_does_not_end_the_wait_for_a_former_session() {
    // Посреди ожидания, с самого запуска и до конца; последней READY уже не услышать.
    for (unlisted, plan, merged) in [(10..20, Plan::Ready, 1), (0..20, Plan::Ready, 1), (10..i64::MAX, Plan::Hangs, 0)]
    {
        let mut w = Fake::new(&[plan, Plan::Ready]);
        w.unlisted = unlisted.clone();
        let agent =
            Agent { id: "s0".into(), name: "t-0 задача".into(), state: "working".into(), ..Agent::default() };
        w.agents.push((agent, w.now));
        w.former.insert("t-0".into(), ("s0".into(), w.now - SignedDuration::from_mins(3)));
        let mut engine = Engine::new(Queue::new(Target::Project, w.now));
        engine.pause();
        let out = driver::run(&mut engine, &mut w, OPT).unwrap();
        assert_eq!((out, w.launches, w.checks), (Outcome::Paused, 0, merged), "{unlisted:?}: {:?}", w.said);
        assert!(w.secs() < 2 * 3600, "вечно не ждут: {}", w.secs());
    }
}

#[test]
fn stopped_dolt_server_is_started_once_and_the_queue_goes_on() {
    let mut w = Fake::new(&[Plan::Closes; 2]);
    w.dolt_down = 20..3600;
    let (out, q) = w.run(1);
    assert_eq!((out, q.done.len()), (Outcome::Finished, 2));
    assert_eq!(w.dolt_starts.len(), 1, "{:?}", w.dolt_starts);
    let dolt: Vec<_> = w.said.iter().filter(|s| s.contains("Dolt")).collect();
    assert!(dolt.len() == 1 && dolt[0].contains(words::DOLT_RAISED), "{:?}", w.said);
}

#[test]
fn dolt_server_that_does_not_start_is_told_once_and_tried_again_rarely() {
    for stuck in [true, false] {
        let mut w = Fake::new(&[Plan::Closes; 2]);
        // Без `stuck` запуск удаётся, а сервер всё равно не отвечает.
        w.dolt_down = 20..1000;
        w.dolt_stuck = stuck;
        if !stuck {
            w.dolt_deaf = true;
        }
        let (out, q) = w.run(1);
        assert_eq!((out, q.done.len()), (Outcome::Finished, 2));
        assert!(w.dolt_starts.len() > 2, "{:?}", w.dolt_starts);
        assert!(w.dolt_starts.windows(2).all(|p| p[1] - p[0] >= 300), "{:?}", w.dolt_starts);
        let reason = if stuck { "порт занят" } else { "connection refused" };
        let told: Vec<_> = w.said.iter().filter(|s| s.contains("Dolt")).collect();
        assert_eq!(told.len(), 1, "причина один раз: {told:?}");
        assert!(told[0].contains(reason) && told[0].contains("bd dolt start"), "{told:?}");
        assert!(!w.said.iter().any(|s| s.starts_with("dial tcp")), "{:?}", w.said);
    }
}

#[test]
fn queue_that_cannot_start_the_dolt_server_does_not_promise_to_wait() {
    let mut w = Fake::new(&[Plan::Closes]);
    (w.dolt_down, w.dolt_stuck) = (0..1000, true);
    let mut engine = Engine::new(Queue::new(Target::Project, w.now));
    let why = driver::run(&mut engine, &mut w, OPT).unwrap_err().to_string();
    assert!(why.contains("порт занят") && why.contains("bd dolt start"), "{why}");
    assert!(why.contains("очередь не запущена") && !why.contains("Жду"), "{why}");
}

#[test]
fn failed_reading_does_not_end_the_queue() {
    let mut w = Fake::new(&[Plan::Closes; 2]);
    w.tasks_fail = 20..200;
    let (out, q) = w.run(1);
    assert_eq!((out, q.done.len()), (Outcome::Finished, 2));
    assert_eq!(w.said.iter().filter(|s| s.contains("bd не отвечает")).count(), 1, "{:?}", w.said);
}

#[test]
fn session_of_a_failed_launch_is_found() {
    let mut w = Fake::new(&[Plan::Closes]);
    w.slow_launch = true;
    let (out, _) = w.run(1);
    assert_eq!((out, w.launches), (Outcome::Finished, 1), "{:?}", w.said);
}

#[test]
fn paused_queue_waits_for_the_word_and_lets_the_computer_sleep() {
    let mut w = Fake::new(&[Plan::Closes; 2]);
    w.demands = vec![
        (10, Demand::Pause),
        (
            5000,
            Demand::Resume {
                parallel: Some(2),
                ask: None,
                week_limit: None,
                patience: None,
                hours: None,
                budget: None,
                day_budget: None,
                accept: false,
            },
        ),
    ];
    let mut engine = Engine::new(Queue::new(Target::Project, w.now));
    let out = driver::run(&mut engine, &mut w, Options { stay: true, ..OPT }).unwrap();
    assert_eq!((out, engine.queue().done.len()), (Outcome::Finished, 2));
    assert!(w.secs() > 5000, "{:?}", w.said);

    let mut w = Fake::new(&[Plan::Questions]);
    w.demands = vec![(900, Demand::Stop)];
    assert_eq!(w.run(1).0, Outcome::Stopped);
    assert!(!w.awake, "ждём только человека: компьютер может спать");
}

#[test]
fn a_spent_budget_is_told_and_a_new_one_goes_on() {
    let mut w = Fake::new(&[Plan::Closes; 2]);
    let mut queue = Queue::new(Target::Project, w.now);
    queue.budget = Some(1_000_000);
    let mut engine = Engine::new(queue);
    let out = driver::run(&mut engine, &mut w, OPT).unwrap();
    assert_eq!((out, engine.queue().done.len(), w.launches), (Outcome::Paused, 1, 1));
    let line = "предел расходов: $1.00 из $1.00 — новых задач не беру; продолжить: bdvr resume --budget …";
    assert!(w.said.iter().any(|s| s.ends_with(line)), "{:?}", w.said);

    w.demands = vec![(
        0,
        Demand::Resume {
            parallel: None,
            ask: None,
            week_limit: None,
            patience: None,
            hours: None,
            budget: Some(5),
            day_budget: None,
            accept: false,
        },
    )];
    let out = driver::run(&mut engine, &mut w, OPT).unwrap();
    assert_eq!((out, engine.queue().done.len()), (Outcome::Finished, 2));
}

#[test]
fn unread_spend_starts_nothing_under_a_budget() {
    let mut w = Fake::new(&[Plan::Closes]);
    w.spent_fails = true;
    w.demands = vec![(900, Demand::Stop)];
    let mut queue = Queue::new(Target::Project, w.now);
    queue.day_budget = Some(1_000_000);
    let out = driver::run(&mut Engine::new(queue), &mut w, OPT).unwrap();
    assert_eq!((out, w.launches), (Outcome::Stopped, 0), "{:?}", w.said);
}

#[test]
fn does_not_start_blind() {
    let mut w = Fake::new(&[Plan::Closes]);
    w.list_fails = true;
    let mut engine = Engine::new(Queue::new(Target::Project, w.now));
    assert!(driver::run(&mut engine, &mut w, OPT).is_err());
    assert_eq!(w.launches, 0);
}

/// Сколько раз в ленте сказано о `what`.
fn told(w: &Fake, what: &str) -> usize {
    w.said.iter().filter(|s| s.contains(what)).count()
}

#[test]
fn unlisted_sessions_are_waited_for_and_said_once() {
    // И при старте, и посреди работы.
    for blind in [0..60, 10..100] {
        let mut w = Fake::new(&[Plan::Closes; 2]);
        w.unlisted = blind.clone();
        let (out, q) = w.run(1);
        assert_eq!((out, q.done.len(), w.launches), (Outcome::Finished, 2, 2), "{blind:?}: {:?}", w.said);
        assert_eq!(told(&w, "список сессий недоступен"), 1, "{:?}", w.said);
        assert!(blind.start > 0 || w.first_launch >= Some(blind.end), "{:?}", w.first_launch);
    }
}

#[test]
fn empty_task_list_does_not_finish_the_queue() {
    let mut w = Fake::new(&[Plan::Closes; 2]);
    w.no_tasks = 10..100;
    let (out, q) = w.run(1);
    assert_eq!((out, q.done.len(), w.launches), (Outcome::Finished, 2, 2), "{:?}", w.said);
    assert!(w.secs() >= 100, "{:?}", w.said);
    assert_eq!(told(&w, "bd list вернул пусто"), 1, "{:?}", w.said);
}

#[test]
fn queue_with_work_does_not_start_on_an_empty_task_list() {
    let mut w = Fake::new(&[Plan::Closes]);
    w.no_tasks = 0..60;
    let mut queue = Queue::new(Target::Project, w.now);
    queue.done.push("t-9".into());
    let e = driver::run(&mut Engine::new(queue), &mut w, OPT).unwrap_err();
    assert!(e.to_string().contains("bd list вернул пусто"), "{e}");
}

#[test]
fn week_limit_holds_new_tasks_of_the_week_window_only() {
    let cases = [
        (Span::Week, None, 84.0, 0),
        (Span::Week, None, 85.0, 3600),
        (Span::Week, Some("Opus"), 90.0, 3600),
        (Span::Week, Some("Fable"), 100.0, 0),
        (Span::Session, None, 98.0, 0),
    ];
    for (span, model, used, starts_at) in cases {
        let mut w = Fake::new(&[Plan::Closes]);
        let resets = w.now + SignedDuration::from_hours(1);
        w.limits = Limits(vec![Window { span, model: model.map(str::to_owned), used, resets }]);
        let (out, q) = w.run(1);
        assert_eq!((out, q.done.len()), (Outcome::Finished, 1), "{:?}", w.said);
        let first = w.first_launch.unwrap();
        assert!(first >= starts_at && (starts_at > 0 || first < 300), "{span:?} {model:?} {used}: {first}");
        let hint = "bdvr config set queue.week_limit <N>, затем bdvr resume";
        assert_eq!(told(&w, hint), usize::from(starts_at > 0), "{:?}", w.said);
        if starts_at > 0 {
            assert_eq!(told(&w, &format!("потрачено {used}%, предел 85%, сброс ")), 1, "{:?}", w.said);
        }
    }
}

#[test]
fn delays_are_written_when_they_change_and_emptied_when_nothing_waits() {
    let mut w = Fake::new(&[Plan::Closes; 2]);
    let resets = w.now + SignedDuration::from_hours(1);
    let window = Window { span: Span::Week, model: None, used: 90.0, resets };
    w.limits = Limits(vec![window.clone()]);
    let (out, _) = w.run(1);
    assert_eq!(out, Outcome::Finished, "{:?}", w.said);
    let until = resets + SignedDuration::from_mins(1);
    let waits = Delay { why: Reason::WeekLimit { window, limit: 85, until }, tasks: vec!["t-0".into(), "t-1".into()] };
    // Пустая на старте, одна на весь час ожидания и пустая, когда предел отпустил.
    assert_eq!(w.delays, [vec![], vec![waits], vec![]]);
}

/// Вне часов: одна строка в ленте на срок, задержка со временем, компьютер не засыпает, оценки не платные.
#[test]
fn outside_its_hours_the_queue_says_when_it_goes_on() {
    let mut w = Fake::new(&[Plan::Closes; 2]);
    let open = w.now.to_zoned_datetime(TimeZone::UTC).hour() + 2;
    let hours: Week = format!("{open}-{}", open + 1).parse().unwrap();
    let until = Week::closed_until(hours, w.now, &TimeZone::UTC).unwrap();
    let mut engine = Engine::new(Queue::new(Target::Project, w.now));

    let out = driver::run(&mut engine, &mut w, Options { hours, ..OPT }).unwrap();

    assert_eq!((out, engine.queue().done.len()), (Outcome::Finished, 2), "{:?}", w.said);
    let waits = Delay { why: Reason::Hours { until }, tasks: vec!["t-0".into(), "t-1".into()] };
    assert_eq!(w.delays, [vec![], vec![waits], vec![]]);
    assert_eq!(told(&w, &words::off_hours(until)), 1, "{:?}", w.said);
    assert!(w.first_launch.is_some_and(|at| (7200..7500).contains(&at)), "{:?}", w.first_launch);
}

/// Без розетки: новых задач нет, вернулась — берутся в той же очереди, сказано об этом один раз.
#[test]
fn without_a_socket_the_queue_waits_and_goes_on_by_itself() {
    let run = |plugged, battery| {
        let mut w = Fake::new(&[Plan::Closes; 2]);
        w.habits.plugged = plugged;
        w.battery = battery;
        assert_eq!(w.run(1).0, Outcome::Finished, "{:?}", w.said);
        w
    };
    let w = run(true, Some(0..3600));
    assert!(w.first_launch.is_some_and(|at| (3600..3700).contains(&at)), "{:?}", w.first_launch);
    let waits = Delay { why: Reason::Unplugged, tasks: vec!["t-0".into(), "t-1".into()] };
    assert_eq!(w.delays, [vec![], vec![waits], vec![]]);
    assert_eq!(told(&w, words::UNPLUGGED), 1, "{:?}", w.said);

    assert!(run(false, Some(0..3600)).first_launch.is_some_and(|at| at < 60), "не просили");
    let unknown = run(true, None);
    assert!(unknown.first_launch.is_some_and(|at| at < 60), "не узнать — не мешает");
    assert_eq!(told(&unknown, words::POWER_UNKNOWN), 1, "{:?}", unknown.said);
}

/// Вопросы ночи: звонка нет, вперёд идёт задача без остановок, утром зов один; беда зовёт и ночью.
#[test]
fn questions_of_the_night_come_together_in_the_morning() {
    let night = |hold| {
        let mut w = Fake::new(&[Plan::Questions, Plan::Questions, Plan::NeverCloses, Plan::Closes]);
        // Старт в 12:00 UTC, человек — с 14:00.
        w.habits = Habits { hold, present: "14-23".parse().unwrap(), ..Habits::default() };
        w.demands = vec![(9000, Demand::Stop)];
        let mut engine = Engine::new(Queue::new(Target::Project, w.now));
        driver::run(&mut engine, &mut w, Options { stay: true, ..OPT }).unwrap();
        w
    };
    let w = night(true);
    let morning: Timestamp = "2026-12-19T14:00:00Z".parse().unwrap();
    let (early, late): (Vec<_>, Vec<_>) = w.called.iter().zip(&w.called_at).partition(|(_, at)| **at < morning);
    let early: Vec<_> = early.into_iter().map(|(what, _)| what.as_str()).collect();
    assert_eq!(early[0], "t-2 раз за разом заканчивает, а задача открыта", "{:?}", w.called);
    assert!(!early.iter().any(|what| what.contains("t-0") || what.contains("t-1")), "{early:?}");
    let [(one, _)] = late.as_slice() else { panic!("утром один зов: {:?}", w.called) };
    assert!(one.starts_with("- пока вас не было, накопилось вопросов: 2 — t-0, t-1"), "{one}");

    let plain = night(false);
    assert!(plain.called_at.iter().all(|at| *at < morning), "{:?}", plain.called);
    assert!(plain.called.iter().any(|what| what.starts_with("t-0 ")), "{:?}", plain.called);
}

/// Не давать уснуть — выключается.
#[test]
fn the_computer_may_sleep_when_told_so() {
    let mut w = Fake::new(&[Plan::Closes]);
    w.habits.awake = false;
    w.run(1);
    assert!(!w.stayed_awake);
    let mut w = Fake::new(&[Plan::Closes]);
    w.run(1);
    assert!(w.stayed_awake);
}

/// Новые часы доходят до идущей очереди с `resume`.
#[test]
fn a_running_queue_hears_new_hours() {
    let mut w = Fake::new(&[Plan::Closes]);
    let open = w.now.to_zoned_datetime(TimeZone::UTC).hour() + 2;
    let hours: Week = format!("{open}-{}", open + 1).parse().unwrap();
    w.demands = vec![(
        600,
        Demand::Resume {
            parallel: None,
            ask: None,
            week_limit: None,
            patience: None,
            hours: Some(Week::ALWAYS),
            budget: None,
            day_budget: None,
            accept: false,
        },
    )];
    let mut engine = Engine::new(Queue::new(Target::Project, w.now));
    assert_eq!(driver::run(&mut engine, &mut w, Options { hours, ..OPT }).unwrap(), Outcome::Finished);
    let first = w.first_launch.unwrap();
    assert!((600..900).contains(&first), "{first}");
}

#[test]
fn delays_name_the_full_disk_and_a_session_of_someone_else() {
    let mut w = Fake::new(&[Plan::Closes; 2]);
    w.cramped = 0..600;
    let _ = w.run(1);
    let disk = Reason::Disk { free: 1_200_000_000, need: 5_000_000_000 };
    let both = vec!["t-0".to_owned(), "t-1".to_owned()];
    assert_eq!(w.delays, [vec![], vec![Delay { why: disk, tasks: both }], vec![]]);

    let mut w = Fake::new(&[Plan::Hangs]);
    let other: Agent = serde_json::from_value(json!({"id": "x0", "name": "t-0 задача", "state": "working"})).unwrap();
    w.agents.push((other, w.now));
    w.demands = vec![(60, Demand::Stop)];
    let mut engine = Engine::new(Queue::new(Target::Project, w.now));
    driver::run(&mut engine, &mut w, OPT).unwrap();
    let session = Delay { why: Reason::Session { session: "x0".into() }, tasks: vec!["t-0".into()] };
    assert_eq!(w.delays, [vec![], vec![session]]);
}

#[test]
fn an_overloaded_computer_delays_tasks_and_is_named_once() {
    let mut w = Fake::new(&[Plan::Closes; 2]);
    // Двадцать секунд просвета хватает начать одну задачу, а период перегрузки они не кончают.
    w.strained = vec![0..300, 320..600];
    let (out, _) = w.run(1);
    assert_eq!(out, Outcome::Finished, "{:?}", w.said);
    let waits = |tasks: &[&str]| {
        let tasks = tasks.iter().map(ToString::to_string).collect();
        vec![Delay { why: Reason::Machine { strain: Strain::Memory }, tasks }]
    };
    // Пока идёт t-0, задача t-1 ждёт места, а не компьютера.
    assert_eq!(w.delays, [vec![], waits(&["t-0", "t-1"]), vec![], waits(&["t-1"]), vec![]]);
    assert_eq!(told(&w, &words::strained(Strain::Memory)), 1, "{:?}", w.said);
    assert!(w.first_launch.is_some_and(|at| (300..320).contains(&at)), "{:?}", w.first_launch);
}

#[test]
fn a_busy_processor_leaves_one_session_at_work() {
    let mut w = Fake::new(&[Plan::Closes; 3]);
    w.strained.push(0..9000);
    w.strain = Strain::Load;
    let (out, _) = w.run(3);
    assert_eq!(out, Outcome::Finished, "{:?}", w.said);
    assert!(w.first_launch.is_some_and(|at| at < 10), "первой ждать некого: {:?}", w.first_launch);
    assert!(w.secs() < 9000, "следующая не ждёт конца перегрузки");
    let waits = |tasks: &[&str]| {
        let tasks = tasks.iter().map(ToString::to_string).collect();
        vec![Delay { why: Reason::Machine { strain: Strain::Load }, tasks }]
    };
    let named: Vec<_> = w.delays.iter().filter(|d| !d.is_empty()).cloned().collect();
    assert_eq!(named, [waits(&["t-1", "t-2"]), waits(&["t-2"])], "{:?}", w.said);
    assert_eq!(told(&w, &words::strained(Strain::Load)), 1, "{:?}", w.said);
}

#[test]
fn a_new_overload_after_a_long_calm_is_named_again() {
    let mut w = Fake::new(&[Plan::Closes; 60]);
    w.strained = vec![0..60, 1000..1100];
    let (out, _) = w.run(1);
    assert_eq!(out, Outcome::Finished, "{:?}", w.said);
    assert_eq!(told(&w, &words::strained(Strain::Memory)), 2, "{:?}", w.said);
}

#[test]
fn one_overload_is_named_once_though_nobody_waited_for_it_for_a_while() {
    // В просвете начата t-0 и молчит час: всё это время t-1 ждёт места, а перегрузка всё та же.
    let mut w = Fake::new(&[Plan::Hangs, Plan::Closes]);
    w.strained = vec![0..300, 320..9000];
    w.demands = vec![(3 * 3600, Demand::Stop)];
    let (_, q) = w.run(1);
    assert_eq!(q.done, ["t-1"], "после перегрузки начата сама: {:?}", w.said);
    let strained = |tasks: &[&str]| Delay {
        why: Reason::Machine { strain: Strain::Memory },
        tasks: tasks.iter().map(ToString::to_string).collect(),
    };
    assert!(w.delays.contains(&vec![strained(&["t-0", "t-1"])]), "{:?}", w.delays);
    assert!(w.delays.contains(&vec![strained(&["t-1"])]), "дождалась места и ждёт компьютера: {:?}", w.delays);
    assert_eq!(told(&w, &words::strained(Strain::Memory)), 1, "{:?}", w.said);
}

#[test]
fn an_overload_with_nothing_to_start_is_not_mentioned() {
    // Единственное место занято всю перегрузку: t-1 ждёт его, а не компьютера. Мест два — она ждёт
    // общий файл.
    for parallel in [1, 2] {
        let mut w = Fake::new(&[Plan::Closes; 2]);
        for is in &mut w.issues {
            is.description = "## Where to look\n- `src/pay.rs`".into();
        }
        w.strained.push(5..20);
        let (out, _) = w.run(parallel);
        assert_eq!(out, Outcome::Finished, "{:?}", w.said);
        assert_eq!(told(&w, &words::strained(Strain::Memory)), 0, "{:?}", w.said);
        let blamed = w.delays.iter().flatten().any(|d| matches!(d.why, Reason::Machine { .. }));
        assert!(!blamed, "{parallel}: {:?}", w.delays);
    }
}

/// Задачи, у которых в «Where to look» один и тот же файл.
fn sharing_a_file(count: usize) -> Fake {
    let mut w = Fake::new(&vec![Plan::Closes; count]);
    for is in &mut w.issues {
        is.description = "## Where to look\n- `src/pay.rs`".into();
    }
    w
}

#[test]
fn a_task_held_by_a_shared_file_is_delayed_until_the_file_is_free() {
    let mut w = sharing_a_file(3);
    let (out, _) = w.run(2);
    assert_eq!(out, Outcome::Finished, "{:?}", w.said);
    let held = |with: &str, tasks: &[&str]| {
        let why = Reason::File { with: with.into(), path: "src/pay.rs".into() };
        vec![Delay { why, tasks: tasks.iter().map(ToString::to_string).collect() }]
    };
    let named: Vec<_> = w.delays.iter().filter(|d| !d.is_empty()).cloned().collect();
    assert_eq!(named, [held("t-0", &["t-1", "t-2"]), held("t-1", &["t-2"])]);
    assert_eq!(w.delays.last(), Some(&vec![]), "файл свободен, и ждать нечего");
    assert_eq!(told(&w, "ждёт t-0: общий файл src/pay.rs"), 2, "в ленте — как прежде: {:?}", w.said);

    // Место одно: задача ждёт его, а не файла.
    let mut w = sharing_a_file(2);
    let _ = w.run(1);
    assert!(w.delays.iter().all(Vec::is_empty), "{:?}", w.delays);
}

#[test]
fn a_task_of_someone_else_does_not_also_blame_a_shared_file() {
    let mut w = sharing_a_file(2);
    let other: Agent = serde_json::from_value(json!({"id": "x0", "name": "t-1 задача", "state": "working"})).unwrap();
    w.agents.push((other, w.now));
    w.demands = vec![(60, Demand::Stop)];
    let _ = w.run(2);
    let named: Vec<_> = w.delays.iter().flatten().filter(|d| d.tasks.contains(&"t-1".to_owned())).collect();
    assert!(!named.is_empty() && named.iter().all(|d| matches!(d.why, Reason::Session { .. })), "{:?}", w.delays);
}

#[test]
fn a_task_held_by_a_limit_does_not_also_blame_the_computer() {
    let mut w = Fake::new(&[Plan::Closes; 2]);
    w.strained.push(0..600);
    let resets = w.now + SignedDuration::from_hours(1);
    w.limits = Limits(vec![Window { span: Span::Week, model: None, used: 90.0, resets }]);
    let (out, _) = w.run(1);
    assert_eq!(out, Outcome::Finished, "{:?}", w.said);
    let named: Vec<_> = w.delays.iter().flatten().map(|d| &d.why).collect();
    assert!(matches!(named[..], [Reason::WeekLimit { .. }]), "лимит держит дольше: {named:?}");
    assert_eq!(told(&w, &words::strained(Strain::Memory)), 0, "{:?}", w.said);
}

#[test]
fn task_for_a_person_is_not_a_delayed_one() {
    let mut w = Fake::new(&[Plan::Closes]);
    w.issues = serde_json::from_value(json!([
        {"id": "t-0", "status": "open", "title": "задача", "acceptance_criteria": "готово", "labels": ["ready-for-human"]},
    ]))
    .unwrap();
    let resets = w.now + SignedDuration::from_hours(1);
    w.limits = Limits(vec![Window { span: Span::Week, model: None, used: 90.0, resets }]);
    let _ = w.run(1);
    assert!(w.delays.iter().all(Vec::is_empty), "{:?}", w.delays);
}

#[test]
fn week_limit_of_a_model_holds_a_task_not_yet_sized() {
    // Окно, модель задачи, когда она стартует и спрашивали ли сложность.
    let cases = [
        (Some("Fable"), 90.0, "fable", 3600, true),
        (Some("Fable"), 100.0, "fable", 3600, true),
        (Some("Fable"), 90.0, "opus", 0, true),
        // Оценка ничего не меняет: не на что тратиться.
        (Some("Fable"), 40.0, "fable", 0, false),
        (None, 90.0, "fable", 3600, false),
    ];
    for (model, used, hidden, starts_at, sized) in cases {
        let mut w = Fake::new(&[Plan::Closes]);
        let resets = w.now + SignedDuration::from_hours(1);
        w.limits = Limits(vec![Window { span: Span::Week, model: model.map(str::to_owned), used, resets }]);
        w.hidden = Some(hidden);
        let (out, q) = w.run(1);
        assert_eq!((out, q.done.len()), (Outcome::Finished, 1), "{:?}", w.said);
        let first = w.first_launch.unwrap();
        assert!(first >= starts_at && (starts_at > 0 || first < 300), "{model:?} {used} {hidden}: {first}");
        assert_eq!(!w.sized.is_empty(), sized, "{model:?} {used} {hidden}");
    }
}

#[test]
fn task_for_a_person_is_not_sized_before_it_waits() {
    // Задача человека не уходит в очередь, оценщику её отдавать незачем: сессия оплачивается зря.
    let mut w = Fake::new(&[Plan::Closes, Plan::Closes]);
    w.issues = serde_json::from_value(json!([
        {"id": "t-0", "status": "open", "title": "задача", "acceptance_criteria": "готово", "labels": ["ready-for-human"]},
        {"id": "t-1", "status": "open", "title": "задача", "acceptance_criteria": "готово"},
    ]))
    .unwrap();
    let resets = w.now + SignedDuration::from_hours(1);
    w.limits = Limits(vec![Window { span: Span::Week, model: Some("Fable".into()), used: 90.0, resets }]);
    w.hidden = Some("fable");
    let _ = w.run(1);
    assert!(!w.sized.iter().any(|id| id == "t-0"), "{:?}", w.sized);
}

#[test]
fn resume_moves_the_week_limit_of_a_running_queue() {
    let resume = |limit| Demand::Resume {
        parallel: None,
        ask: None,
        week_limit: Some(limit),
        patience: None,
        hours: None,
        budget: None,
        day_budget: None,
        accept: false,
    };
    let week = |w: &Fake| {
        let resets = w.now + SignedDuration::from_hours(1);
        Limits(vec![Window { span: Span::Week, model: None, used: 60.0, resets }])
    };
    // Понижен посреди первой задачи: её доводят, вторую не берут до сброса.
    let mut w = Fake::new(&[Plan::Closes; 2]);
    w.limits = week(&w);
    w.demands = vec![(4, resume(50))];
    let (out, q) = w.run(1);
    assert_eq!((out, q.done.len()), (Outcome::Finished, 2), "{:?}", w.said);
    assert!(w.first_launch < Some(4) && w.secs() >= 3600, "{:?} {}", w.first_launch, w.secs());
    assert_eq!(told(&w, "потрачено 60%, предел 50%"), 1, "{:?}", w.said);

    // Поднят: ждавшая задача начинается, не дожидаясь сброса.
    let mut w = Fake::new(&[Plan::Closes]);
    w.limits = week(&w);
    w.demands = vec![(600, resume(61))];
    let mut engine = Engine::new(Queue::new(Target::Project, w.now));
    driver::run(&mut engine, &mut w, Options { week_limit: 60, ..OPT }).unwrap();
    assert!(w.first_launch >= Some(600) && w.secs() < 900, "{:?} {}", w.first_launch, w.secs());
}

#[test]
fn task_waits_for_free_disk_space() {
    let mut w = Fake::new(&[Plan::Closes; 2]);
    w.cramped = 0..300;
    let (out, q) = w.run(1);
    assert_eq!((out, q.done.len()), (Outcome::Finished, 2), "{:?}", w.said);
    assert!(w.first_launch >= Some(300), "{:?}", w.first_launch);
    assert_eq!(told(&w, "на диске свободно 1.2 ГБ, а для рабочей копии задачи нужно 5.0"), 1, "{:?}", w.said);
}

#[test]
fn obeys_demands_on_the_go() {
    let mut w = Fake::new(&[Plan::Closes; 4]);
    w.demands =
        vec![(4, Demand::Drop { issue: "t-2".into() }), (5, Demand::Drop { issue: "t-0".into() }), (40, Demand::Pause)];
    let (out, q) = w.run(1);
    assert_eq!((out, &q.pause), (Outcome::Paused, &Some(Pause::User)));
    assert_eq!(q.done, ["t-0", "t-1"], "начатую довели, новую не взяли");
    assert!(q.dropped.contains("t-2"), "ждущую задачу убрать можно");
    assert!(!q.dropped.contains("t-0"), "ту, что делает агент, — нельзя: {:?}", w.said);
    assert!(w.demands.is_empty(), "выполненное снято");
}

#[test]
fn renamed_task_does_not_get_a_second_session() {
    let mut w = Fake::new(&[Plan::Closes]);
    let old = Agent { id: "s0".into(), name: "old-7 задача".into(), state: "working".into(), ..Agent::default() };
    w.agents.push((old, w.now));
    let (out, _) = w.run(1);
    assert_eq!((out, w.launches), (Outcome::Finished, 0), "{:?}", w.said);
    assert!(w.said.iter().any(|s| s.contains("t-0 над ней уже работает сессия s0")), "{:?}", w.said);
}

#[test]
fn pause_leaves_after_the_begun_task_is_done() {
    let mut w = Fake::new(&[Plan::Closes; 2]);
    w.demands = vec![(4, Demand::Pause)];
    let (out, q) = w.run(1);
    assert_eq!((out, &q.pause), (Outcome::Paused, &Some(Pause::User)));
    assert_eq!((q.done, w.launches), (vec!["t-0".to_owned()], 1), "{:?}", w.said);
    assert_eq!(w.finished.len(), 1, "расход задачи записан");
}

#[test]
fn closed_past_the_queue_without_its_code_stops_the_queue() {
    let mut w = Fake::new(&[Plan::Closes, Plan::Closes]);
    w.lost = true;
    let (out, q) = w.run(1);
    assert_ne!(out, Outcome::Finished);
    assert_eq!((q.pause, w.launches), (Some(Pause::Unmerged { issue: "t-0".into() }), 1));
    // Вернули отложенную — счётчики обнулились, но начатой она быть не перестала.
    let mut w = Fake::new(&[Plan::ClosesAfterRetry, Plan::Hangs]);
    w.lost = true;
    w.demands = vec![(1200, Demand::Retry { issue: "t-0".into() })];
    let (_, q) = w.run(1);
    assert_eq!((q.pause, w.demands.len()), (Some(Pause::Unmerged { issue: "t-0".into() }), 0));
    let mut w = Fake::new(&[Plan::Ready]);
    w.lost = true;
    assert_eq!(w.run(1).0, Outcome::Finished, "своё слияние очередь помнит");
}

#[test]
fn sessions_the_board_remembers_count_towards_the_limit_of_the_task() {
    let mut w = Fake::new(&[Plan::Hangs]);
    // Прежняя сессия — почти весь потолок, а запись о нынешней уже есть и в журнале.
    let of = |id: &str, tokens| (id.to_owned(), Cost { micros: 0, tokens });
    w.costs.insert("t-0".into(), vec![of("old", 15_000_000), of("s0", 4_000_000)]);
    let spent = |tokens| Pulse {
        last: "2026-12-19T12:00:30Z".parse().unwrap(),
        halt: None,
        micros: 0,
        guessed: 0,
        tokens,
        context: 0,
        ready: false,
        ended: false,
        told: None,
        running: false,
    };
    w.keep = Some(spent(6_000_000));
    let (out, q) = w.run(1);
    assert_eq!(out, Outcome::Paused);
    let why = Why::Cost { micros: 0, tokens: 21_000_000, by_tokens: true };
    assert_eq!(q.parked("t-0").map(|p| &p.why), Some(&why));
    assert!(w.said.iter().any(|s| s.contains("потрачено 21,0 млн токенов, больше потолка")), "{:?}", w.said);
    assert_eq!(w.retired, ["s0"], "сессия остановлена");
}

/// Задачи `n` из прежней очереди: потрачено больше потолка.
fn spent_before(w: &mut Fake, n: usize) {
    w.costs.insert(format!("t-{n}"), vec![("old".into(), Cost { micros: 0, tokens: 21_000_000 })]);
}

#[test]
fn a_task_parked_without_a_session_closed_and_reopened_starts_over() {
    let mut w = Fake::new(&[Plan::Closes, Plan::Asks]);
    spent_before(&mut w, 0);
    w.hand = vec![(60, 0, Status::Closed), (120, 0, Status::Open)];
    let (out, q) = w.run(1);
    assert_eq!(w.finished.iter().filter(|id| *id == "t-0").count(), 2, "{:?}", w.said);
    assert_eq!((out, q.parked.len(), w.launches), (Outcome::Finished, 0, 2), "{:?}", w.said);
}

#[test]
fn a_task_closed_before_the_queue_took_it_starts_over() {
    let mut w = Fake::new(&[Plan::Asks, Plan::Closes]);
    spent_before(&mut w, 1);
    w.hand = vec![(60, 1, Status::Closed), (120, 1, Status::Open)];
    let (out, q) = w.run(1);
    assert_eq!(w.started_over[..2], ["t-1", "t-1"], "и закрытую, и открытую снова: {:?}", w.said);
    assert_eq!((out, q.parked.len(), w.launches), (Outcome::Finished, 0, 2), "{:?}", w.said);
}

#[test]
fn a_reopened_task_is_started_past_its_ended_session_and_waits_for_a_working_one() {
    for (state, launches) in [("done", 2), ("working", 1)] {
        let mut w = Fake::new(&[Plan::Asks, Plan::Hangs]);
        // Сессию закрытой задачи очередь застала уже без расхода и подъёма.
        w.issues[1].status = Status::Closed;
        let old = Agent { id: "s1".into(), name: "t-1 задача".into(), state: state.into(), ..Agent::default() };
        w.agents.push((old, w.now));
        w.hand = vec![(60, 1, Status::Open)];
        w.demands = vec![(900, Demand::Pause), (900, Demand::Stop)];
        let (_, q) = w.run(1);
        assert_eq!((w.launches, q.parked("t-1").is_some()), (launches, false), "{state}: {:?}", w.said);
        assert_eq!(w.agents.iter().filter(|(a, _)| a.id == "s1").count(), 1, "{state}: работающую не обрывают");
    }
}

/// Подъём, доставшийся задаче `t-1` от прежней очереди.
fn raised_before(w: &Fake) -> Engine {
    let mut queue = Queue::new(Target::Project, w.now);
    queue.raised.insert("t-1".into(), Raise { level: Level::Hard, from: "old".into(), tried: vec![] });
    Engine::new(queue)
}

#[test]
fn a_task_closed_before_the_queue_took_it_loses_the_raise_of_the_former_queue() {
    for spent in [true, false] {
        let mut w = Fake::new(&[Plan::Asks, Plan::Closes]);
        if spent {
            spent_before(&mut w, 1);
        }
        w.hand = vec![(60, 1, Status::Closed), (120, 1, Status::Open)];
        let mut engine = raised_before(&w);
        driver::run(&mut engine, &mut w, OPT).unwrap();
        assert_eq!((w.launches, &w.lifted), (2, &vec![]), "{:?}", w.said);
    }
}

#[test]
fn a_dropped_task_comes_back_without_its_raise_and_what_it_spent() {
    let mut w = Fake::new(&[Plan::Asks, Plan::Closes]);
    spent_before(&mut w, 1);
    let drop = || Demand::Drop { issue: "t-1".into() };
    w.demands = vec![(4, drop()), (60, drop())];
    let mut engine = raised_before(&w);
    driver::run(&mut engine, &mut w, OPT).unwrap();
    assert_eq!((w.launches, &w.lifted), (2, &vec![]), "{:?}", w.said);
}

#[test]
fn a_task_without_criteria_closed_by_hand_is_done() {
    let mut w = Fake::new(&[Plan::Closes, Plan::Asks]);
    w.issues[0].acceptance_criteria = String::new();
    w.hand = vec![(60, 0, Status::Closed)];
    let (_, q) = w.run(1);
    assert!(q.done.iter().any(|id| id == "t-0"), "{:?}", w.said);
    assert!(q.parked("t-0").is_none());
}

#[test]
fn a_paused_queue_notices_a_parked_task_closed_without_a_session() {
    let mut w = Fake::new(&[Plan::Closes, Plan::Asks]);
    spent_before(&mut w, 0);
    w.demands = vec![(30, Demand::Pause)];
    w.hand = vec![(60, 0, Status::Closed)];
    let (_, q) = w.run(1);
    assert!(w.finished.iter().any(|id| id == "t-0"), "{:?}", w.said);
    assert!(q.parked("t-0").is_none());
}

/// Отчёт, сданный через `secs` секунд после начала.
fn handed(secs: i64, status: Handed) -> Report {
    let at = "2026-12-19T12:00:00Z".parse::<Timestamp>().unwrap() + SignedDuration::from_secs(secs);
    Report {
        at,
        status,
        why: vec![],
        changed: vec![],
        verified: vec![],
        not_verified: vec![],
        noticed: vec![],
        question: String::new(),
        options: vec![],
        commits: vec![],
        files: vec![],
        checks: vec![],
    }
}

/// Сессия, которая закончила ход в `last`, начатый в `told`, без слова READY или с ним.
fn quiet(last: i64, told: i64, ready: bool) -> Pulse {
    let at = |secs| handed(secs, Handed::Ready).at;
    let told = Some(at(told));
    Pulse {
        last: at(last),
        halt: None,
        micros: 0,
        guessed: 0,
        tokens: 0,
        context: 0,
        ready,
        ended: true,
        told,
        running: false,
    }
}

#[test]
fn a_report_hands_the_work_in_without_the_word_ready() {
    let mut w = Fake::new(&[Plan::NeverCloses]);
    w.keep = Some(quiet(30, 1, false));
    w.reports.insert("t-0".into(), handed(20, Handed::Ready));
    assert_eq!(w.run(1).0, Outcome::Finished);
    assert_eq!((w.checks, w.wakes), (1, 0));
}

#[test]
fn a_report_of_an_earlier_turn_does_not_count() {
    let mut w = Fake::new(&[Plan::NeverCloses]);
    // Работу вернули на 25-й секунде, а отчёт — о прежней.
    w.keep = Some(quiet(30, 25, false));
    w.reports.insert("t-0".into(), handed(20, Handed::Ready));
    let (out, _) = w.run(1);
    assert_eq!(out, Outcome::Paused);
    assert_eq!((w.checks, w.wakes), (0, MAX_NUDGES as usize));
}

#[test]
fn a_question_in_the_report_waits_for_a_person_even_with_ready() {
    let mut w = Fake::new(&[Plan::NeverCloses]);
    w.keep = Some(quiet(30, 1, true));
    w.reports.insert("t-0".into(), handed(20, Handed::Question));
    w.questions.insert("t-0".into(), "синий?".into());
    w.demands = vec![(600, Demand::Pause)];
    let (_, q) = w.run(1);
    assert_eq!(q.parked("t-0").map(|p| &p.why), Some(&Why::Question { text: "синий?".into() }));
    assert_eq!(w.checks, 0);
}

#[test]
fn a_person_is_called_once_about_each_thing_that_waits_for_them() {
    // Вопрос очередь ждёт и дальше: кончаем её паузой, о которой не зовут.
    let mut w = Fake::new(&[Plan::Questions, Plan::NeverCloses]);
    w.demands = vec![(7200, Demand::Pause), (4 * 7200, Demand::Pause)];
    let (out, q) = w.run(1);
    assert_eq!(out, Outcome::Paused);
    let [asks, ended] = &w.called[..] else { panic!("{:?}", w.called) };
    assert!(asks.starts_with("t-0 спрашивает: "), "{asks}");
    assert_eq!(ended, "t-1 раз за разом заканчивает, а задача открыта");

    // Перезапущенная очередь застряла на том же: второй раз не зовёт.
    let before = (w.called.clone(), w.said.len());
    let mut engine = Engine::new(q);
    engine.resume();
    assert_eq!(driver::run(&mut engine, &mut w, OPT).unwrap(), Outcome::Paused);
    assert!(w.said[before.1..].iter().any(|s| s.contains("t-1 раз за разом")), "{:?}", w.said);
    assert_eq!(w.called, before.0);
}

#[test]
fn a_queue_that_stands_by_itself_calls_the_person_once() {
    let mut w = Fake::new(&[Plan::NeverCloses]);
    let (out, q) = w.run(1);
    assert_eq!(out, Outcome::Paused);
    let stands = "- очередь стоит: остальные задачи ждут вас или другие задачи";
    assert_eq!(w.called, ["t-0 раз за разом заканчивает, а задача открыта", stands]);
    let mut engine = Engine::new(q);
    engine.resume();
    assert_eq!(driver::run(&mut engine, &mut w, OPT).unwrap(), Outcome::Paused);
    assert_eq!(w.called.len(), 2);
}

#[test]
fn nobody_is_called_about_what_passes_by_itself_or_what_they_did() {
    let mut w = Fake::new(&[Plan::Limited, Plan::Closes]);
    assert_eq!(w.run(1).0, Outcome::Finished);
    assert!(w.said.iter().any(|s| s.contains("лимит подписки потрачен")), "{:?}", w.said);
    let mut paused = Fake::new(&[Plan::Closes; 2]);
    paused.demands = vec![(4, Demand::Pause)];
    assert_eq!(paused.run(1).0, Outcome::Paused);
    assert_eq!((w.called, paused.called), (vec![], vec![]));
}

/// Очередь из-за этого не стоит, поэтому иначе человек узнал бы об этом только из ленты.
#[test]
fn a_person_is_called_about_what_the_queue_goes_on_without() {
    let mut w = Fake::new(&[Plan::Ready; 3]);
    w.unsent = true;
    assert_eq!(w.run(1).0, Outcome::Finished);
    assert_eq!(w.called, ["- ветка rel не отправлена", "- ветка develop не отправлена"], "о каждой ветке один раз");
}

#[test]
fn a_notification_that_fails_does_not_stop_the_queue() {
    let mut w = Fake::new(&[Plan::Questions, Plan::NeverCloses, Plan::Closes]);
    w.mute = true;
    w.demands = vec![(7200, Demand::Pause)];
    let (_, q) = w.run(1);
    assert_eq!(q.done, ["t-2"]);
    assert!(w.called.len() > 1);
    assert_eq!(w.said.iter().filter(|s| s.contains("уведомление не показать: нет osascript")).count(), 1);
}

#[test]
fn a_queue_that_asks_stops_asking_once_told_so() {
    let mut w = Fake::new(&[Plan::Closes; 2]);
    w.demands = vec![(
        5000,
        Demand::Resume {
            parallel: None,
            ask: Some(false),
            week_limit: None,
            patience: None,
            hours: None,
            budget: None,
            day_budget: None,
            accept: false,
        },
    )];
    let mut engine = Engine::new(Queue::new(Target::Project, w.now));
    let out = driver::run(&mut engine, &mut w, Options { ask: true, stay: true, ..OPT }).unwrap();
    assert_eq!((out, engine.queue().done.len()), (Outcome::Finished, 2), "{:?}", w.said);
}

#[test]
fn a_paused_background_queue_leaves_only_when_its_program_was_replaced() {
    let go = |replaced: bool| {
        let mut w = Fake::new(&[Plan::Closes; 2]);
        w.replaced = replaced;
        w.demands = vec![(4, Demand::Pause), (7200, Demand::Stop)];
        let mut engine = Engine::new(Queue::new(Target::Project, w.now));
        let out = driver::run(&mut engine, &mut w, Options { stay: true, ..OPT }).unwrap();
        (out, engine.queue().done.len())
    };
    assert_eq!(go(false), (Outcome::Stopped, 1), "прежняя программа ждёт на паузе");
    assert_eq!(go(true), (Outcome::Paused, 1), "начатую доводит и выходит");

    let mut w = Fake::new(&[Plan::Closes; 2]);
    w.replaced = true;
    assert_eq!(w.run(1).0, Outcome::Finished, "без паузы замена программы очередь не трогает");
}

/// bdvr-look.14: задачу, убранную из кончившейся очереди, поручение возвращает, а не убирает ещё раз.
#[test]
fn a_drop_demand_returns_what_an_ended_queue_dropped() {
    let mut w = Fake::new(&[Plan::Hangs, Plan::Closes]);
    w.remembered.insert("old-1".into());
    w.demands = vec![(5400, Demand::Drop { issue: "old-1".into() }), (5400, Demand::Stop)];
    let (_, q) = w.run(1);
    assert!(q.dropped.is_empty(), "{:?}", q.dropped);
    assert!(w.remembered.is_empty());
    assert!(w.said.iter().any(|s| s.contains("снова в очереди")), "{:?}", w.said);
}

/// bdvr-look.15: память о кончившейся очереди не действует на задачу, которую идущая берёт или ведёт.
#[test]
fn a_drop_demand_removes_what_this_queue_takes_despite_an_ended_one() {
    let mut w = Fake::new(&[Plan::Hangs, Plan::Closes]);
    w.remembered.extend(["t-0".to_owned(), "t-1".to_owned()]);
    let drop = |issue: &str| Demand::Drop { issue: issue.into() };
    w.demands = vec![(60, drop("t-1")), (61, drop("t-0")), (5400, Demand::Stop)];
    let (_, q) = w.run(1);
    assert_eq!(q.dropped, BTreeSet::from(["t-1".to_owned()]), "{:?}", w.said);
    assert!(w.said.iter().any(|s| s.contains("сейчас делает агент")), "{:?}", w.said);
}

/// bdvr-look.15: отсрочку сняли и тут же убрали — очередь судит по свежим задачам, а не по прочитанным раньше.
#[test]
fn a_drop_demand_right_after_undefer_removes_the_task() {
    let mut w = Fake::new(&[Plan::Hangs, Plan::Closes]);
    w.issues[1].status = Status::Deferred;
    w.remembered.insert("t-1".into());
    w.hand = vec![(62, 1, Status::Open)];
    w.demands = vec![(63, Demand::Drop { issue: "t-1".into() }), (5400, Demand::Stop)];
    let (_, q) = w.run(1);
    assert_eq!(q.dropped, BTreeSet::from(["t-1".to_owned()]), "{:?}", w.said);
}

#[test]
fn a_task_by_steps_shows_its_plan_twice_and_the_code_starts_after_the_yes() {
    let mut w = Fake::new(&[Plan::Closes, Plan::Closes]);
    w.issues[0].labels.push("mode:steps".into());
    let plan = |last: &str| Ok(vec!["раз".to_owned(), "два".into(), last.into()]);
    w.drafts = vec![plan("три"), plan("четыре")];
    w.demands = vec![
        (2000, Demand::Answer { issue: "t-0".into(), text: "без кнопки".into() }),
        (4000, Demand::Retry { issue: "t-0".into() }),
    ];
    let (out, q) = w.run(1);

    assert_eq!((out, &q.done[..]), (Outcome::Finished, &["t-1".to_owned(), "t-0".into()][..]), "соседняя не ждала");
    assert_eq!(w.launches, 2, "сессия у задачи одна: план её не занимает");
    assert_eq!(
        (&w.replanned[1].steps[2], &w.replanned[1].remarks[..]),
        (&"три".to_owned(), &["без кнопки".to_owned()][..])
    );
    let about: Vec<_> = w.called.iter().filter(|c| c.starts_with("t-0")).collect();
    assert_eq!(about, ["t-0 показывает план"; 2], "о новом плане зовут снова");
    let said = w.said.join("\n");
    let order = ["составляет план", "3. три", "замечание принято", "3. четыре", "согласие с планом принято"];
    let at: Vec<_> = order.iter().map(|x| said.find(x).unwrap_or_else(|| panic!("нет «{x}»: {said}"))).collect();
    assert!(at.is_sorted(), "{said}");
}

fn take(issue: &str) -> Demand {
    Demand::Take { issue: issue.into() }
}

fn hand_in(issue: &str) -> Demand {
    Demand::Check { issue: issue.into() }
}

#[test]
fn the_person_writes_the_code_and_the_queue_checks_and_merges_it() {
    let mut w = Fake::new(&[Plan::Hangs, Plan::Closes]);
    let flaw = Flaw::Check { code: Some(1), tail: "упал тест".into(), minutes: 20, both: String::new() };
    w.flaws = vec![flaw];
    w.demands = vec![(100, take("t-0")), (9000, hand_in("t-0")), (12000, hand_in("t-0"))];

    let (out, q) = w.run(1);

    assert_eq!((out, &q.done[..]), (Outcome::Finished, &["t-1".to_owned(), "t-0".into()][..]), "соседняя не ждала");
    assert_eq!(w.prepared, [("t-0".to_owned(), 1)], "сессию остановили раньше, чем человеку дали копию");
    assert_eq!((w.launches, w.wakes, w.renewed.len()), (2, 0, 0), "ошибку в работе человека агенту не отдают");
    assert_eq!(w.by_person, ["t-0", "t-0"]);
    let about: Vec<_> = w.called.iter().filter(|c| c.starts_with("t-0")).collect();
    assert_eq!(about.len(), 1, "зовут, только когда не прошло: {about:?}");
    let said = w.said.join("\n");
    assert!(said.contains("ваша работа не влита: ") && !said.contains("возвращаю агенту"), "{said}");
}

#[test]
fn what_the_person_saves_is_told_only_when_the_answer_changes() {
    let mut w = Fake::new(&[Plan::Closes]);
    w.saves = vec![(0, 1), (100, 2), (200, 3), (300, 4)];
    w.trials = vec![(Some(false), "упал тест".into()), (Some(false), "упал тест".into()), (Some(true), String::new())];
    w.demands = vec![(0, take("t-0")), (1000, hand_in("t-0"))];

    let (out, _) = w.run(1);

    assert_eq!((out, w.trials.len(), w.launches), (Outcome::Finished, 0, 0));
    assert_eq!((told(&w, "сохранённое не проходит"), told(&w, "сохранённое проходит")), (1, 1), "{:?}", w.said);
}

#[test]
fn a_task_given_back_goes_on_with_an_agent() {
    let mut w = Fake::new(&[Plan::Closes]);
    w.demands = vec![(0, take("t-0")), (500, Demand::Give { issue: "t-0".into() })];

    let (out, _) = w.run(1);

    assert_eq!((out, w.launches, w.by_person.len()), (Outcome::Finished, 1, 0));
}
