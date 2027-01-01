//! Прогноз очереди: кто и когда займёт каждое место, когда понадобится человек и когда всё окажется в
//! основной ветке. Чистый расчёт: прошлые сроки, доска и часы приходят в [`Given`].
//!
//! Порядок — тот же, что у `engine`: место берёт первая по порядку задача, которой ничто не мешает.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use crate::engine::{Pause, Queue, Why};
use crate::finish::Flaw;
use crate::flow::Land;
use crate::forest::{Forest, Hold, Target, changing};
use crate::how::How;
use crate::kinds::{self, Before, Rules, Touched};
use crate::model::{HUMAN_LABEL, Issue};
use crate::rate::{self, Level};
use crate::rules;
use crate::spans::Stage;
use crate::view::{Clock, State, Step, StepName, Who};

/// Сколько ждать человека: столько стоит каждая остановка в макете окна (`Main.png`). Меры по прошлому
/// нет: ночь без ответа и ответ за секунды — не один и тот же срок.
const ANSWER: i64 = 10 * 60;
/// Ревью всей работы и полный прогон, пока своих ещё не было: медианы 16 ревью (1,4 мин) и 51 прогона
/// (4 мин) по лентам досок, 26.12.2026.
const REVIEW: i64 = 2 * 60;
const RUN: i64 = 4 * 60;

/// Момент впереди: не раньше `at` и не раньше, чем через `after` секунд от «сейчас». Опоздавшая задача
/// сдвигает всё за собой, а прогноз от одного времени не меняется: «сейчас» подставляет страница.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moment {
    pub at: Timestamp,
    pub after: i64,
}

impl Moment {
    fn new(at: Timestamp) -> Self {
        Self { at, after: 0 }
    }

    pub fn on(self, now: Timestamp) -> Timestamp {
        self.at.max(now + SignedDuration::from_secs(self.after))
    }

    pub(crate) fn plus(self, secs: i64) -> Self {
        Self { at: self.at + SignedDuration::from_secs(secs), after: self.after + secs }
    }

    fn or_later(self, other: Self) -> Self {
        Self { at: self.at.max(other.at), after: self.after.max(other.after) }
    }
}

/// Сколько секунд задача занимает агента и сколько — проверки со слиянием.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Took {
    pub code: i64,
    pub program: i64,
}

impl Took {
    /// Пока таких задач не было: медианы влитых задач по отметкам досок — 16 простых, 96 средних,
    /// 14 сложных, 26.12.2026. Без оценки — как средняя.
    fn by_default(level: Option<Level>) -> Self {
        let (code, program) = match level {
            Some(Level::Simple) => (3, 3),
            Some(Level::Medium) | None => (8, 5),
            Some(Level::Hard) => (9, 4),
        };
        Self { code: code * 60, program: program * 60 }
    }
}

/// Сколько обычно занимало прошлое: медианы. Чего не было, того нет.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Usual {
    pub tasks: BTreeMap<Option<Level>, Took>,
    pub review: Option<i64>,
    pub run: Option<i64>,
}

impl Usual {
    /// Сколько займёт задача такой сложности и взято ли это по умолчанию.
    fn took(&self, level: Option<Level>) -> (Took, bool) {
        let known = self.tasks.get(&level);
        (known.copied().unwrap_or_else(|| Took::by_default(level)), known.is_none())
    }
}

/// Грубая оценка эпика или группы, до которых очередь ещё не дошла: их задачи поровну по местам и
/// ревью с прогоном. Связей и общих файлов здесь нет — их посчитает прогноз, когда очередь начнётся.
pub fn lasts(usual: &Usual, forest: &Forest, target: &Target, how: &How, dropped: &BTreeSet<String>) -> i64 {
    let tasks: i64 = forest
        .untaken(target, dropped)
        .into_iter()
        .map(|is| usual.took(Level::of(is)).0)
        .map(|took| took.code + took.program)
        .sum();
    let review = if how.review.enabled && !how.no_review { usual.review.unwrap_or(REVIEW) } else { 0 };
    let ending = if rules::whole(how, target) { review + usual.run.unwrap_or(RUN) } else { 0 };
    tasks / i64::from(how.parallel.max(1)) + ending
}

