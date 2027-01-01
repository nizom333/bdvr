//! Снимок очереди для окна: готовые к показу строки. Отметки, слова и порядок — те же, что у
//! `bdvr list`; своих расчётов о задачах здесь нет.

mod changes;
mod past;
mod start;
pub use start::{Start, Variant, start};
mod waiting;

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::board::{self, Demand};
use crate::digest::Rule;
use crate::engine::{Engine, Parked, Queue, Why};
use crate::finish::Flaw;
use crate::forecast::Forecast;
use crate::forest::{Forest, GROUP_PREFIX, Target};
use crate::how::How;
use crate::journal::{Journal, Spend};
use crate::kinds::{self, Before, Kind, Touched};
use crate::list::{self, Known, Line, Mark};
use crate::model::Issue;
use crate::pace::Span;
use crate::rate::{self, Level};
use crate::rules;
use crate::screen::{self, Shot, headline};
use crate::spans::Phase;
use crate::watch::plain;
use crate::words;
pub use changes::{Changes, File, changes, into_branch};
pub use past::{Asked, Clock, Next, Road, Segment, State, Step, StepName, Who, soon};
pub use waiting::{Unreleased, Version, released_at, released_version};

/// Сколько последних событий в снимке.
const EVENTS: usize = 20;
/// Сколько последних событий задачи в её карточке.
const CARD_EVENTS: usize = 8;