/// Что уже было с начатой задачей.
#[derive(Debug, Clone, Default)]
pub struct Spent {
    /// Место, на котором она идёт.
    pub place: Option<usize>,
    pub code: Clock,
    pub program: Clock,
    /// Код сдан: идут проверки или слияние.
    pub handed: bool,
    /// С какого времени в самой сессии открыт вопрос.
    pub asks: Option<Timestamp>,
}

/// Из чего считается прогноз.
pub struct Given<'a> {
    pub queue: &'a Queue,
    pub forest: &'a Forest,
    pub how: &'a How,
    pub usual: &'a Usual,
    pub spent: HashMap<String, Spent>,
    /// Задачи, которые очередь до этого времени не начнёт: лимит их модели.
    pub until: HashMap<String, Timestamp>,
    /// Шаги эпика или группы целиком.
    pub ending: Vec<Step>,
    /// Сколько мест у прошлого очереди: у прогноза их не меньше.
    pub places: usize,
    /// С какого времени очередь стоит.
    pub stood: Option<Timestamp>,
    pub now: Timestamp,
    /// Пояс, по которому считать часы очереди и человека.
    pub zone: TimeZone,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    Task(String),
    /// Эпик или группа целиком.
    Stage(Stage),
}

/// Чем будет занято место.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ahead {
    pub kind: Who,
    pub what: What,
    pub from: Moment,
    pub to: Moment,
    /// Похожих в прошлом не было: срок взят по умолчанию.
    pub rough: bool,
}

/// Зачем нужен человек.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stop {
    /// Его уже ждут: вопрос, отказ, остановка очереди.
    Answer,
    /// Просили спрашивать перед каждой задачей.
    Start,
    /// Согласиться с планом «по шагам».
    Plan,
    /// Не сказано, что значит «готово».
    Criteria,
    /// Задачу делает он сам.
    Own,
    /// Посмотреть сданное до проверки.
    Check,
    /// Посмотреть проверенное до приёмки.
    Accept,
    /// Прочесть код рискованных задач до слияния.
    Read,
    /// Готовое вливает он.
    Land,
}

/// Когда понадобится человек. Сколько он будет отвечать — всегда предположение.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Need {
    pub what: What,
    pub stop: Stop,
    pub from: Moment,
    pub to: Moment,
    /// Остановка выпала на часы без человека: до этого времени он не ответит.
    #[serde(default)]
    pub waits: Option<Timestamp>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Forecast {
    /// По списку на место, в том же порядке, что прошлое; отрезки места не пересекаются.
    pub places: Vec<Vec<Ahead>>,
    pub person: Vec<Need>,
    /// Когда эпик или группа окажется в основной ветке, а без неё — когда всё будет сделано. `None` —
    /// что-то стоит, и срока у него нет.
    pub end: Option<Moment>,
    /// Хоть один срок до конца взят по умолчанию.
    pub rough: bool,
}

/// Задача, которая ещё займёт место.
struct Left<'a> {
    id: &'a str,
    took: Took,
    rough: bool,
    files: BTreeSet<String>,
    /// Незакрытые задачи очереди, которых она ждёт.
    waits: HashSet<&'a str>,
    /// Раньше не начать.
    floor: Moment,
    /// Уже начата: место ей дают первой, а чужие файлы её не держат.
    back: bool,
    /// Остановка перед началом.
    stop: Option<Stop>,
    /// План перед ней снимает «ночью решать самой».
    soft: bool,
    /// Остановки сданной работы, которые ещё впереди, и снимает ли их то же.
    halts: Vec<(Before, bool)>,
}

/// Прогноз идущей очереди; `None` — её эпика или группы больше нет.
pub fn of(given: &Given) -> Option<Forecast> {
    let set = given.forest.set(&given.queue.target)?;
    let mine = |id: &str| !given.queue.dropped.contains(id);
    let ids: Vec<&str> = set.0.iter().map(|r| r.id.as_str()).filter(|id| mine(id)).collect();
    // Закрытая и сделанная — уже позади.
    let open: Vec<&str> = set.0.iter().filter(|r| !r.closed && mine(&r.id)).map(|r| r.id.as_str()).collect();
    let open: Vec<&str> = open.into_iter().filter(|id| !given.queue.done.iter().any(|d| d == id)).collect();
    let mut plan = Plan::new(given);
    let left = plan.begin(&open);
    let timed = plan.tasks(left);
    let risky = ids.iter().filter_map(|id| given.forest.get(id)).any(rate::risky);
    // С паузы человека конец эпика не начнут, а когда он её снимет, неизвестно.
    let timed = timed && !given.queue.pause.as_ref().is_some_and(Pause::by_person);
    plan.out.end = timed.then(|| plan.ending(open.is_empty(), risky));
    Some(plan.out)
}

struct Plan<'a> {
    given: &'a Given<'a>,
    /// То, что может начаться прямо сейчас.
    soon: Moment,
    /// Когда освободится каждая полоса и каждое место агента: с `queue.ahead` это не одно и то же.
    rows: Vec<Moment>,
    slots: Vec<Moment>,
    /// Конец всего, что уже в прогнозе.
    last: Moment,
    out: Forecast,
}

impl<'a> Plan<'a> {
    fn new(given: &'a Given<'a>) -> Self {
        // Отложенная очередь начнётся не раньше своего часа.
        let soon = Moment::new(given.queue.begin.map_or(given.queue.started, |at| at.max(given.queue.started)));
        let rows = given.places.max(Self::parallel(given.how));
        let out = Forecast { places: vec![Vec::new(); rows], person: Vec::new(), end: None, rough: false };
        Self { given, soon, rows: vec![soon; rows], slots: Vec::new(), last: soon, out }
    }

    fn parallel(how: &How) -> usize {
        // Без общей ветки все сессии правят одну папку.
        if how.no_branch { 1 } else { how.parallel.max(1).into() }
    }

    fn ahead(&self) -> bool {
        self.given.how.ahead && !self.given.how.no_branch
    }

    fn took(&self, is: &Issue) -> (Took, bool) {
        let level = Level::of(is).max(self.given.queue.raised(&is.id));
        self.given.usual.took(level)
    }

    /// Когда кончится то, что обычно занимает `usual` секунд, а шло уже `clock`.
    fn rest(&self, clock: Clock, usual: i64) -> Moment {
        match clock.since {
            Some(since) => Moment::new(since + SignedDuration::from_secs(usual - clock.secs)),
            None => self.soon.plus((usual - clock.secs).max(0)),
        }
    }

    fn person(&mut self, what: What, stop: Stop, from: Moment, secs: i64) -> Moment {
        self.need(what, stop, from, from.plus(secs))
    }

    /// Человека уже ждут с `since`: срок ответа идёт оттуда, а не от «сейчас».
    fn answer(&mut self, what: What, stop: Stop, since: Option<Timestamp>) -> Moment {
        match since.map(Moment::new) {
            Some(since) => {
                let to = Moment::new(since.at + SignedDuration::from_secs(ANSWER));
                self.need(what, stop, since, to)
            }
            None => self.person(what, stop, self.soon, ANSWER),
        }
    }

    /// Когда человек вернётся, если в `at` его нет.
    fn away(&self, at: Moment) -> Option<Timestamp> {
        self.given.how.habits.present.closed_until(at.on(self.given.now), &self.given.zone)
    }

    /// Снята ли остановка, до которой дойдут в `at`.
    fn lifted(&self, soft: bool, at: Moment) -> bool {
        soft && self.given.queue.alone && self.away(at).is_some()
    }

    fn need(&mut self, what: What, stop: Stop, from: Moment, to: Moment) -> Moment {
        let waits = self.away(from);
        // Без человека ответ начинается с его прихода.
        let now = self.given.now;
        let to = waits.map_or(to, |until| Moment::new(until).plus(to.on(now).duration_since(from.on(now)).as_secs()));
        self.out.person.push(Need { what, stop, from, to, waits });
        self.last = self.last.or_later(to);
        to
    }