/// Всё, что окно показывает об одном проекте.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct View {
    pub project: String,
    /// Меняется вместе с задачами и тем, что из них взято очередью: по нему страница решает, когда
    /// проверить задачи заново.
    pub edited: u32,
    /// Очередь есть, и её кто-то ведёт.
    pub running: bool,
    /// Новых задач очередь не берёт.
    pub paused: bool,
    /// Команда, что продолжит очередь, которую никто не ведёт. См. [`View::at`].
    pub resume: Option<String>,
    /// Очередь принимает убранные тесты и рискованные места сама: «Звать меня» — «в беде».
    pub accept: bool,
    /// «Звать меня: всегда».
    pub always: bool,
    pub road: past::Road,
    /// Эпик или группа проверены и ждут «Влить».
    pub land: Option<Land>,
    /// Что ждёт выпуска. См. [`View::unreleased`].
    pub unreleased: Vec<Unreleased>,
    /// Номер выпуска; `None` — выпусков в проекте нет или ещё не было. См. [`View::version`].
    pub version: Option<Version>,
    /// Задача, которую смотрят. См. [`View::about`].
    pub card: Option<Card>,
    /// Задачи ещё ни разу не прочитаны: пустота ниже пока ничего не значит.
    pub reading: bool,
    /// `None` — очереди нет или задачи не прочитаны.
    pub progress: Option<Progress>,
    /// Задачи очереди, что идут или ждут человека.
    pub now: Vec<Now>,
    /// Задачи идущего эпика или группы по порядку выполнения; без очереди пусто.
    pub queue: Vec<Row>,
    /// Незакрытые задачи по разделам `bdvr list`.
    pub sections: Vec<Section>,
    /// Закрытые задачи, свежие первыми: в разделах их нет.
    pub done: Vec<Row>,
    pub five_hours: Option<Limit>,
    pub week: Option<Limit>,
    /// Последние события, старые сверху.
    pub events: Vec<Event>,
    /// Прошлое мест очереди: по списку отрезков на место.
    pub places: Vec<Vec<Segment>>,
    /// Где и когда был нужен человек.
    pub asked: Vec<Asked>,
    /// Что будет дальше; `None` — очередь никто не ведёт или задачи не прочитаны.
    pub forecast: Option<Forecast>,
    /// Эпики и группы после идущей очереди.
    pub next: Vec<Next>,
    /// Кончив, очередь сама возьмёт первый из них.
    pub chain: bool,
    /// Очередь на доске ждёт своего часа.
    pub begins: Option<board::Plan>,
    /// Назначенный на потом запуск.
    pub planned: Option<board::Plan>,
    /// Что не прочиталось и почему.
    pub troubles: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Land {
    /// ID эпика или имя группы.
    pub id: String,
    pub title: String,
    pub base: String,
    pub rule: Rule,
    pub since: Option<Timestamp>,
    /// Почему после «Влить» остановились снова; `None` — всё проверено.
    pub why: Option<String>,
    /// Вернули с замечанием или согласились, но очередь поручение ещё не прочла.
    pub sent: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    /// Название эпика или имя группы; `None` — очередь по всему проекту.
    pub title: Option<String>,
    /// Сколько задач очереди: готово, не прошло, ждёт человека, идёт, впереди.
    pub parts: [usize; 5],
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Now {
    pub id: String,
    pub title: String,
    pub mark: Mark,
    pub words: String,
    /// Задачу ведёт уже не агент: идут проверки или слияние.
    pub program: bool,
    /// Сколько задача в нынешнем шаге.
    pub time: Clock,
    /// Живая сессия задачи, как у [`Card::session`].
    pub session: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Section {
    pub mark: Mark,
    pub name: String,
    /// Сколько задач раздела стоят сами, не под другой, как считает `bdvr list`.
    pub count: usize,
    pub rows: Vec<Row>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    pub id: String,
    /// ID без имени проекта.
    pub number: String,
    pub title: String,
    pub priority: i64,
    pub mark: Mark,
    pub words: String,
    pub waits_for: Vec<String>,
    pub complexity: Option<Level>,
    /// Помечена рискованной: ошибка в ней пускает чужих, портит данные или деньги.
    pub risky: bool,
    pub bug: bool,
    /// Вольют только по слову человека: своим режимом или по правилу «всегда».
    pub stop: bool,
    /// Как задача пойдёт.
    pub mode: Mode,
    /// Режим выбран самой задаче, а не по правилу.
    pub own: bool,
    /// Эпик, в котором задача лежит.
    pub epic: Option<Epic>,
    pub groups: Vec<String>,
    /// На сколько ступеней она под той, что её держит; 0 — стоит сама.
    pub depth: usize,
    /// Задачу ведёт уже не агент: идут проверки или слияние.
    pub program: bool,
    /// Шаг очереди: код, проверка, приёмка, слияние — 0–3, сделана — 4. `None` — очередь её не брала
    /// или строка не из очереди.
    pub step: Option<u8>,
    /// Весь путь задачи очереди по порядку; у строк вне очереди пусто.
    pub steps: Vec<Step>,
    /// Дальше — тоже только у строк очереди. Живая сессия задачи.
    pub session: Option<String>,
    /// Задачу можно вернуть в очередь без ответа словами.
    pub retry: Option<Timestamp>,
    /// Задачу можно отложить: очередь её не держит.
    pub defer: bool,
    /// Перед какими своими шагами задача ждёт человека.
    pub stops: Vec<StepName>,
    /// Ждущая спрашивает, а не стоит с бедой.
    pub asks: bool,
    /// Стоит на остановке: к какому шагу её пустит слово человека.
    #[serde(default)]
    pub held: Option<Before>,
    /// Ждёт лимита или сервера: до этого времени.
    pub paused: Option<Timestamp>,
    /// Код пишет человек, и очередь ждёт, что он сдаст его или отдаст агенту.
    pub mine: Option<Mine>,
    /// Задачу можно взять себе.
    pub take: bool,
}

/// Как идёт задача.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Auto,
    /// Остановится перед слиянием.
    Stop,
    /// Сначала план.
    Step,
    /// Код пишет человек.
    Mine,
}

/// Действующий режим задачи и свой ли он.
fn mode(shot: &Shot, is: &Issue) -> (Mode, bool) {
    let queue = shot.queue.as_ref();
    let always = shot.how.as_ref().unwrap_or(&shot.settled).always;
    let always = always && !queue.is_some_and(|q| q.coded.contains(&is.id));
    let taken = queue.is_some_and(|q| q.mine.contains(&is.id));
    let own = taken || rate::MODES.iter().any(|label| is.labels.iter().any(|l| l == label));
    let mode = if taken || rate::mine(is) {
        Mode::Mine
    } else if rate::steps(is, always) {
        Mode::Step
    } else if rate::stops(is, false) {
        Mode::Stop
    } else {
        Mode::Auto
    };
    (mode, own)
}

/// Перед каким шагом задача стоит и ждёт разрешения.
fn held_before(parked: &Parked) -> Option<Before> {
    match parked.why {
        Why::Check { flaw: Flaw::Held { before, .. }, .. } => Some(before),
        _ => None,
    }
}

/// Встанет ли сданная задача перед этим шагом: своим режимом, правилом вида или «всегда».
fn stops_before(shot: &Shot, is: &Issue, step: Before) -> bool {
    let how = shot.how.as_ref().unwrap_or(&shot.settled);
    kinds::before(step, is, how.always, &how.rules, None, &Touched::default())
}

/// Покажет ли задача план до кода. Взятую себе человек пишет без плана.
fn code_stop(shot: &Shot, is: &Issue) -> bool {
    let (how, queue) = (shot.how.as_ref().unwrap_or(&shot.settled), shot.queue.as_ref());
    let coded = queue.is_some_and(|q| q.coded.contains(&is.id));
    mode(shot, is).0 != Mode::Mine && kinds::before_code(is, how.always, &how.rules, coded)
}

/// «Делаю сам».
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mine {
    pub since: Timestamp,
    /// Рабочая копия от папки проекта; `None` — ещё готовится.
    pub folder: Option<String>,
    /// Прошло ли проверку проекта последнее сохранённое; `None` — ещё не проверяли.
    pub passed: Option<bool>,
    /// Конец вывода этой проверки или почему её не было.
    pub tail: String,
    /// Почему сданное не влито.
    pub flaw: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Epic {
    pub id: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limit {
    /// Сколько процентов потрачено.
    pub used: u32,
    pub resets: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub at: Timestamp,
    pub issue: Option<String>,
    pub text: String,
    pub by: By,
}

/// От кого событие: цвет его точки в ленте.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    Agent,
    Program,
    You,
}

/// Всё о выбранной задаче.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    pub id: String,
    pub number: String,
    pub title: String,
    pub mark: Mark,
    pub program: bool,
    pub complexity: Option<Level>,
    /// Как [`Row::risky`].
    pub risky: bool,
    /// Номера открытых задач, после которых эта может начаться, и тех, что ждут её.
    pub after: Vec<String>,
    pub before: Vec<String>,
    /// Что с задачей сейчас.
    pub words: String,
    /// Как [`Row::step`].
    pub step: Option<u8>,
    /// Сколько задача в нынешнем шаге, если идёт или ждёт человека.
    pub time_here: Option<Clock>,
    /// Чего задача ждёт от человека.
    pub ask: Option<Ask>,
    /// Ответ лежит на доске, очередь его ещё не прочла.
    pub sent: bool,
    /// Живая сессия задачи: к ней подключает команда.
    pub session: Option<String>,
    /// Модель, с которой работала сессия.
    pub model: Option<String>,
    /// Как [`Row::stop`]: без человека очередь её не вольёт.
    pub stop: bool,
    pub mode: Mode,
    pub own: bool,
    /// Виды, по чьим правилам задача идёт; у задачи со своим режимом их нет.
    #[serde(default)]
    pub kinds: Vec<Kind>,
    #[serde(default)]
    pub own_kinds: Vec<String>,
    /// Очередь за задачу уже бралась: модель и усилие больше не выбирают.
    pub started: bool,
    /// С чем пойдёт сессия: выбранное задаче или по настройкам.
    pub planned: Planned,
    /// Токены всех сессий и предел задачи.
    pub tokens: Option<Tokens>,
    /// Что агент сказал о сделанном последним.
    pub report: Option<String>,
    /// Ветка и изменения: их добавляет [`changes`], снимок git не читает.
    pub changes: Option<Changes>,
    /// Сколько задача идёт с первой сессии.
    pub time: Option<Clock>,
    /// Последние события задачи, новые сверху.
    pub events: Vec<Event>,
    /// Когда задача готова: критерии приёмки по одному.
    pub criteria: Vec<String>,
    /// Последние действия агента из журнала сессии, новые сверху.
    pub doing: Vec<Deed>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Deed {
    pub at: Timestamp,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Planned {
    /// `None` — ещё не известна: задачу не оценивали или модель аккаунта.
    pub model: Option<String>,
    pub effort: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tokens {
    pub spent: u64,
    pub cap: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AskKind {
    Question,
    Dialog,
    /// Ждёт разрешения пойти дальше: к шагу [`Ask::before`].
    Held,
    /// Работа не прошла проверку.
    Check,
    /// Вернуть задачу — значит согласиться с тем, что сделала сессия.
    Consent,
    /// Показывает план: кода ещё нет, его начнут после согласия.
    Plan,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ask {
    pub kind: AskKind,
    /// Перед каким шагом задача стоит, если это остановка.
    #[serde(default)]
    pub before: Option<Before>,
    /// Задачу можно вернуть без ответа словами.
    pub retry: bool,
    /// Когда задачу отложили с этим вопросом; `None` — диалог открыт в самой сессии.
    pub since: Option<Timestamp>,
    /// Вопрос агента или то, что не так.
    pub title: String,
    pub details: String,
    /// Готовые ответы, если сессия их назвала.
    pub options: Vec<String>,
    /// Очередь примет ответ словами.
    pub answers: bool,
    /// Отдать модели сильнее; `None` — пункта нет.
    pub stronger: Option<Stronger>,
    /// Критерий, который можно убрать: задача не проходит по нему одному.
    pub criterion: Option<String>,
    /// `queue.stronger`; `None` — задача не стоит на проверке, и спрашивать незачем.
    pub auto: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stronger {
    pub model: String,
    /// Обычный расход задачи такой сложности.
    pub tokens: Option<u64>,
}

/// Запись живёт дольше своей остановки, поэтому сверяется с тем, чем очередь занята сейчас.
fn land(shot: &Shot, how: &How) -> Option<Land> {
    let queue = shot.queue.as_ref()?;
    let held = shot.landing.as_ref()?;
    if !held.awaits(queue) {
        return None;
    }
    let epic = shot.forest.as_ref().and_then(|f| f.get(&held.name));
    Some(Land {
        id: held.name.clone(),
        title: line(epic.map_or(&held.name, |is| &is.title)),
        base: line(&past::road(shot, how).base),
        rule: held.rule,
        since: shot.stood,
        why: held.why.as_deref().map(text),
        sent: false,
    })
}

/// Текст в несколько строк: управляющие знаки убраны, переносы на месте.
fn text(of: &str) -> String {
    plain(&of.replace('\t', "    ")).trim().to_owned()
}

/// Отмеченные пункты описания и поля критериев; нет ни одного — строки поля.
fn criteria(is: &Issue) -> Vec<String> {
    let item = |l: &str| {
        let rest = l.trim_start().strip_prefix("- [")?;
        rest.strip_prefix(" ]").or_else(|| rest.strip_prefix("x]")).map(line)
    };
    let lines = is.description.lines().chain(is.acceptance_criteria.lines());
    let mut all: Vec<String> = lines.filter_map(item).collect();
    if all.is_empty() {
        all = is.acceptance_criteria.lines().map(|l| line(l.trim_start().trim_start_matches("- "))).collect();
    }
    all.iter().map(|one| one.trim().to_owned()).filter(|one| !one.is_empty()).collect()
}

fn ask(shot: &Shot, id: &str, words: &str) -> Ask {
    let parked = shot.queue.as_ref().and_then(|q| q.parked(id));
    let (title, details) = match parked.map(|p| &p.why) {
        Some(Why::Question { .. }) => screen::question(shot, id),
        Some(why) => {
            let all = words::trouble(why);
            let (first, rest) = all.split_once('\n').unwrap_or((&all, ""));
            (first.to_owned(), rest.to_owned())
        }
        // Диалог открыт в самой сессии: на доске о нём ничего нет.
        None => (words.to_owned(), String::new()),
    };
    let why = parked.map(|p| &p.why);
    let kind = match why {
        Some(Why::Question { .. }) => AskKind::Question,
        Some(Why::Check { flaw: Flaw::Held { .. }, .. }) => AskKind::Held,
        Some(why @ Why::Check { .. }) if why.consent() => AskKind::Consent,
        Some(Why::Check { .. }) => AskKind::Check,
        Some(Why::Plan { .. }) => AskKind::Plan,
        Some(Why::Dialog) | None => AskKind::Dialog,
        Some(_) => AskKind::Other,
    };
    let engine = shot.queue.as_ref().map(|q| Engine::new(q.clone()));
    Ask {
        kind,
        before: parked.and_then(held_before),
        retry: engine.as_ref().is_some_and(|e| e.takes_retry(id)),
        since: parked.map(|p| p.since),
        title: text(&title),
        details: text(&details),
        options: screen::options(shot, id).iter().map(|o| text(o)).collect(),
        answers: engine.is_some_and(|e| e.takes_answer(id)),
        stronger: screen::stronger(shot, id)
            .map(|level| Stronger { model: level.model().into(), tokens: screen::usual_tokens(shot, id) }),
        criterion: shot.unmet.get(id).map(|what| text(what)),
        auto: (kind == AskKind::Check).then(|| shot.setting("queue.stronger").on()),
    }
}

fn edited(shot: &Shot) -> u32 {
    let mut hash = DefaultHasher::new();
    for is in shot.forest.iter().flat_map(Forest::issues) {
        (&is.id, &is.title, &is.description, &is.acceptance_criteria, &is.labels, &is.parent).hash(&mut hash);
        std::mem::discriminant(&is.status).hash(&mut hash);
    }
    let queue = shot.queue.iter();
    let taken = queue.flat_map(|q| q.jobs.iter().map(|j| &j.issue).chain(q.parked.iter().map(|p| &p.issue)));
    taken.for_each(|id| id.hash(&mut hash));
    // Половины хеша хватает, а число побольше страница прочтёт неточно.
    hash.finish() as u32
}

/// Номер задачи так, как его показывают строки.
fn short(shot: &Shot, id: &str) -> String {
    let ids = shot.forest.as_ref().map(Forest::listed).unwrap_or_default();
    id.strip_prefix(list::prefix(&ids)).unwrap_or(id).to_owned()
}

/// С какой моделью и усилием пойдёт сессия задачи.
fn planned(shot: &Shot, is: &Issue) -> Planned {
    let how = shot.how.as_ref().filter(|_| shot.queue.is_some()).unwrap_or(&shot.settled);
    let raised = shot.queue.as_ref().map_or(&shot.raised, |q| &q.raised).get(&is.id).map(|r| r.level);
    let model = rate::pinned(is, rate::MODEL_PIN).filter(|_| raised.is_none()).or(how.model.as_deref());
    let effort = rate::pinned(is, rate::EFFORT_PIN).or(how.effort.as_deref());
    let plan = how.picks.planned(rate::Asked { model, effort, advisor: how.advisor.as_deref() }, Level::of(is), raised);
    let named = |of: Option<Option<&str>>| of.flatten().map(line);
    Planned {
        model: model.map(line).or_else(|| named(plan.model)),
        effort: effort.map(line).or_else(|| named(plan.effort)),
    }
}

/// Токены и время всех сессий задачи, что очередь вела.
fn cost(shot: &Shot, id: &str) -> (u64, Option<Clock>) {
    let runs: Vec<_> = shot.runs.iter().filter(|r| r.issue == id && !r.side()).collect();
    let mut spend = Spend::default();
    for r in &runs {
        spend += shot.journals.get(&r.session).map_or(r.total.spend, Journal::spend);
    }
    let time = runs.iter().map(|r| r.started).min().map(|from| {
        let marks = shot.marks(id);
        let going = shot.queue.as_ref().is_some_and(|q| q.job(id).is_some() || q.parked(id).is_some());
        let ended = runs.iter().filter_map(|r| r.ended).max().filter(|_| !going);
        // У очереди, что никто не ведёт, последняя отметка — о том, что дальше время не идёт.
        let left = marks.last().filter(|m| m.phase == Phase::Closed).map(|m| m.at).filter(|_| going);
        let to = ended.or(left).map(|to| to.max(from));
        // Пока задача была закрыта, время не шло.
        let mut at = from;
        let mut clock = Clock::default();
        for (mark, next) in marks.iter().zip(marks.iter().skip(1).map(Some).chain([None])) {
            if mark.phase != Phase::Closed || to.is_some_and(|to| mark.at >= to) {
                continue;
            }
            clock.secs += Clock::of(&shot.sleeps, at, Some(mark.at.max(at))).secs;
            at = next.map_or_else(|| to.unwrap_or(mark.at), |n| n.at).max(at);
        }
        let rest = Clock::of(&shot.sleeps, at, to.map(|to| to.max(at)));
        Clock { secs: clock.secs + rest.secs, since: rest.since }
    });
    (spend.tokens(), time)
}

/// Начало минуты. Слова задач зависят от времени и считаются от него: они меняются не чаще раза в неё.
fn minute(now: Timestamp) -> Timestamp {
    Timestamp::from_second(now.as_second().div_euclid(60) * 60).unwrap_or(now)
}

fn mine(queue: &Queue, parked: &Parked) -> Option<Mine> {
    let flaw = match &parked.why {
        Why::Taking => None,
        Why::Mine { flaw } => flaw.as_ref(),
        _ => return None,
    };
    let trial = queue.trials.get(&parked.issue);
    let ready = parked.why != Why::Taking && !matches!(flaw, Some(Flaw::Failed { .. }));
    Some(Mine {
        since: parked.since,
        folder: ready.then(|| format!(".claude/worktrees/{}", rules::task_branch(&parked.issue))),
        passed: trial.and_then(|t| t.passed),
        tail: trial.map(|t| text(&t.tail)).unwrap_or_default(),
        flaw: flaw.map(|f| text(&words::flaw(f))),
    })
}

/// Задача ждёт человека: его ждут и тогда, когда очередь никто не ведёт.
fn waits_for_person(shot: &Shot, id: &str) -> bool {
    match shot.marks(id).last() {
        Some(mark) => mark.phase == Phase::Human,
        // Без отметок остаётся причина, по которой задачу отложили.
        None => shot.queue.as_ref().and_then(|q| q.parked(id)).is_some_and(|p| !p.why.returns()),
    }
}

/// Переносы и управляющие знаки чужого текста не должны ломать строку.
fn deeds(journal: &Journal) -> Vec<Deed> {
    journal.recent().map(|d| Deed { at: d.at, text: line(&words::did(&d.what)) }).collect()
}

fn line(text: &str) -> String {
    plain(&text.replace(['\n', '\t'], " "))
}

/// Кто вёл задачу, когда событие случилось: по отметкам её этапов. Событие обо всей очереди — от программы.
fn event(shot: &Shot, e: &board::Event) -> Event {
    let marks = e.issue.as_deref().map(|id| shot.marks(id)).unwrap_or_default();
    let by = match marks.iter().rev().find(|m| m.at <= e.at).map(|m| m.phase) {
        Some(Phase::Works) => By::Agent,
        Some(Phase::Human) => By::You,
        _ => By::Program,
    };
    Event { at: e.at, issue: e.issue.as_deref().map(line), text: line(headline(&e.text)), by }
}

/// Из чего делаются строки списков.
struct Rows<'a> {
    shot: &'a Shot,
    forest: &'a Forest,
    /// Начало ID, общее для всех: имя проекта.
    same: &'a str,
    /// «Эпик.» в очереди эпика: её задачи различает то, что дальше. В общих списках пусто.
    epic: &'a str,
}

impl Rows<'_> {
    fn number<'i>(&self, id: &'i str) -> &'i str {
        let inside = id.strip_prefix(self.epic).filter(|_| !self.epic.is_empty());
        inside.or_else(|| id.strip_prefix(self.same)).unwrap_or(id)
    }

    fn row(&self, is: &Issue, mark: Mark, words: &str) -> Row {
        Row {
            id: line(&is.id),
            number: line(self.number(&is.id)),
            title: line(list::own_title(is)),
            priority: is.priority,
            mark,
            words: line(words),
            waits_for: Vec::new(),
            complexity: Level::of(is),
            risky: rate::risky(is),
            bug: is.issue_type == "bug",
            stop: stops_before(self.shot, is, Before::Merge),
            mode: mode(self.shot, is).0,
            own: mode(self.shot, is).1,
            epic: self.epic(&is.id),
            groups: is.labels.iter().filter_map(|l| l.strip_prefix(GROUP_PREFIX)).map(line).collect(),
            depth: 0,
            program: mark == Mark::Works && self.shot.checking(&is.id),
            step: None,
            steps: Vec::new(),
            session: None,
            retry: None,
            defer: false,
            stops: Vec::new(),
            asks: false,
            held: None,
            paused: None,
            mine: None,
            take: false,
        }
    }

    fn epic(&self, id: &str) -> Option<Epic> {
        let top = self.forest.get(self.forest.spec(id).filter(|top| *top != id)?)?;
        Some(Epic { id: line(&top.id), title: line(list::own_title(top)) })
    }

    fn done(&self) -> Vec<Row> {
        let kind = |is: &&Issue| !matches!(is.issue_type.as_str(), "epic" | "event") && !is.is_template;
        let mut closed: Vec<&Issue> = self.forest.issues().filter(|is| is.closed()).filter(kind).collect();
        closed.sort_by(|a, b| b.closed_at.cmp(&a.closed_at).then_with(|| a.id.cmp(&b.id)));
        closed.into_iter().map(|is| self.row(is, Mark::Done, words::state(Mark::Done))).collect()
    }

    fn listed(&self, l: &Line, parent: Option<&str>) -> Option<Row> {
        let words = words::listed(l, parent, |id| self.number(id));
        let mut row = self.row(self.forest.get(&l.id)?, l.mark, &words);
        row.waits_for = l.waits_for.iter().map(|id| line(id)).collect();
        Some(row)
    }

    fn sections(&self, lines: &[Line]) -> Vec<Section> {
        let keys: Vec<_> =
            lines.iter().map(|l| (l.id.as_str(), l.home, l.waits_for.iter().map(String::as_str).collect())).collect();
        let places = list::arrange(&keys);
        let section = |mark: Mark| {
            let inside = places.iter().filter(|p| p.part == mark);
            let rows = inside.clone().filter_map(|p| {
                let parent = p.under.map(|i| lines[i].id.as_str());
                Some(Row { depth: p.depth, ..self.listed(&lines[p.at], parent)? })
            });
            let count = inside.filter(|p| p.depth == 0).count();
            Section { mark, name: words::part(mark).into(), count, rows: rows.collect() }
        };
        Mark::ALL.map(section).into_iter().filter(|s| !s.rows.is_empty()).collect()
    }

    /// Строка очереди с её шагом и путём.
    fn walked(&self, row: Row, step: Option<u8>, whole: &[Step]) -> Row {
        let mut steps = past::own(self.shot, &row.id, step, row.mark == Mark::Yours);
        steps.extend_from_slice(whole);
        let id = row.id.as_str();
        let open = row.mark != Mark::Done;
        let queue = self.shot.queue.as_ref();
        let parked = queue.and_then(|q| q.parked(id));
        let held =
            queue.is_some_and(|q| q.job(id).is_some()) || parked.is_some_and(|p| p.why.returns() || p.why.open());
        let how = self.shot.how.as_ref().unwrap_or(&self.shot.settled);
        let mut stops = Vec::new();
        // Спрашивают перед тем, как взять задачу; взятую уже не спросят.
        let shows_plan = self.forest.get(id).is_some_and(|is| code_stop(self.shot, is))
            && !queue.and_then(|q| q.plans.get(id)).is_some_and(|p| p.agreed);
        if open && (how.ask && step.is_none() || shows_plan) {
            stops.push(StepName::Code);
        }
        for before in Before::ALL.into_iter().filter(|_| open) {
            if self.forest.get(id).is_some_and(|is| stops_before(self.shot, is, before)) {
                stops.push(StepName::from(before));
            }
        }
        let asks =
            row.mark == Mark::Yours && parked.is_none_or(|p| matches!(p.why, Why::Question { .. } | Why::Dialog));
        let paused = parked.and_then(|p| match p.why {
            Why::Limit { until } | Why::Server { until } => Some(until),
            _ => None,
        });
        Row {
            step,
            steps,
            session: self.shot.known().agent(id).filter(|_| open).map(|a| line(&a.id)),
            retry: queue
                .filter(|q| Engine::new((*q).clone()).takes_retry(id))
                .and_then(|q| q.parked(id))
                .map(|p| p.since),
            defer: open && !held,
            stops,
            asks,
            held: parked.and_then(held_before),
            paused,
            mine: queue.zip(parked).and_then(|(q, p)| mine(q, p)),
            // Без записи об очереди не узнать, есть ли у задач свои копии.
            take: open
                && queue
                    .zip(self.shot.how.as_ref())
                    .is_some_and(|(q, how)| Engine::new(q.clone()).takes_over(id, self.forest, how.no_branch).is_ok()),
            ..row
        }
    }

    /// Задачи набора очереди без убранных. У очереди по всему проекту закрытое до неё — не её.
    fn queue(&self, lines: &[Line]) -> Vec<Row> {
        let (Some(queue), Some(set)) = (&self.shot.queue, self.shot.set()) else { return Vec::new() };
        let lines: HashMap<&str, &Line> = lines.iter().map(|l| (l.id.as_str(), l)).collect();
        let whole = queue.target == Target::Project;
        let whole_steps = past::whole(self.shot, queue);
        let row = |id: &str, closed: bool| {
            let is = self.forest.get(id)?;
            let mine = queue.done.iter().any(|d| d == id);
            if closed && !mine && whole && is.closed_at.is_none_or(|at| at < queue.started) {
                return None;
            }
            if closed || mine {
                return Some(self.walked(self.row(is, Mark::Done, words::state(Mark::Done)), Some(4), &whole_steps));
            }
            let l = lines.get(id)?;
            let row = self.listed(l, None)?;
            // Раздела рядом нет: состояние называет сама строка. У ждущей — те, кого она ждёт.
            let words = if l.mark == Mark::Waits && !row.words.is_empty() { row.words.clone() } else { line(&l.words) };
            Some(self.walked(Row { words, ..row }, self.shot.step(id), &whole_steps))
        };
        let kept = set.0.iter().filter(|r| !queue.dropped.contains(&r.id));
        kept.filter_map(|r| row(&r.id, r.closed)).collect()
    }
}

impl View {
    pub fn of(shot: &Shot, now: Timestamp) -> Self {
        let now = minute(now);
        let how = shot.how.as_ref().unwrap_or(&shot.settled);
        let running = shot.running && shot.queue.is_some();
        let known = Known { now, ..shot.known() };
        let lines = shot.forest.as_ref().map(|forest| list::flat(forest, &known)).unwrap_or_default();
        // Работа и проверки очереди, что никто не ведёт, стоят там, где её вели в последний раз.
        let end = |id: &str| (!running && !waits_for_person(shot, id)).then_some(shot.seen).flatten();
        let since = |id: &str| {
            let queue = shot.queue.as_ref()?;
            let started = queue.job(id).map(|j| j.since).or_else(|| queue.parked(id).map(|p| p.since))?;
            Some(shot.marks.get(id).and_then(|m| m.last()).map_or(started, |m| m.at))
        };
        let time = |id: &str, from: Timestamp| Clock::of(&shot.sleeps, from, end(id).map(|end| end.max(from)));
        let going = lines.iter().filter(|l| matches!(l.mark, Mark::Works | Mark::Yours));
        let going = going.filter_map(|l| {
            Some(Now {
                id: line(&l.id),
                title: line(&l.title),
                mark: l.mark,
                words: line(&l.words),
                program: l.mark == Mark::Works && shot.checking(&l.id),
                time: time(&l.id, since(&l.id)?),
                session: shot.known().agent(&l.id).map(|a| line(&a.id)),
            })
        });
        let going = going.collect();
        let (queue, sections, done) = match &shot.forest {
            Some(forest) => {
                let ids = forest.listed();
                let rows = Rows { shot, forest, same: list::prefix(&ids), epic: "" };
                let epic = match shot.queue.as_ref().map(|q| &q.target) {
                    Some(Target::Epic(id)) => format!("{id}."),
                    _ => String::new(),
                };
                (Rows { epic: &epic, ..rows }.queue(&lines), rows.sections(&lines), rows.done())
            }
            None => Default::default(),
        };
        let limit = |span: Span| {
            let (_, limits) = shot.limits.as_ref()?;
            // Окно лимита одной модели — не общий лимит; сброшенное уже ничего не говорит.
            let window = limits.0.iter().find(|w| w.span == span && w.model.is_none() && w.resets > now)?;
            Some(Limit { used: window.used.round() as u32, resets: window.resets })
        };
        let events = shot.events[shot.events.len().saturating_sub(EVENTS)..].iter().map(|e| event(shot, e));
        let progress = shot.queue.as_ref().zip(shot.forest.as_ref()).map(|(queue, forest)| {
            let title = match &queue.target {
                Target::Epic(id) => Some(line(forest.get(id).map_or(id, |epic| &epic.title))),
                Target::Group(name) => Some(line(name)),
                Target::Project => None,
            };
            Progress { title, parts: shot.progress() }
        });
        let places = past::places(shot);
        let forecast = past::forecast(shot, &places, now);
        let next = shot.forest.as_ref().map(|forest| past::next(shot, forest, forecast.as_ref())).unwrap_or_default();
        Self {
            project: line(&shot.project),
            running,
            paused: shot.queue.as_ref().is_some_and(|q| q.pause.is_some()),
            resume: None,
            accept: how.accepts(),
            always: how.always,
            land: land(shot, how),
            road: past::road(shot, how),
            unreleased: Vec::new(),
            version: None,
            card: None,
            reading: shot.forest.is_none(),
            edited: edited(shot),
            progress,
            now: going,
            queue,
            sections,
            done,
            five_hours: limit(Span::Session),
            week: limit(Span::Week),
            events: events.collect(),
            forecast,
            places,
            asked: past::asked(shot),
            next,
            chain: shot.chain,
            begins: shot.queue.as_ref().filter(|q| q.begin.is_some_and(|at| at > now)).map(|q| board::Plan {
                target: q.target.clone(),
                at: q.begin,
                parallel: how.parallel,
                accept: how.accepts(),
                always: how.always,
                alone: q.alone,
            }),
            planned: shot.plan.clone(),
            troubles: shot.troubles.values().map(|why| line(why)).collect(),
        }
    }

    /// Называет команду, если очередь проекта `project` есть, а вести её некому.
    pub fn at(mut self, project: &Path) -> Self {
        let stopped = !self.running && self.progress.is_some();
        self.resume = stopped.then(|| words::at_project("bdvr resume", project));
        self
    }

    /// Добавляет карточку задачи `id`; `demands` — поручения, которые очередь ещё не прочла.
    pub fn about(mut self, shot: &Shot, id: &str, demands: &[Demand]) -> Self {
        let listed = self.sections.iter().flat_map(|s| s.rows.iter().map(move |r| (r, s.name.as_str())));
        let queued = self.queue.iter().find(|r| r.id == id);
        let done = || self.done.iter().find(|r| r.id == id).map(|r| (r, ""));
        let found = queued.map(|r| (r, "")).or_else(|| listed.clone().find(|(r, _)| r.id == id)).or_else(done);
        self.card = found.map(|(row, section)| {
            let words = if row.words.is_empty() { section.to_owned() } else { row.words.clone() };
            let ask = (row.mark == Mark::Yours && row.mine.is_none()).then(|| ask(shot, id, &words));
            let answered = |d: &Demand| matches!(d, Demand::Answer { issue, .. } if issue == id);
            let (spent, time) = cost(shot, id);
            let is = shot.forest.as_ref().and_then(|f| f.get(id));
            let how = shot.how.as_ref().unwrap_or(&shot.settled);
            let bug = is.is_some_and(|is| is.issue_type == "bug");
            let cap = if bug { how.cap_tokens.min(how.cap_tokens_bug) } else { how.cap_tokens };
            let queue = shot.queue.as_ref();
            let taken =
                queue.is_some_and(|q| q.job(id).is_some() || q.parked(id).is_some() || q.done.iter().any(|d| d == id));
            let events = shot.events.iter().rev().filter(|e| e.issue.as_deref() == Some(id)).take(CARD_EVENTS);
            let how = shot.how.as_ref().unwrap_or(&shot.settled);
            let (kinds, own_kinds) = is.map(|is| how.rules.ruling(is, None, &Touched::default())).unwrap_or_default();
            Card {
                kinds,
                own_kinds,
                id: row.id.clone(),
                number: row.number.clone(),
                title: row.title.clone(),
                mark: row.mark,
                program: row.program,
                complexity: row.complexity,
                risky: row.risky,
                after: row.waits_for.iter().map(|w| short(shot, w)).collect(),
                before: listed
                    .clone()
                    .filter(|(r, _)| r.waits_for.contains(&row.id))
                    .map(|(r, _)| r.number.clone())
                    .collect(),
                step: shot.step(id).or(row.step),
                time_here: self.now.iter().find(|n| n.id == id).map(|n| n.time),
                sent: ask.is_some() && demands.iter().any(answered),
                ask,
                words,
                session: shot.known().agent(id).map(|a| line(&a.id)),
                model: screen::ran(shot, id).map(line),
                stop: row.stop,
                mode: row.mode,
                own: row.own,
                started: taken || row.mark == Mark::Done || shot.runs.iter().any(|r| r.issue == id && !r.side()),
                planned: is.map(|is| planned(shot, is)).unwrap_or_default(),
                tokens: (spent > 0).then_some(Tokens { spent, cap: u64::from(cap) * 1_000_000 }),
                report: screen::last_words(shot, id).map(|(_, said)| text(&said)).filter(|said| !said.is_empty()),
                changes: None,
                time,
                events: events.map(|e| event(shot, e)).collect(),
                criteria: is.map(criteria).unwrap_or_default(),
                doing: shot.known().journal(id).map(deeds).unwrap_or_default(),
            }
        });
        self
    }
}