    /// Занимает полосу подряд идущими отрезками: названную или первую свободную.
    fn take(&mut self, row: Option<usize>, what: &What, from: Moment, parts: &[(Who, Moment)], rough: bool) {
        let now = self.given.now;
        let free = || self.rows.iter().position(|row| row.on(now) <= from.on(now));
        let row = row.filter(|&row| row < self.rows.len()).or_else(free).unwrap_or(self.rows.len());
        if row == self.rows.len() {
            self.rows.push(self.soon);
            self.out.places.push(Vec::new());
        }
        let mut from = from;
        for &(kind, to) in parts {
            if from != to {
                self.out.places[row].push(Ahead { kind, what: what.clone(), from, to, rough });
            }
            from = to;
        }
        self.rows[row] = from;
        self.last = self.last.or_later(from);
        self.out.rough |= rough;
    }

    /// Раскладывает идущие задачи и отдаёт остальные; у задачи, срока которой не назвать, ждать нечего —
    /// она остаётся ждать саму себя.
    fn begin(&mut self, open: &[&'a str]) -> Vec<Left<'a>> {
        let given = self.given;
        let q = given.queue;
        let gate = self.gate(open.is_empty());
        let known: HashSet<&str> = open.iter().copied().collect();
        let mut left = Vec::new();
        let mut going = Vec::new();
        for &id in open {
            let Some(is) = given.forest.get(id) else { continue };
            let (took, rough) = self.took(is);
            let files = changing(&is.description);
            if q.job(id).is_some() {
                let mut halts = self.halts(is);
                let coded = self.rest(given.spent.get(id).cloned().unwrap_or_default().code, took.code);
                if halts.first().is_some_and(|&(b, soft)| b == Before::Check && self.lifted(soft, coded)) {
                    halts.remove(0);
                }
                if halts.first().is_some_and(|h| h.0 == Before::Check) {
                    let program = given.spent.get(id).map_or(0, |s| s.program.secs);
                    let coded = self.codes(id, took, rough);
                    let took = Took { code: 0, program: (took.program - program).max(0) };
                    let halts = halts[1..].to_vec();
                    let (waits, stop) = (HashSet::new(), None);
                    let floor = self.person(What::Task(id.into()), Stop::Check, coded, ANSWER);
                    left.push(Left { id, took, rough, files, waits, floor, back: true, stop, soft: false, halts });
                    continue;
                }
                let to = self.going(id, took, rough);
                let to = self.landed(id, &halts, to);
                going.push((id, files, to));
                continue;
            }
            let parked = q.parked(id);
            let waits = waits(given, id, &known).filter(|_| {
                // Пауза человека не начинает новых сессий, а когда он её снимет, неизвестно.
                let held = q.pause.as_ref().is_some_and(Pause::by_person) && parked.is_none_or(|p| p.session.is_none());
                let hold = given.forest.hold(id);
                parked.is_some()
                    || !held && matches!(hold, None | Some(Hold::Waits(_) | Hold::ParentWaits(..) | Hold::Human))
            });
            let mut task = Left {
                id,
                took,
                rough,
                files,
                waits: waits.unwrap_or_else(|| [id].into()),
                floor: gate,
                back: false,
                stop: self.stop(is),
                soft: self.soft_plan(is),
                halts: self.halts(is),
            };
            if let Some(p) = parked {
                let planning = p.why == Why::Planning;
                (task.back, task.stop) = (true, planning.then_some(Stop::Plan));
                task.floor = match &p.why {
                    Why::Limit { until } | Why::Server { until } => Moment::new(*until),
                    why if why.returns() => self.soon,
                    _ => self.answer(What::Task(id.into()), Stop::Answer, Some(p.since)),
                };
                let spent = given.spent.get(id).cloned().unwrap_or_default();
                task.took.code = if spent.handed { 0 } else { (took.code - spent.code.secs).max(0) };
            }
            let until = q.limit.iter().chain(given.until.get(id));
            task.floor = until.fold(task.floor, |floor, &until| floor.or_later(Moment::new(until)));
            left.push(task);
        }
        let now = given.now;
        let places = Self::parallel(given.how);
        self.slots.resize(self.slots.len().max(places), self.soon);
        // Мест могли убавить: пока идёт больше, чем велено, первое освободившееся никому не достанется.
        self.slots.sort_by_key(|slot| slot.on(now));
        self.slots.drain(..self.slots.len() - places);
        for (id, files, to) in going {
            self.done(&mut left, id, &files, to);
        }
        left
    }

    /// Раньше этого новых задач не берут: очередь стоит и ждёт человека.
    fn gate(&mut self, last: bool) -> Moment {
        let what = match &self.given.queue.pause {
            Some(Pause::Ask { issue } | Pause::LaunchLost { issue } | Pause::Unmerged { issue }) => {
                What::Task(issue.clone())
            }
            Some(Pause::Stuck { issues }) => match issues.last() {
                Some(issue) => What::Task(issue.clone()),
                None => return self.soon,
            },
            Some(Pause::Budget { .. } | Pause::Closed) => What::Stage(Stage::Review),
            // Пока эпик стоял, в нём открыли новые задачи.
            Some(Pause::Whole { .. }) if !last => What::Stage(Stage::Merge),
            // О `Whole` скажет конец эпика, о стоящих задачах — сами задачи.
            None
            | Some(Pause::User | Pause::Stopped | Pause::NothingReady | Pause::Whole { .. } | Pause::TargetGone) => {
                return self.soon;
            }
        };
        let asks = matches!(self.given.queue.pause, Some(Pause::Ask { .. }));
        self.answer(what, if asks { Stop::Start } else { Stop::Answer }, self.given.stood)
    }

    /// Покажет ли задача план до кода — то же правило, что в `engine`.
    fn plans_first(&self, is: &Issue) -> bool {
        let q = self.given.queue;
        kinds::before_code(is, self.given.how.always, &self.given.how.rules, q.coded.contains(&is.id))
            && !q.plans.get(&is.id).is_some_and(|p| p.agreed)
    }

    fn stop(&self, is: &Issue) -> Option<Stop> {
        let q = self.given.queue;
        let asked = matches!(&q.pause, Some(Pause::Ask { issue }) if *issue == is.id);
        if is.labels.iter().any(|l| l == HUMAN_LABEL) {
            Some(Stop::Own)
        } else if rate::unspecified(is) && !q.bare.contains(&is.id) {
            Some(Stop::Criteria)
        } else if rate::mine(is) {
            Some(Stop::Own)
        } else if self.plans_first(is) {
            Some(Stop::Plan)
        } else {
            (self.given.how.ask && !asked).then_some(Stop::Start)
        }
    }

    /// Что остаётся от «всегда» и правил у задачи при «ночью решать самой».
    fn eased(&self, is: &Issue) -> (bool, Cow<'a, Rules>) {
        let how: &'a How = self.given.how;
        kinds::unattended(is, how.always, &how.rules, None, &Touched::default())
    }

    fn soft_plan(&self, is: &Issue) -> bool {
        let (always, rules) = self.eased(is);
        !kinds::before_code(is, always, &rules, self.given.queue.coded.contains(&is.id))
    }

    /// Где ещё встанет сданная работа задачи. Пройденное второй раз не спросят, пока код тот же.
    fn halts(&self, is: &Issue) -> Vec<(Before, bool)> {
        let (q, how) = (self.given.queue, self.given.how);
        let handed = self.given.spent.get(&is.id).is_some_and(|s| s.handed);
        let agreed = q.agreed.get(&is.id).into_iter().flatten();
        let agreed = Before::ALL.into_iter().filter(|b| agreed.clone().any(|a| b.agreed(a).is_some())).max();
        let passed = match q.parked(&is.id).map(|p| &p.why) {
            Some(Why::Check { flaw: Flaw::Held { before, .. }, .. }) => Some(*before),
            // Проверка уже идёт: её остановка позади.
            _ if handed && q.job(&is.id).is_some() => agreed.max(Some(Before::Check)),
            _ => agreed.filter(|_| handed),
        };
        let stops = |b: &Before| kinds::before(*b, is, how.always, &how.rules, None, &Touched::default());
        let (always, rules) = self.eased(is);
        let soft = |b: Before| !kinds::before(b, is, always, &rules, None, &Touched::default());
        let ahead = Before::ALL.into_iter().filter(|b| passed.is_none_or(|passed| *b > passed)).filter(stops);
        ahead.map(|b| (b, soft(b))).collect()
    }

    /// Дописывает код идущей задачи и отпускает её место: дальше она ждёт человека.
    fn codes(&mut self, id: &str, took: Took, rough: bool) -> Moment {
        let spent = self.given.spent.get(id).cloned().unwrap_or_default();
        let what = What::Task(id.into());
        let coded = self.coded(&what, &spent, took);
        self.take(spent.place, &what, self.soon, &[(Who::Agent, coded)], rough);
        self.slots.push(coded);
        coded
    }

    fn coded(&mut self, what: &What, spent: &Spent, took: Took) -> Moment {
        match spent.asks {
            Some(since) => {
                let answered = self.answer(what.clone(), Stop::Answer, Some(since));
                answered.plus((took.code - spent.code.secs).max(0))
            }
            None => self.rest(spent.code, took.code),
        }
    }

    fn going(&mut self, id: &str, took: Took, rough: bool) -> Moment {
        let spent = self.given.spent.get(id).cloned().unwrap_or_default();
        let what = What::Task(id.into());
        let (coded, to) = if spent.handed {
            (self.soon, self.rest(spent.program, took.program))
        } else {
            let coded = self.coded(&what, &spent, took);
            (coded, coded.or_later(self.soon).plus((took.program - spent.program.secs).max(0)))
        };
        let parts = [(Who::Agent, coded), (Who::Program, to)];
        self.take(spent.place, &what, self.soon, &parts[usize::from(spent.handed)..], rough);
        self.slots.push(if self.ahead() { coded } else { to });
        to
    }

    /// Когда работа задачи окажется в общей ветке, если в `to` кончатся её проверки. Прошлое не делит время
    /// программы на проверку и приёмку, поэтому оно всё стоит до остановки перед приёмкой.
    fn landed(&mut self, id: &str, halts: &[(Before, bool)], to: Moment) -> Moment {
        halts.iter().fold(to, |at, &(before, soft)| {
            let stop = match before {
                Before::Check => return at,
                _ if self.lifted(soft, at) => return at,
                Before::Accept => Stop::Accept,
                Before::Merge => Stop::Read,
            };
            self.person(What::Task(id.into()), stop, at, ANSWER)
        })
    }

    /// Задача кончится в `to`: кто ждал её или её файлов, раньше не начнёт.
    fn done(&self, left: &mut [Left], id: &str, files: &BTreeSet<String>, to: Moment) {
        let together = Self::parallel(self.given.how) > 1 || self.ahead();
        for task in left {
            if task.waits.remove(id) || together && !task.back && !task.files.is_disjoint(files) {
                task.floor = task.floor.or_later(to);
            }
        }
    }

    /// Раздаёт места, пока есть кому; `false` — кто-то так и не начнёт.
    fn tasks(&mut self, mut left: Vec<Left<'a>>) -> bool {
        let now = self.given.now;
        loop {
            let slot = (0..self.slots.len()).min_by_key(|&n| self.slots[n].on(now)).unwrap_or_default();
            let vacant = self.slots[slot];
            // Своё дело человек делает, не занимая места агента.
            let (how, zone) = (self.given.how, &self.given.zone);
            let start = |t: &Left| {
                if t.stop == Some(Stop::Own) {
                    return t.floor;
                }
                let at = t.floor.or_later(vacant);
                // Вне часов очереди новых задач не берут, а начатое доводят.
                let shut = how.hours.closed_until(at.on(now), zone).filter(|_| !t.back);
                shut.map_or(at, |until| at.or_later(Moment::new(until)))
            };
            // Как `engine`: пока человека нет и вопросы копят, вперёд идут те, что дойдут до конца без него.
            let calls = |t: &Left| {
                let stays = |soft: bool| !(soft && self.given.queue.alone);
                let stops = t.stop.is_some_and(|stop| stop != Stop::Plan || stays(t.soft));
                how.habits.holds(start(t).on(now), zone) && (stops || t.halts.iter().any(|h| stays(h.1)))
            };
            let ready = left.iter().enumerate().filter(|(_, t)| t.waits.is_empty());
            let first = ready.min_by_key(|(_, t)| (start(t).on(now), !t.back, calls(t)));
            let Some((next, from)) = first.map(|(n, t)| (n, start(t))) else {
                return left.is_empty();
            };
            let what = What::Task(left[next].id.into());
            match left[next].stop.take() {
                Some(Stop::Own) => {
                    let task = left.remove(next);
                    let to = self.person(what, Stop::Own, from, task.took.code + task.took.program);
                    // Сколько человек делает своё, прошлое агентов не говорит.
                    self.out.rough = true;
                    self.done(&mut left, task.id, &task.files, to);
                }
                // Ночной план не нужен: следующий круг возьмёт задачу без остановки.
                Some(Stop::Plan) if self.lifted(left[next].soft, from) => {}
                Some(stop) => {
                    let to = self.person(what, stop, from, ANSWER);
                    left[next].floor = to;
                    // Пока спрашивают о следующей задаче, не берут никакой.
                    for task in left.iter_mut().filter(|_| stop == Stop::Start) {
                        task.floor = task.floor.or_later(to);
                    }
                }
                None if left[next].halts.first().is_some_and(|&(b, soft)| {
                    b == Before::Check && !self.lifted(soft, from.plus(left[next].took.code))
                }) =>
                {
                    let mut task = left.remove(next);
                    let coded = from.plus(task.took.code);
                    self.take(None, &what, from, &[(Who::Agent, coded)], task.rough);
                    self.slots[slot] = coded;
                    // Место у ждущей человека свободно, а после его слова она берёт его раньше новых.
                    task.floor = self.person(what, Stop::Check, coded, ANSWER);
                    (task.took.code, task.back) = (0, true);
                    task.halts.remove(0);
                    left.push(task);
                }
                None => {
                    let task = left.remove(next);
                    let coded = from.plus(task.took.code);
                    let to = coded.plus(task.took.program);
                    self.take(None, &what, from, &[(Who::Agent, coded), (Who::Program, to)], task.rough);
                    self.slots[slot] = if self.ahead() { coded } else { to };
                    let to = self.landed(task.id, &task.halts, to);
                    self.done(&mut left, task.id, &task.files, to);
                }
            }
        }
    }

    /// Ревью, прогон и слияние после последней задачи. `begun` — задачи кончились, и этапы уже могли
    /// пойти; иначе прежние этапы повторят целиком.
    fn ending(&mut self, begun: bool, risky: bool) -> Moment {
        let given = self.given;
        let mut at = self.last;
        for step in &given.ending {
            let (stage, kind, usual, or) = match step.name {
                StepName::Review => (Stage::Review, Who::Agent, given.usual.review, REVIEW),
                StepName::Run => (Stage::Run, Who::Program, given.usual.run, RUN),
                StepName::Base => (Stage::Merge, Who::Program, Some(0), 0),
                _ => continue,
            };
            let state = if begun { step.state } else { State::Ahead };
            if state == State::Done {
                continue;
            }
            let what = What::Stage(stage);
            if state == State::You {
                at = self.answer(what.clone(), Stop::Answer, given.stood);
            }
            if stage == Stage::Merge {
                let how = given.how;
                let stop = if how.flow.land != Land::Auto {
                    Some(Stop::Land)
                } else {
                    // Так же решает `Ending::unread`.
                    (risky && !how.passes_risky()).then_some(Stop::Read)
                };
                if let Some(stop) = stop.filter(|_| state == State::Ahead) {
                    at = self.person(what, stop, at, ANSWER);
                }
                continue;
            }
            let secs = usual.unwrap_or(or);
            let to = if state == State::Now { self.rest(step.time, secs) } else { at.plus(secs) };
            self.take(Some(0), &what, at, &[(kind, to)], usual.is_none());
            at = to;
        }
        at
    }
}

/// Кого задача ждёт среди `open`; `None` — кого-то, кого очередь не сделает.
fn waits<'a>(given: &Given<'a>, id: &str, open: &HashSet<&'a str>) -> Option<HashSet<&'a str>> {
    let forest = given.forest;
    let mut out = HashSet::new();
    // Влитую сейчас трекер ещё может называть открытой.
    let done = |id: &str| given.queue.done.iter().any(|d| d == id);
    for blocker in forest.waits_for(id).into_iter().filter(|id| !done(id)) {
        // Эпик закроется, когда закроется всё внутри.
        let inside = if open.contains(blocker) { vec![blocker] } else { forest.open_in(blocker) };
        if inside.is_empty() || inside.iter().any(|id| forest.is_task(id) && !open.contains(id) && !done(id)) {
            return None;
        }
        out.extend(inside.into_iter().filter(|id| open.contains(id)));
    }
    Some(out)
}
