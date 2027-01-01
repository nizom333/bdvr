//! Цикл очереди: смотрит на мир, спрашивает движок и выполняет его решения.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail, ensure};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use crate::board::{Delay, Demand, Reason};
use crate::claude::{Agent, Unlisted};
use crate::decided::{self, Case, Decided};
use crate::dolt::Down;
use crate::engine::{
    AFTER_SLEEP, Cost, Decision, Engine, Job, LAUNCH_GRACE, Parked, Patience, Pause, Queue, Raise, Saved, Session,
    State, Tried, View, WholeRun, Why, Words,
};
use crate::finish::Flaw;
use crate::forest::{Forest, Hold, Target};
use crate::hours::{Habits, Week};
use crate::journal::Pulse;
use crate::kinds::{self, Past};
use crate::machine::Strain;
use crate::model::{Issue, PART_PREFIX};
use crate::pace::{Cause, Limits};
use crate::plan::Plan;
use crate::rate::{self, Level};
use crate::report::Report;
use crate::sessions::SILENT;
use crate::spans::Phase;
use crate::words;

const TICK: Duration = Duration::from_secs(2);

/// Когда снова смотреть, что изменила спросившая задача, если git не ответил.
const LOOK_AGAIN: SignedDuration = SignedDuration::from_mins(1);

const ANSWERED: &str = "на вопрос ответили в комментариях";
const TASKS_EVERY: SignedDuration = SignedDuration::from_secs(10);
const SESSIONS_EVERY: SignedDuration = SignedDuration::from_secs(5);
const LIMITS_EVERY: SignedDuration = SignedDuration::from_mins(10);

/// Сколько после `bd dolt start` повторять чтение: столько остывает предохранитель bd.
const DOLT_COOLDOWN: SignedDuration = SignedDuration::from_secs(10);
const DOLT_AGAIN: SignedDuration = SignedDuration::from_mins(5);

/// Шаг длиннее этого — компьютер спал.
const SLEPT: SignedDuration = SignedDuration::from_mins(1);

/// Сколько занятая сессия не пишет в журнал, прежде чем сказать об этом.
const QUIET_TOO_LONG: SignedDuration = SignedDuration::from_mins(30);

/// Перегрузка кончилась, если компьютер свободен столько: около порога нагрузка скачет, и лента повторяла
/// бы одно и то же.
const CALM: SignedDuration = SignedDuration::from_mins(10);

/// Сколько ждать проверку безопасности: самая долгая за 20.12.2026 заняла полторы минуты.
const GUARD_TIME: SignedDuration = SignedDuration::from_mins(5);

/// Сколько решений подряд возможно на одном шаге: больше — ошибка в движке, а не работа.
const MAX_DECISIONS: usize = 100;

/// Память о задаче вне очереди: доска и сессии Claude.
pub trait Memory {
    /// Прежние расход, READY и подъём больше не в счёт, а законченные сессии остановлены, даже если их
    /// процесс ещё жив. Работающую не обрывает.
    fn start_over(&mut self, issue: &str) -> Result<()>;
}

/// Стирает память о задаче — всю и только здесь: хранилище, забытое в одном из случаев, вернуло бы
/// прежнюю работу. Зовётся, когда задачу закрыли, открыли снова или убрали из очереди.
pub fn start_over(engine: &mut Engine, memory: &mut impl Memory, issue: &str) -> Result<()> {
    engine.start_over(issue);
    memory.start_over(issue)
}

/// Человек отдаёт задачу модели сильнее.
pub fn stronger(engine: &mut Engine, world: &mut impl World, forest: &Forest, issue: &str) {
    // Та же модель, по которой решает и сама очередь: названную человеком не перебивают.
    let session = engine.queue().parked(issue).and_then(|p| p.session.clone());
    let model = session.and_then(|s| world.chosen(forest.get(issue)?, &s));
    let level = model.and_then(|m| rate::next(&m, engine.queue().raised(issue)));
    let said = match level.filter(|level| engine.raise(issue, *level)) {
        Some(level) => words::asked_stronger(level),
        None => words::NO_STRONGER.to_owned(),
    };
    world.say(Some(issue), &said);
}

/// Чем кончилось деление задачи самой очередью.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Parted {
    /// Её уже делили, делит человек, или работа над ней начата.
    Not,
    /// ID частей по порядку.
    Into(Vec<String>),
    /// Не вышло, и почему; задача целая.
    Whole(String),
}

/// Всё, что вне очереди.
pub trait World: Memory {
    fn now(&self) -> Timestamp;
    /// Сколько компьютер не спал: во сне эти часы стоят. Расхождение с `now` и есть сон.
    fn uptime(&self) -> Duration;
    fn sleep(&mut self, d: Duration);
    /// Срок, который меряют по часам, а не по работе сессии. Тестам настоящей программы незачем
    /// ждать его целиком.
    fn brief(&self, d: SignedDuration) -> SignedDuration {
        d
    }
    /// Пояс, по которому считают часы очереди: человек мог переехать, пока она идёт.
    fn zone(&self) -> TimeZone {
        TimeZone::system()
    }
    /// Как часто перечитывать список. Тестам настоящей программы ждать незачем и здесь: в них всё
    /// отвечает сразу.
    fn every(&self, d: SignedDuration) -> SignedDuration {
        d
    }
    fn tasks(&mut self) -> Result<Vec<Issue>>;
    /// Поднять остановленный сервер базы Dolt.
    fn start_dolt(&mut self) -> Result<()>;
    fn agents(&mut self) -> Result<Vec<Agent>>;
    /// Что видно в журнале сессии; `None` — журнала ещё нет.
    fn pulse(&mut self, session: &str) -> Option<Pulse>;
    /// Записывает, какие готовые задачи и почему очередь пока не начинает.
    fn delays(&mut self, delays: &[Delay]) -> Result<()>;
    /// Последнее удачное показание лимитов этого аккаунта с прежних запусков.
    fn last_limits(&mut self) -> Option<Limits> {
        None
    }
    /// Начинает читать лимиты, не дожидаясь ответа: `/usage` отвечает минутами.
    fn ask_limits(&mut self);
    /// Ответ на `ask_limits`; `None` — ещё не пришёл.
    fn limits(&mut self) -> Option<Result<Limits>>;
    /// Называет в ленте другие аккаунты человека, где для такой задачи есть запас, когда узнает о них.
    fn spare(&mut self, _issue: Option<&str>, _model: Option<&str>, _week_limit: u32) {}
    /// Сколько стоили сессии проекта, начатые с `since`, в миллионных долях доллара.
    fn spent(&mut self, since: Timestamp) -> Result<u64>;
    /// Сессии каждой задачи, пока она не сделана, и чего стоила каждая; без ревью и оценки.
    fn costs(&mut self) -> Result<HashMap<String, Vec<(String, Cost)>>>;
    /// Вопрос задачи, на который не ответили.
    fn question(&mut self, issue: &str) -> Result<Option<String>>;
    /// Последний отчёт задачи, сданный командой `bdvr report`.
    fn report(&mut self, issue: &str) -> Option<Report>;
    /// Что о задаче известно сверх её описания: по этому решают, вправе ли агент ответить на вопрос сам.
    fn touched(&mut self, is: &Issue) -> Result<Past>;
    /// Записать ответ на вопрос задачи.
    fn answer(&mut self, issue: &str, text: &str) -> Result<()>;
    /// Поручения человека, которые ещё не выполнены.
    fn demands(&mut self) -> Result<Vec<(i64, Demand)>>;
    fn settle(&mut self, demand: i64) -> Result<()>;
    /// Что человек убрал из очередей, этой и кончившихся.
    fn dropped_before(&mut self) -> Result<BTreeSet<String>>;
    /// Задачу вернули: кончившиеся очереди её больше не держат. Зовут после записи очереди.
    fn forget_dropped(&mut self, issue: &str) -> Result<()>;
    /// Оценить сложность задачи, чтобы `model` назвала её модель. Оценка стоит денег: зовётся, только
    /// когда от модели зависит, начинать ли задачу.
    fn size(&mut self, issue: &Issue);
    /// Поделить слишком большую задачу — один раз. Ошибка — задача могла остаться спрятанной, и зовут снова.
    fn split(&mut self, issue: &str) -> Result<Parted>;
    /// Модель, на которой пойдёт задача; `None` — ещё неизвестна. `raised` здесь и ниже — уровень, на
    /// который задачу подняли.
    fn model(&self, issue: &Issue, raised: Option<Level>) -> Option<String>;
    /// Модель сессии задачи, если её выбрала сама очередь; `None` — человек.
    fn chosen(&self, issue: &Issue, session: &str) -> Option<String>;
    fn launch(&mut self, issue: &Issue, raised: Option<Level>) -> Result<String>;
    fn wake(&mut self, issue: &str, session: &str, words: &Words) -> Result<String>;
    /// Закрыть сессию `old` и начать вместо неё новую в той же рабочей копии. `flaw` — что нашла
    /// последняя проверка, если `words` не о ней.
    fn renew(
        &mut self,
        issue: &Issue,
        old: &str,
        words: &Words,
        flaw: Option<&Flaw>,
        raised: Option<&Raise>,
    ) -> Result<String>;
    /// Начать проверку и слияние готовой работы, не дожидаясь их конца. Уже начатую не повторяет.
    /// С `hold` проверяет проект сразу, а вливает только после `merge`. `mine` — код писал человек:
    /// незакоммиченное коммитит очередь.
    fn check(&mut self, issue: &Issue, agreed: Vec<String>, hold: bool, mine: bool);
    /// Подготовить рабочую копию задачи человеку и сказать, где она.
    fn prepare(&mut self, issue: &Issue) -> Result<()>;
    /// Отпечаток сохранённого в этой копии и всё ли в ней закоммичено; `None` — не узнать.
    fn saved(&mut self, issue: &str) -> Option<(u64, bool)>;
    /// Начать проверку сохранённого, не дожидаясь её конца.
    fn trial(&mut self, issue: &Issue);
    /// Такие проверки, что закончились с прошлого раза (`Engine::tried`).
    fn tried(&mut self) -> Vec<(String, Tried)>;
    /// Разрешает вливать; `stirred` — сначала сверить, тот ли код проверен.
    fn merge(&mut self, issue: &str, stirred: bool);
    /// Останавливает проверку, которой не разрешили вливать; ответит она через `checked`.
    fn drop_check(&mut self, issue: &str);
    /// Изменилась ли работа с тех пор, как её начали проверять.
    fn changed(&mut self, issue: &str) -> Result<bool>;
    /// Дошёл ли код закрытой задачи до общей ветки.
    fn landed(&mut self, issue: &str) -> Result<bool>;
    /// Проверки, которые закончились с прошлого раза: работа влита, а задача закрыта — или что
    /// помешало.
    fn checked(&mut self) -> Vec<(String, Result<(), Flaw>)>;
    /// Начать составлять план задачи, не дожидаясь ответа: `before` — прежний план и замечания к нему.
    fn plan(&mut self, issue: &Issue, before: &Plan);
    /// Планы, составленные с прошлого раза: пункты — или почему плана нет.
    fn planned(&mut self) -> Vec<(String, Result<Vec<String>, String>)>;
    /// Из-за чего ещё позвать человека: само это не решится, а очередь идёт дальше и о нём не знает.
    fn calls(&mut self) -> Vec<String> {
        Vec::new()
    }
    /// Все задачи сделаны: проверить целое и закрыть эпик, не дожидаясь конца проверки.
    fn end(&mut self, may_start: bool) -> End;
    /// У задачи появилась сессия `session` или продолжена прежняя.
    fn started(&mut self, issue: &str, session: &str) -> Result<()>;
    /// Последние сессии незаконченных задач, запущенные до `since`: задача → сессия и когда запущена.
    fn former(&mut self, since: Timestamp) -> Result<HashMap<String, (String, Timestamp)>>;
    /// Сессии, запущенные на других аккаунтах, чем у очереди.
    fn away(&self) -> HashSet<String>;
    /// Задача сделана: записать, чего стоила её сессия и что сказал агент.
    fn finished(&mut self, issue: &str, session: Option<&str>) -> Result<()>;
    /// Закрыть сессию, которая пока не нужна: она держит память.
    fn retire(&mut self, session: &str) -> Result<()>;
    /// Идёт ли ещё проверка безопасности того, что закоммитила сессия.
    fn guarded(&mut self, agent: &Agent) -> Result<bool>;
    /// Идёт ли у сессии команда — по её процессам.
    fn running(&mut self, agent: &Agent) -> Result<bool>;
    /// Чего не хватает компьютеру; `None` — новую сессию он потянет.
    fn overloaded(&mut self) -> Option<Strain>;
    /// Свободное место в байтах там, где создаётся рабочая копия задачи; `None` — копии не будет
    /// или узнать не вышло.
    fn free_space(&mut self) -> Option<u64>;
    /// Файл программы, которая ведёт очередь, заменили.
    fn replaced(&self) -> bool {
        false
    }
    /// Не давать компьютеру уснуть — или больше не мешать.
    fn keep_awake(&mut self, on: bool);
    /// Процесс просят закончиться: Ctrl+C, kill, закрытый терминал.
    fn interrupted(&self) -> bool {
        false
    }
    fn save(&mut self, queue: &Queue) -> Result<()>;
    /// Позвать человека уведомлением: одна строка о задаче, а без неё — об очереди.
    fn call(&mut self, issue: Option<&str>, why: &str) -> Result<()>;
    /// Сказать человеку, что произошло с задачей, а без неё — с очередью.
    fn say(&mut self, issue: Option<&str>, text: &str);
    /// Когда сессия вместе с помощниками в последний раз писала в журнал.
    fn wrote(&mut self, _session: &str) -> Option<Timestamp> {
        None
    }
    /// С `at` задача в `phase`: по отметкам раскладывается её время.
    fn phase(&mut self, _issue: &str, _at: Timestamp, _phase: Phase) {}
    /// Компьютер проспал это время.
    fn slept(&mut self, _from: Timestamp, _to: Timestamp) {}
    /// Что очередь делает, глядя на часы человека и на компьютер: `resume` меняет это и у идущей.
    fn habits(&self) -> Habits {
        Habits::default()
    }
    /// Работает ли компьютер от батареи; `None` — не узнать, и тогда это ничему не мешает.
    fn on_battery(&mut self) -> Option<bool> {
        Some(false)
    }
    /// Остановилась ли очередь на готовом, которому нужно только слово человека.
    fn asks_to_land(&self) -> bool {
        false
    }
    /// Прислать утренние итоги, если пора: зовут на каждом обороте.
    fn morning(&mut self) {}
    /// Очередь решила это без человека.
    fn decided(&mut self, _one: Decided) {}
}

#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub parallel: usize,
    /// `queue.ahead`.
    pub ahead: bool,
    pub ask: bool,
    /// `queue.hours`.
    pub hours: Week,
    /// Общей ветки нет: задачи идут по одной, прямо в папке проекта.
    pub alone: bool,
    /// Не начинать новых задач, пока лимит тратится быстрее времени.
    pub pace: bool,
    /// Сколько процентов недельного лимита тратить: дальше новых задач не начинать.
    pub week_limit: u32,
    /// Потолок задачи — на все её сессии вместе.
    pub cap: Cost,
    pub cap_bug_tokens: u64,
    /// Со свободным местом меньше этого, в байтах, новую задачу не начинать.
    pub min_free: u64,
    /// С контекстом больше этого, в токенах, исправляет новая сессия; `None` — всегда прежняя.
    pub fresh_above: Option<u64>,
    pub patience: Patience,
    /// На паузе ждать поручения, а не выходить.
    pub stay: bool,
}

/// Чем кончается набор, все задачи которого сделаны.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum End {
    Done,
    /// Проверка целого идёт.
    Running,
    /// В наборе появилась новая задача.
    More,
    /// Дальше решает человек.
    Stuck(String),
    /// Нужен новый прогон, а начинать его сейчас нельзя.
    Held,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Finished,
    /// Причина — в `Queue::pause`.
    Paused,
    /// Человек велел забыть очередь.
    Stopped,
    /// Процесс прервали, а очередь осталась: её продолжит resume.
    Interrupted,
}

/// Пора ли закрыть сессию сделанной задачи. Занятую не трогаем: в ней человек. Но занятой показана и
/// та, чей ход с READY закончен, а её команда ещё идёт в фоне: сервер разработки не кончился бы сам.
/// Слова человека READY снимают, поэтому журнал читается сейчас, а не берётся с начала слияния.
pub fn over(state: Option<State>, handed: impl FnOnce() -> bool) -> bool {
    match state {
        Some(State::Done) => true,
        Some(State::Working) => handed(),
        _ => false,
    }
}

/// Сдала ли сессия работу и молчит с тех пор — по её журналу.
pub fn handed(pulse: Option<Pulse>) -> bool {
    pulse.is_some_and(|p| p.ready && p.ended)
}

/// Ведёт очередь, пока она не закончится. Сбой чтения её не останавливает: она работает по
/// прежним данным и спрашивает снова.
pub fn run(engine: &mut Engine, world: &mut impl World, mut opt: Options) -> Result<Outcome> {
    let mut eyes = Eyes::open(world, engine.queue())?;
    engine.sessions(eyes.sessions(), eyes.agents_at);
    // Могла появиться новая задача, а список задач ещё прежний.
    let mut stale = false;
    // Прогон прежнего процесса кончился вместе с ним.
    if engine.queue().whole == WholeRun::Goes {
        engine.whole(WholeRun::Ran);
    }
    loop {
        if world.interrupted() {
            return Ok(Outcome::Interrupted);
        }
        if eyes.obey(engine, world, &mut opt)? {
            return Ok(Outcome::Stopped);
        }
        eyes.listen(engine, world)?;
        for (issue, result) in world.checked() {
            eyes.checking.remove(&issue);
            eyes.held.remove(&issue);
            if result.is_ok() {
                eyes.read_tasks(world);
            }
            engine.checked(&issue, result);
        }
        for (issue, result) in world.planned() {
            let before = engine.queue().clone();
            engine.planned(&issue, result, world.now());
            eyes.record(engine, world, &before)?;
        }
        for (issue, result) in world.tried() {
            let before = engine.queue().clone();
            engine.tried(&issue, result, world.now());
            eyes.tell_trial(world, &before, engine.queue(), &issue);
            eyes.record(engine, world, &before)?;
        }
        eyes.read_saved(world, engine.queue());
        stale = (stale || std::mem::take(&mut eyes.told_to_go)) && !eyes.read_tasks(world);
        let mut ending = stale;
        let stood = engine.queue().pause == Some(Pause::Closed);
        let finished = !stale && eyes.advance(engine, world, opt)?;
        // «Пауза» после согласия не должна прятать ответ прогона: иначе остановку никто не увидит. А вставшая на готовом
        // записывает, ждёт ли оно «Влить».
        let owes = match engine.queue().whole {
            WholeRun::Never => false,
            WholeRun::Goes => true,
            WholeRun::Ran => !stood,
        };
        let paused = owes && !stale && engine.queue().pause == Some(Pause::Closed) && engine.ended(&eyes.forest);
        if finished || paused {
            // На паузе только разбирают ответ: повтор прогона влил бы и то, что пришло после согласия.
            let end = world.end(finished);
            let before = engine.queue().clone();
            match end {
                End::Done => {
                    eyes.call(engine, world)?;
                    return Ok(Outcome::Finished);
                }
                End::Held => engine.whole(WholeRun::Ran),
                End::Running => {
                    engine.whole(WholeRun::Goes);
                    ending = true;
                }
                End::More => {
                    engine.more();
                    (stale, ending) = (true, true);
                }
                End::Stuck(error) => {
                    engine.whole(WholeRun::Ran);
                    engine.not_whole(error);
                }
            }
            eyes.record(engine, world, &before)?;
        }
        eyes.time_questions(engine, world);
        eyes.call(engine, world)?;
        if engine.reviews(eyes.reviewing(engine.queue())) {
            world.save(engine.queue())?;
        }
        let queue = engine.queue();
        eyes.keep_time(world, queue);
        let mut moving = queue.moving() || ending || engine.drafting();
        if queue.pause.is_some() && !moving {
            moving = engine.awaits(&eyes.view(world, queue, opt, HashSet::new()));
        }
        // Фоновая на паузе ждёт, но с заменённой программой выходит: иначе `resume` ушёл бы
        // тому же старому процессу, и на новую версию не перейти.
        let leaves = !opt.stay || eyes.quits || (queue.pause == Some(Pause::User) && world.replaced());
        if queue.pause.is_some() && leaves && !moving {
            return Ok(Outcome::Paused);
        }
        // Ждущая своего часа не даёт компьютеру уснуть: иначе ночной запуск проспали бы, как и срок вопроса.
        // Без розетки — даёт: батарея села бы раньше, чем очередь начала.
        let begins = eyes.shut.is_some() || queue.begin.is_some_and(|at| world.now() < at);
        let waits = queue.pause.is_none() && begins && !eyes.unplugged || !eyes.terms.is_empty();
        world.keep_awake((moving || waits) && world.habits().awake);
        world.morning();
        let before = mark(world);
        world.sleep(TICK);
        eyes.woke(world, before);
        if eyes.refresh(world, queue) {
            engine.sessions(eyes.sessions(), eyes.agents_at);
        }
    }
}

/// Показания обоих часов перед вызовом.
#[derive(Clone, Copy)]
struct Mark(Timestamp, Duration);

fn mark(world: &impl World) -> Mark {
    Mark(world.now(), world.uptime())
}

/// Проверка безопасности того, что закоммитила сессия.
#[derive(Debug, PartialEq, Eq)]
enum Guard {
    /// Идёт с этого времени.
    Runs(Timestamp),
    /// Шла, а сессию разбудили и агент работает: ничего не ждут, но проверка та же.
    Woken,
    /// Только что закончилась: её слов в журнале может ещё не быть.
    Ended,
    /// Не закончилась в срок: больше не ждём.
    Late,
}

/// Последнее увиденное — с временем, когда его запросили.
struct Eyes {
    forest: Forest,
    tasks_at: Timestamp,
    /// `None` — список сессий не прочитался.
    agents: Option<Vec<Agent>>,
    /// Паузу попросили у заменённой программы: доведя начатое, выйти, на чём бы очередь ни встала.
    quits: bool,
    /// Человек пустил очередь и перед этим мог завести задачу: прежнему списку задач не верить.
    told_to_go: bool,
    agents_at: Timestamp,
    pulses: HashMap<String, Pulse>,
    /// Сессии прежней очереди, которых эта ещё не вела.
    former: HashMap<String, (String, Timestamp)>,
    /// Закончившие ход сессии, чьи коммиты проверяют на безопасность.
    guards: HashMap<String, Guard>,
    /// Проверки, ждущие разрешения вливать, и последняя запись журнала сессии на их начало.
    held: HashMap<String, Option<Timestamp>>,
    /// То же, что `View::changed`.
    changed: HashSet<String>,
    /// То же, что `View::saved`.
    saved: HashMap<String, Saved>,
    limits: Limits,
    /// Когда начат последний запрос лимитов и ждём ли ещё ответа на него.
    limits_at: Timestamp,
    limits_asked: bool,
    awake: Timestamp,
    /// То же, что `View::slept` и `View::calm`.
    slept: Option<Timestamp>,
    calm: HashSet<String>,
    /// Сколько комментариев было у спросившей задачи, когда их читали.
    talks: HashMap<String, u64>,
    /// Что изменила спросившая задача: вопрос, когда смотрели и ответ, если он был.
    looks: HashMap<String, (String, Timestamp, Option<Past>)>,
    /// Вопросы, которым назван срок, и сам срок.
    terms: HashMap<(String, String), Timestamp>,
    /// Задачи, чью работу сейчас проверяют и вливают.
    checking: HashSet<String>,
    /// Оценённые раньше кода ради правил по видам.
    sized: HashSet<String>,
    /// Большие задачи, которые уже пробовали поделить; со сроком — осталась спрятанной, и тогда вернуть её
    /// целой пробуют снова.
    split: HashMap<String, Option<Timestamp>>,
    /// Что о задачах уже отмечено и какие сны ещё не записаны.
    phases: HashMap<String, Phase>,
    naps: Vec<(Timestamp, Timestamp)>,
    /// О чём человеку уже сказано, чтобы не повторять.
    told: HashSet<String>,
    /// Из-за чего новые задачи ждут сейчас; сказано об этом тоже один раз.
    waits: HashSet<String>,
    /// До какого часа очередь не берёт готовых задач; `None` — ждать нечего или некому.
    shut: Option<Timestamp>,
    /// Компьютер без розетки, а новых задач без неё не просили.
    unplugged: bool,
    /// Чего не хватает компьютеру.
    strain: Option<Strain>,
    /// Когда не хватало в последний раз и сказано ли уже об этом.
    strained: Option<Timestamp>,
    strain_told: bool,
    /// Задержки, записанные на доску; `None` — ещё ничего не записано.
    delays: Option<Vec<Delay>>,
    /// Какие задачи уже названы в ленте как ждущие общего файла.
    clashes: BTreeSet<(String, String)>,
    /// Уведомление не вышло: сказать об этом довольно одного раза.
    deaf: bool,
    /// Когда поднимали сервер базы в нынешнем сбое; удачное чтение задач его кончает.
    dolt_tried: Option<Timestamp>,
    /// Последний сбой каждого источника.
    failed: HashMap<&'static str, String>,
    /// Чего стоили прежние сессии задач и для каких нынешних это посчитано.
    past: HashMap<String, Cost>,
    past_for: Option<Vec<(String, Option<String>)>>,
    /// Задачи, которые видели закрытыми и ещё не видели открытыми снова, и по какому чтению.
    closed: HashSet<String>,
    closed_at: Option<Timestamp>,
}

impl Eyes {
    fn open(world: &mut impl World, queue: &Queue) -> Result<Self> {
        // Прежняя запись не должна выдавать себя за решения этой очереди, пока она читает задачи.
        world.delays(&[])?;
        let now = world.now();
        // Вслепую не начинаем: у задачи уже может быть сессия. А по пустому списку движок забыл бы
        // начатое и назвал эпик законченным.
        let issues = match world.tasks() {
            Err(e) if e.is::<Down>() => raise(world).map_err(|why| anyhow!(words::dolt_not_started(&why)))?,
            answer => answer?,
        };
        let begun = !(queue.jobs.is_empty() && queue.parked.is_empty() && queue.done.is_empty());
        ensure!(!issues.is_empty() || !(begun || queue.target != Target::Project), words::no_tasks());
        let mut eyes = Self {
            forest: Forest::new(issues),
            tasks_at: now,
            agents: None,
            quits: false,
            told_to_go: false,
            agents_at: now,
            pulses: HashMap::new(),
            former: world.former(queue.started)?,
            guards: HashMap::new(),
            held: HashMap::new(),
            changed: HashSet::new(),
            saved: HashMap::new(),
            limits: world.last_limits().unwrap_or_default(),
            limits_at: Timestamp::MIN,
            limits_asked: false,
            awake: now,
            slept: None,
            calm: HashSet::new(),
            talks: HashMap::new(),
            looks: HashMap::new(),
            terms: HashMap::new(),
            told: HashSet::new(),
            checking: HashSet::new(),
            sized: HashSet::new(),
            split: HashMap::new(),
            phases: HashMap::new(),
            naps: Vec::new(),
            waits: HashSet::new(),
            shut: None,
            unplugged: false,
            deaf: false,
            dolt_tried: None,
            strain: None,
            strained: None,
            strain_told: false,
            delays: None,
            clashes: BTreeSet::new(),
            failed: HashMap::new(),
            past: HashMap::new(),
            past_for: None,
            // Сделанную могли открыть снова, пока очередь никто не вёл.
            closed: queue.done.iter().cloned().collect(),
            closed_at: None,
        };
        match world.agents() {
            // Не сломанный claude, а пустой ответ: ждём следующего опроса, ничего не запуская.
            Err(e) if e.is::<Unlisted>() => eyes.agents = eyes.heard(world, "сессии", Err(e)),
            answer => eyes.agents = Some(answer.context("без списка сессий очередь не запускается")?),
        }
        eyes.read_pulses(world, queue);
        eyes.read_guards(world, queue);
        eyes.read_limits(world, true);
        Ok(eyes)
    }

    /// Значение или сбой, о котором говорится один раз, пока он не пройдёт.
    fn heard<T>(&mut self, world: &mut impl World, what: &'static str, answer: Result<T>) -> Option<T> {
        match answer {
            Ok(value) => {
                self.failed.remove(what);
                Some(value)
            }
            Err(e) => {
                let text = format!("{e:#}");
                if self.failed.get(what) != Some(&text) {
                    world.say(None, &text);
                    self.failed.insert(what, text);
                }
                None
            }
        }
    }

    /// С `since` компьютер проспал минуту или дольше: уснуть он мог и посреди вызова. Долгий вызов
    /// сам по себе не сон — у `bd` один только срок ответа минута.
    fn woke(&mut self, world: &impl World, since: Mark) {
        let up = SignedDuration::try_from(world.uptime().saturating_sub(since.1)).unwrap_or_default();
        let nap = world.now().duration_since(since.0) - up;
        if nap >= SLEPT {
            self.awake = world.now();
            self.naps.push((self.awake - nap, self.awake));
            self.slept = Some(self.awake);
        }
    }

    fn read_tasks(&mut self, world: &mut impl World) -> bool {
        let before = mark(world);
        let at = before.0;
        let answer = match world.tasks() {
            Err(e) if e.is::<Down>() => self.revive(world, e),
            answer => answer,
        };
        self.woke(world, before);
        // С `--all` в списке и закрытые: непустой проект пустым не становится.
        let known = self.forest.issues().next().is_some();
        let answer = answer.and_then(|all| {
            ensure!(!all.is_empty() || !known, words::no_tasks());
            Ok(all)
        });
        // Об остановленном сервере уже сказал `revive`, и повторять нечего.
        if answer.as_ref().is_err_and(|e| e.is::<Down>()) {
            return false;
        }
        let Some(issues) = self.heard(world, "задачи", answer) else { return false };
        self.dolt_tried = None;
        self.forest = Forest::new(issues);
        self.tasks_at = at;
        true
    }

    /// Задачи после подъёма сервера; не вышло — прежний отказ `down`. За один сбой причина
    /// называется один раз.
    fn revive(&mut self, world: &mut impl World, down: anyhow::Error) -> Result<Vec<Issue>> {
        if self.dolt_tried.is_some_and(|at| world.now().duration_since(at) < DOLT_AGAIN) {
            return Err(down);
        }
        let again = self.dolt_tried.replace(world.now()).is_some();
        raise(world).map_err(|why| {
            if !again {
                world.say(None, &words::dolt_not_raised(&why));
            }
            down
        })
    }

    fn read_agents(&mut self, world: &mut impl World) {
        let before = mark(world);
        self.agents_at = before.0;
        let answer = world.agents();
        self.woke(world, before);
        self.agents = self.heard(world, "сессии", answer);
    }

    fn read_pulses(&mut self, world: &mut impl World, queue: &Queue) {
        // И остановленных: ответ человека застанет их здесь, а по контексту решают, кого продолжать.
        let parked = queue.parked.iter().filter_map(|p| p.session.as_ref());
        let mut sessions: Vec<_> =
            queue.jobs.iter().filter_map(|j| j.session.as_ref()).chain(parked).cloned().collect();
        // Взятая однажды дальше живёт в очереди: возвращённую задачу прежняя сессия уже не сдаёт.
        self.former.retain(|_, (session, _)| !ours(queue, session));
        let set = self.forest.set(&queue.target).unwrap_or_default();
        let open = set.0.iter().filter(|r| !r.closed);
        sessions.extend(open.filter_map(|r| self.former.get(&r.id)).map(|(session, _)| session.clone()));
        let mut pulses = sessions.into_iter().filter_map(|s| world.pulse(&s).map(|p| (s, p))).collect();
        // Стражи и отметки времени верят отчёту так же, как движок: иначе начатую ими проверку
        // безопасности никто не переспросит.
        self.hear(world, queue, &mut pulses);
        self.pulses = pulses;
    }

    /// Учитывает в журналах отчёты задач.
    fn hear(&self, world: &mut impl World, queue: &Queue, pulses: &mut HashMap<String, Pulse>) {
        let jobs = queue.jobs.iter().map(|j| (&j.issue, j.session.as_ref()));
        let rest = queue.parked.iter().map(|p| (&p.issue, p.session.as_ref()));
        for (issue, session) in jobs.chain(rest).chain(self.former.iter().map(|(id, (s, _))| (id, Some(s)))) {
            if let Some(pulse) = session.and_then(|s| pulses.get_mut(s))
                && let Some(report) = world.report(issue)
            {
                pulse.hear(&report);
            }
        }
    }

    fn read_guards(&mut self, world: &mut impl World, queue: &Queue) {
        let mut guards = HashMap::new();
        for job in &queue.jobs {
            let mine = |a: &&Agent| Some(&a.id) == job.session.as_ref();
            let Some(agent) = self.agents.iter().flatten().find(mine).cloned() else { continue };
            // Законченный по журналу ход движок проверяет и при «занятой» в списке: ждать надо и её.
            let ended = self.pulses.get(&agent.id).is_some_and(|p| p.ready && p.ended);
            if agent.state() != State::Done && !ended {
                // Хук проверки будит сессию, а проверка та же: забытая, она прозвучала бы снова.
                if let Some(guard) = self.guards.remove(&agent.id) {
                    // Пока агент работает, ждать нечего, а срок пойдёт от конца хода.
                    let guard = match guard {
                        Guard::Runs(_) => Guard::Woken,
                        other => other,
                    };
                    guards.insert(agent.id, guard);
                }
                continue;
            }
            let answer = world.guarded(&agent);
            // Не узнали — ждём, как идущую: срок у ожидания всё равно есть.
            let runs = self.heard(world, "проверка безопасности", answer).unwrap_or(true);
            let next = match (runs, self.guards.get(&agent.id)) {
                (true, Some(Guard::Runs(since)))
                    if world.now().duration_since(*since.max(&self.awake)) >= GUARD_TIME =>
                {
                    world.say(Some(&job.issue), words::UNGUARDED);
                    Guard::Late
                }
                (true, Some(Guard::Runs(since))) => Guard::Runs(*since),
                (true, Some(Guard::Late)) => Guard::Late,
                (true, Some(Guard::Ended | Guard::Woken)) => Guard::Runs(world.now()),
                (true, None) => {
                    world.say(Some(&job.issue), words::GUARDED);
                    Guard::Runs(world.now())
                }
                (false, Some(Guard::Runs(_) | Guard::Woken)) => Guard::Ended,
                (false, _) => continue,
            };
            guards.insert(agent.id, next);
        }
        self.guards = guards;
    }

    /// Не изменил ли агент то, что сейчас проверяют. Пока он молчит, git не спрашивают; не узнали —
    /// код сверит сама проверка перед слиянием.
    fn read_changes(&mut self, world: &mut impl World, queue: &Queue) {
        self.changed.clear();
        for job in &queue.jobs {
            let Some(since) = self.held.get(&job.issue) else { continue };
            let last = job.session.as_ref().and_then(|s| self.pulses.get(s)).map(|p| p.last);
            if last == *since {
                continue;
            }
            let answer = world.changed(&job.issue);
            if self.heard(world, "правки агента", answer) == Some(true) {
                self.changed.insert(job.issue.clone());
            }
        }
    }

    /// Спрашивает о командах только тех, кого после сна пора продолжать.
    fn read_calm(&mut self, world: &mut impl World, queue: &Queue) {
        self.calm.clear();
        // На минуту раньше срока движка: с `queue.silence` в десять минут он иначе успел бы отложить
        // задачу молчащей до первого ответа о командах.
        let soon = AFTER_SLEEP - SLEPT;
        let Some(slept) = self.slept.filter(|at| world.now().duration_since(*at) >= soon) else { return };
        for job in &queue.jobs {
            let mine = |a: &&Agent| Some(&a.id) == job.session.as_ref();
            let Some(agent) = self.agents.iter().flatten().find(mine).cloned() else { continue };
            let quiet = self.pulses.get(&agent.id).is_some_and(|p| !p.running && p.last.max(job.since) < slept);
            if agent.state() != State::Working || !quiet {
                continue;
            }
            let answer = world.running(&agent);
            if self.heard(world, "команды сессии", answer) == Some(false) {
                self.calm.insert(agent.id);
            }
        }
    }

    /// Берёт пришедший ответ о лимитах и, если пора, спрашивает снова; ответа не ждёт.
    fn read_limits(&mut self, world: &mut impl World, ask: bool) {
        let now = world.now();
        // Во сне срок ответа не идёт, а часы идут: прежний запрос мог ещё не кончиться.
        if ask && !self.limits_asked && now.duration_since(self.limits_at) >= LIMITS_EVERY {
            (self.limits_at, self.limits_asked) = (now, true);
            world.ask_limits();
        }
        let Some(answer) = world.limits() else { return };
        self.limits_asked = false;
        // Не ответила — прежнее показание остаётся; не было его — запускать можно: настоящий отказ
        // виден в журнале сессии.
        let answer = answer.map_err(|e| anyhow!(words::limits_unread(&e)));
        if let Some(limits) = self.heard(world, "лимиты", answer) {
            self.limits = limits;
        }
    }

    /// Перечитывает устаревшее; `true` — список сессий новый.
    fn refresh(&mut self, world: &mut impl World, queue: &Queue) -> bool {
        let now = world.now();
        if now.duration_since(self.tasks_at) >= world.every(TASKS_EVERY) {
            self.read_tasks(world);
        }
        self.read_limits(world, queue.pause.is_none());
        let stale = now.duration_since(self.agents_at) >= world.every(SESSIONS_EVERY);
        if stale {
            self.read_agents(world);
            self.read_pulses(world, queue);
            self.read_guards(world, queue);
            self.read_changes(world, queue);
            self.read_calm(world, queue);
            self.tell_quiet(world, queue);
        }
        stale
    }

    /// Выполняет поручения человека; `true` — забыть очередь.
    fn obey(&mut self, engine: &mut Engine, world: &mut impl World, opt: &mut Options) -> Result<bool> {
        let answer = world.demands();
        for (id, demand) in self.heard(world, "поручения", answer).unwrap_or_default() {
            match demand {
                // Очередь уже стоит и ждёт слова: своя пауза стёрла бы это ожидание, и готовое влилось бы
                // без него. Заменённой программе пауза нужна, чтобы выйти, — выходим, не трогая причину.
                Demand::Pause if engine.queue().pause.as_ref().is_some_and(Pause::holds_end) => {
                    self.quits = world.replaced();
                    if !self.quits {
                        world.say(None, words::STANDS_ALREADY);
                    }
                }
                // Идущий прогон сменит эту паузу своей остановкой, а заменённая программа всё равно должна выйти.
                Demand::Pause => {
                    engine.pause();
                    self.quits = world.replaced();
                }
                Demand::Resume { parallel, ask, week_limit, patience, hours, budget, day_budget, accept } => {
                    opt.parallel = parallel.map_or(opt.parallel, usize::from);
                    opt.ask = ask.unwrap_or(opt.ask);
                    opt.week_limit = week_limit.unwrap_or(opt.week_limit);
                    opt.patience = patience.unwrap_or(opt.patience);
                    opt.hours = hours.unwrap_or(opt.hours);
                    engine.set_budget(budget.map(micros), day_budget.map(micros));
                    engine.resume();
                    self.quits = false;
                    self.told_to_go = true;
                    if accept {
                        engine.accept_cuts();
                    }
                    world.say(None, "очередь идёт дальше");
                }
                Demand::Stop => return Ok(true),
                Demand::Begin { at, parallel, alone } => {
                    opt.parallel = parallel.into();
                    engine.begin(at, alone);
                    self.told_to_go = true;
                    world.say(None, &at.map_or_else(|| "начинаю сейчас".to_owned(), words::begins));
                }
                Demand::Order { issues } => {
                    engine.reorder(issues);
                    world.say(None, words::REORDERED);
                }
                Demand::Call { accept, always } => {
                    engine.call_always(always);
                    if accept {
                        engine.accept_cuts();
                    }
                }
                Demand::Rules { rules, kept } => {
                    engine.call_rules(rules);
                    engine.keep_rules(kept);
                }
                Demand::Retry { issue } => {
                    let why = engine.queue().parked(&issue).map(|p| p.why.clone());
                    let away = world.away();
                    let why = why.filter(|_| engine.retry(&issue, &away));
                    world.say(Some(&issue), why.as_ref().map_or("вернуть нечего", words::retried));
                }
                Demand::Take { issue } => {
                    // Чужую сессию останавливает тот, кто её начал.
                    let queue = engine.queue();
                    let mut busy =
                        self.agents.iter().flatten().filter(|a| a.state() != State::Done && !ours(queue, &a.id));
                    let other = busy.find(|a| self.issues_of(a).contains(&issue.as_str())).map(|a| a.id.clone());
                    let text = match other {
                        Some(session) => words::session_in_the_way(&session),
                        None => match engine.take_over(&issue, &self.forest, opt.alone, world.now()) {
                            Ok(()) => words::TAKEN.to_owned(),
                            Err(why) => words::not_taken(&why),
                        },
                    };
                    world.say(Some(&issue), &text);
                }
                Demand::Give { issue } => {
                    let said = if engine.give(&issue) { words::GIVEN } else { words::NOT_YOURS };
                    world.say(Some(&issue), said);
                }
                Demand::Check { issue } if engine.queue().mine.contains(&issue) => {
                    let said = if engine.recheck(&issue) { words::HANDED_YOURS } else { words::NOT_READY };
                    world.say(Some(&issue), said);
                }
                Demand::Check { issue } => {
                    let asked = matches!(engine.queue().parked(&issue).map(|p| &p.why), Some(Why::Question { .. }));
                    if !engine.recheck(&issue) {
                        world.say(Some(&issue), "проверять нечего: задача не ждёт ни ответа, ни решения");
                    } else {
                        // Иначе проснувшаяся ради исправления сессия снова увидела бы вопрос открытым.
                        if asked {
                            let written = world.answer(&issue, words::HANDED);
                            self.heard(world, "ответ", written);
                        }
                        world.say(Some(&issue), "проверю работу как есть, сессию не бужу");
                    }
                }
                Demand::Stronger { issue } => stronger(engine, world, &self.forest, &issue),
                Demand::Auto { stronger } => opt.patience.stronger = stronger,
                Demand::Answer { issue, text } => {
                    let plan = matches!(engine.queue().parked(&issue).map(|p| &p.why), Some(Why::Plan { .. }));
                    if engine.answered(&issue, Words::Answer(text.clone())) {
                        let written = world.answer(&issue, &text);
                        self.heard(world, "ответ", written);
                        world.say(Some(&issue), if plan { words::REPLAN } else { words::ANSWERED });
                    } else {
                        world.say(Some(&issue), "сейчас ни о чём не спрашивает: ответ не передан");
                    }
                }
                Demand::Drop { issue } => {
                    // Молчащую и ждущую ответа очередь держит живыми нарочно: убранной это не нужно.
                    let kept = engine.queue().parked(&issue).and_then(|p| p.session.clone());
                    let before = world.dropped_before()?.contains(&issue);
                    // Отсрочку могли только что снять: берёт ли очередь задачу, судят по свежему списку.
                    if before {
                        self.read_tasks(world);
                    }
                    let done = engine.drop_or_return(&issue, before, &self.forest);
                    let text = match (done, engine.queue().dropped.contains(&issue)) {
                        (false, _) => "осталась в очереди: её сейчас делает агент",
                        (true, true) => "убрана из очереди",
                        (true, false) => "снова в очереди",
                    };
                    world.say(Some(&issue), text);
                    if engine.queue().dropped.contains(&issue) {
                        if let Some(Err(e)) = kept.map(|session| world.retire(&session)) {
                            world.say(Some(&issue), &format!("{e:#}"));
                        }
                        self.start_over(engine, world, &issue);
                    } else {
                        // Сначала очередь: упавшая между ними вернёт задачу ещё раз, а не уберёт.
                        world.save(engine.queue())?;
                        world.forget_dropped(&issue)?;
                    }
                }
            }
            // Сначала дело, потом снятие: упавшая посреди очередь выполнит его ещё раз.
            world.save(engine.queue())?;
            world.settle(id)?;
        }
        Ok(false)
    }

    /// Замечает ответы, которые оставили прямо в комментариях задач.
    fn listen(&mut self, engine: &mut Engine, world: &mut impl World) -> Result<()> {
        let asked = engine.queue().parked.iter().filter(|p| matches!(p.why, Why::Question { .. }));
        for issue in asked.map(|p| p.issue.clone()).collect::<Vec<_>>() {
            let Some(count) = self.forest.get(&issue).map(|is| is.comment_count) else { continue };
            if self.talks.get(&issue) == Some(&count) {
                continue;
            }
            let answer = world.question(&issue);
            match self.heard(world, "комментарии", answer) {
                Some(Some(_)) => {
                    self.talks.insert(issue, count);
                }
                Some(None) => {
                    self.talks.remove(&issue);
                    engine.answered(&issue, Words::Hint);
                    world.say(Some(&issue), ANSWERED);
                    world.save(engine.queue())?;
                }
                None => {}
            }
        }
        Ok(())
    }

    /// Сверяет сроки вопросов. Вышедшие движок вернёт агентам на следующем шаге: до него ещё раз прочтут
    /// поручения и комментарии, и ответ человека окажется первым.
    fn time_questions(&mut self, engine: &mut Engine, world: &mut impl World) {
        let asked = engine.queue().parked.iter().filter_map(|p| match &p.why {
            Why::Question { text } => Some((p.issue.clone(), text.clone())),
            _ => None,
        });
        let asked: Vec<_> = asked.collect();
        let now = world.now();
        let (mut due, mut terms) = (HashMap::new(), HashMap::new());
        for (issue, text) in asked {
            // Сначала без git: чаще всего ответ виден уже по самой задаче и вопросу.
            if engine.deadline(&issue, &self.forest, &Past::default()).is_none() {
                continue;
            }
            let Some(past) = self.look(world, &issue, &text, now) else { continue };
            let Some(at) = engine.deadline(&issue, &self.forest, &past) else { continue };
            if at <= now {
                due.insert(issue.clone(), text.clone());
            } else if self.terms.get(&(issue.clone(), text.clone())) != Some(&at) {
                world.say(Some(&issue), &words::decides_at(at));
            }
            terms.insert((issue, text), at);
        }
        // Ушедшая с вопроса поработает ещё: к следующему её изменения прочтут заново.
        let parked = |issue: &str| matches!(engine.queue().parked(issue).map(|p| &p.why), Some(Why::Question { .. }));
        self.looks.retain(|issue, _| parked(issue));
        self.terms = terms;
        engine.overdue(due);
    }

    /// Что изменила спросившая задача; `None` — не прочиталось, и вопрос ждёт человека.
    fn look(&mut self, world: &mut impl World, issue: &str, text: &str, now: Timestamp) -> Option<Past> {
        let kept = self
            .looks
            .get(issue)
            .filter(|(asked, at, past)| asked == text && (past.is_some() || now.duration_since(*at) < LOOK_AGAIN));
        if let Some((_, _, past)) = kept {
            return past.clone();
        }
        let answer = self.forest.get(issue).map(|is| world.touched(is))?;
        let past = self.heard(world, "изменения задачи", answer);
        self.looks.insert(issue.to_owned(), (text.to_owned(), now, past.clone()));
        past
    }

    /// Записывает, что вопрос решит агент, — если человек не опередил. `None` — ответ человека уже пришёл или
    /// задача не читается: сейчас агента не будить. `false` — слова к сессии сменились, движок решит заново.
    fn delegate(
        &mut self,
        engine: &mut Engine,
        world: &mut impl World,
        issue: &str,
        words: &Words,
    ) -> Result<Option<bool>> {
        let Words::Decide { question, asked, reserved } = words else { return Ok(Some(true)) };
        let of_person = |(_, demand): &(i64, Demand)| matches!(demand, Demand::Answer { issue: id, .. } if id == issue);
        if world.demands()?.iter().any(of_person) {
            return Ok(None);
        }
        let answer = world.question(issue);
        let Some(now) = self.heard(world, "комментарии", answer) else { return Ok(None) };
        // Ждать места просьба могла долго: за это время задачу могли пометить, а правило — сменить.
        if !self.read_tasks(world) {
            return Ok(None);
        }
        let past = self.look(world, issue, question, world.now());
        let queue = engine.queue();
        let may = self
            .forest
            .get(issue)
            .zip(past)
            .is_some_and(|(is, past)| kinds::decides(is, queue.always, &queue.rules, &past, question).is_some());
        let before = queue.clone();
        match now {
            None => {
                engine.answered(issue, Words::Hint);
                world.say(Some(issue), ANSWERED);
            }
            Some(new) if new != *question || !may => engine.asked_anew(issue, new, world.now()),
            Some(_) => {
                engine.delegated(issue, question);
                world.save(engine.queue())?;
                let report = world.report(issue);
                let advised = report.as_ref().and_then(|r| r.options_for(question).first()).map(String::as_str);
                let waited = world.now().duration_since(*asked);
                let written = world.answer(issue, &words::decide_yourself(waited, advised, reserved));
                if self.heard(world, "ответ", written).is_none() {
                    return Ok(None);
                }
                world.say(Some(issue), &words::decides_itself(waited, advised));
                let (question, advised) = (question.clone(), advised.map(str::to_owned));
                let case = Case::Answered { question, advised, asked: *asked, waited: waited.as_secs() };
                world.decided(Decided { at: world.now(), issue: Some(issue.to_owned()), case });
                return Ok(Some(true));
            }
        }
        self.record(engine, world, &before)?;
        Ok(Some(false))
    }

    /// Выполняет решения движка, пока ему есть что решать; `true` — всё сделано.
    fn advance(&mut self, engine: &mut Engine, world: &mut impl World, opt: Options) -> Result<bool> {
        for _ in 0..MAX_DECISIONS {
            self.read_past(world, engine.queue());
            self.start_over_closed(engine, world)?;
            let before = engine.queue().clone();
            let shut = opt.hours.closed_until(world.now(), &world.zone());
            // Питание спрашивают у системы, поэтому только когда просили на него смотреть.
            let plugged = !world.habits().plugged || before.pause.is_some();
            let battery = if plugged { Some(false) } else { world.on_battery() };
            self.unplugged = battery == Some(true);
            // Оценка стоит денег, а до своих часов и без розетки очередь ничего не начнёт.
            if shut.is_none()
                && !self.unplugged
                && !(self.rate_first(world, &before, opt) && self.split_first(world, &before, opt))
            {
                return Ok(false);
            }
            let (later, mut delays) = self.later(world, &before, opt, shut, battery.is_none());
            self.strain = world.overloaded();
            let spent = self.spent(world, &before);
            let mut view = self.view(world, &before, opt, later);
            view.hold |= spent.is_none();
            [view.spent, view.spent_today] = spent.unwrap_or_default();
            let strained = engine.strained(&view);
            let decision = engine.step(&view);
            // Раньше очереди: упавшая между ними решит то же снова, а второй записи не будет.
            decided::between(&before, engine.queue(), view.now).into_iter().for_each(|one| world.decided(one));
            // До запуска, а не после: упавший посреди него процесс оставит об этом запись.
            self.record(engine, world, &before)?;
            self.tell_clashes(world, engine.queue(), engine.clashes(&view), &mut delays);
            self.tell_strain(world, &strained, &mut delays);
            self.write_delays(world, delays);
            match decision {
                Decision::Wait | Decision::Paused => return Ok(false),
                Decision::Finished => return Ok(true),
                Decision::ReloadTasks => {
                    if !self.read_tasks(world) {
                        return Ok(false);
                    }
                }
                Decision::ListSessions => {
                    self.read_agents(world);
                    // Новый список без стражей: законченная сессия с идущей проверкой безопасности
                    // сошла бы за сдавшую работу.
                    self.read_guards(world, engine.queue());
                    engine.sessions(self.sessions(), self.agents_at);
                }
                Decision::Adopt { issue, session } => {
                    world.say(Some(&issue), &words::adopted(&session));
                    self.read_agents(world);
                    // Её проверка безопасности могла ещё не кончиться.
                    self.read_guards(world, engine.queue());
                    engine.sessions(self.sessions(), self.agents_at);
                }
                Decision::Plan { issue } => {
                    world.say(Some(&issue), words::PLANNING);
                    match self.forest.get(&issue) {
                        Some(is) => world.plan(is, engine.queue().plans.get(&issue).unwrap_or(&Plan::default())),
                        None => engine.planned(&issue, Err("задачи уже нет".into()), world.now()),
                    }
                }
                Decision::Prepare { issue, session } => self.prepare(engine, world, &issue, session)?,
                Decision::Try { issue } => match self.forest.get(&issue) {
                    Some(is) => world.trial(is),
                    None => engine.tried(&issue, None, world.now()),
                },
                Decision::ReadTalk { issue } => {
                    let answer = world.question(&issue);
                    match self.heard(world, "комментарии", answer) {
                        Some(question) => engine.talk(&issue, question),
                        None => return Ok(false),
                    }
                }
                Decision::Launch { issue } => {
                    let Some(is) = self.forest.get(&issue).cloned() else { return Ok(false) };
                    let raised = engine.queue().raised(&issue);
                    let answer = self.launch(world, &is, |world| world.launch(&is, raised));
                    self.settle(engine, world, &issue, |new| format!("сессия {new} запущена"), answer)?;
                }
                Decision::Check { issue, agreed, hold } => {
                    let Some(is) = self.forest.get(&issue) else { return Ok(false) };
                    let session = engine.queue().job(&issue).and_then(|j| j.session.as_ref());
                    // Держать могут и «занятую» в списке: проверки безопасности тогда может и не быть.
                    let guarded = session.is_some_and(|s| matches!(self.guards.get(s), Some(Guard::Runs(_))));
                    let mine = engine.queue().mine.contains(&issue);
                    let said = match (mine, guarded) {
                        (true, _) => words::CHECKS_YOURS,
                        (_, true) => words::CHECKS_EARLY,
                        _ => words::CHECKS,
                    };
                    world.say(Some(&issue), said);
                    self.checking.insert(issue.clone());
                    if hold {
                        let last = session.and_then(|s| self.pulses.get(s)).map(|p| p.last);
                        self.held.insert(issue.clone(), last);
                    }
                    world.check(is, agreed, hold, mine);
                }
                Decision::Merge { issue, stirred } => {
                    self.held.remove(&issue);
                    world.merge(&issue, stirred);
                }
                Decision::Drop { issue } => {
                    self.held.remove(&issue);
                    self.checking.remove(&issue);
                    // Причина бывает и другой: задачу закрыли или отложили.
                    let why = if self.changed.remove(&issue) { words::CHECK_OUTDATED } else { words::CHECK_DROPPED };
                    world.say(Some(&issue), why);
                    world.drop_check(&issue);
                }
                Decision::Renew { issue, session, words, flaw, context } => {
                    let Some(is) = self.forest.get(&issue).cloned() else { return Ok(false) };
                    match self.delegate(engine, world, &issue, &words)? {
                        None => return Ok(false),
                        Some(false) => continue,
                        Some(true) => {}
                    }
                    tell_returned(world, &issue, &words);
                    let raised = engine.queue().raised.get(&issue).cloned();
                    let start =
                        |world: &mut _| World::renew(world, &is, &session, &words, flaw.as_ref(), raised.as_ref());
                    let answer = self.launch(world, &is, start);
                    let said = |new: &str| match raised.as_ref().filter(|r| r.from == session) {
                        Some(r) => words::raised(new, &session, r.level),
                        None => words::renewed(new, &session, context),
                    };
                    self.settle(engine, world, &issue, said, answer)?;
                }
                Decision::Wake { issue, session, words } => {
                    match self.delegate(engine, world, &issue, &words)? {
                        None => return Ok(false),
                        Some(false) => continue,
                        Some(true) => {}
                    }
                    tell_returned(world, &issue, &words);
                    let before = mark(world);
                    let answer = world.wake(&issue, &session, &words);
                    // До `launched`: сон посреди вызова не должен продолжить ту же сессию ещё раз.
                    self.woke(world, before);
                    self.settle(engine, world, &issue, |same| format!("сессия {same} продолжена"), answer)?;
                }
            }
        }
        bail!("движок очереди зациклился: {:?}", engine.queue())
    }

    /// Готовит человеку рабочую копию задачи. Сессию останавливают первой: вдвоём в одной копии не пишут.
    fn prepare(
        &mut self,
        engine: &mut Engine,
        world: &mut impl World,
        issue: &str,
        session: Option<String>,
    ) -> Result<()> {
        let before = engine.queue().clone();
        // Сессию прежней очереди эта ещё не вела, но агент в ней мог работать над той же копией.
        let session = session.or_else(|| self.former.remove(issue).map(|(session, _)| session));
        if let Some(id) = &session
            && let Err(e) = world.retire(id)
        {
            world.say(Some(issue), &words::not_stopped(id, &format!("{e:#}")));
            engine.kept(issue, id.clone(), world.now());
            return self.record(engine, world, &before);
        }
        let Some(is) = self.forest.get(issue).cloned() else { return Ok(()) };
        let mark = mark(world);
        let result = world.prepare(&is).map_err(|e| format!("{e:#}"));
        self.woke(world, mark);
        engine.prepared(issue, session, result, world.now());
        self.record(engine, world, &before)
    }

    /// Смотрит, не сохранил ли человек новое в своих копиях.
    fn read_saved(&mut self, world: &mut impl World, queue: &Queue) {
        let mine = queue.parked.iter().filter(|p| matches!(p.why, Why::Mine { .. }));
        let now = world.now();
        let marks = mine.filter_map(|p| Some((p.issue.clone(), world.saved(&p.issue)?)));
        let fresh = marks.map(|(issue, (mark, clean))| {
            let since = self.saved.get(&issue).filter(|old| old.mark == mark).map_or(now, |old| old.since);
            (issue, Saved { mark, clean, since })
        });
        self.saved = fresh.collect();
    }

    /// Говорит о проверке сохранённого, только когда её ответ сменился: сохраняют чаще, чем читают ленту.
    fn tell_trial(&self, world: &mut impl World, before: &Queue, after: &Queue, issue: &str) {
        let passed = |q: &Queue| q.trials.get(issue).and_then(|t| t.passed);
        let Some(trial) = after.trials.get(issue) else { return };
        if (passed(before) != trial.passed || trial.passed.is_none())
            && let Some(said) = words::trial(trial.passed, &trial.tail)
        {
            world.say(Some(issue), &said);
        }
    }

    /// Перечитывает прежние расходы, только когда у какой-то задачи сменилась сессия: доска
    /// помнит всё, а читать её каждые две секунды незачем.
    fn read_past(&mut self, world: &mut impl World, queue: &Queue) {
        let jobs = queue.jobs.iter().map(|j| (j.issue.clone(), j.session.clone()));
        let now: Vec<_> = jobs.chain(queue.parked.iter().map(|p| (p.issue.clone(), p.session.clone()))).collect();
        if self.past_for.as_ref() == Some(&now) {
            return;
        }
        let answer = world.costs();
        let Some(all) = self.heard(world, "расходы задач", answer) else { return };
        self.past = HashMap::new();
        for (issue, sessions) in all {
            // Нынешнюю считает её журнал.
            let own = now.iter().find(|(id, _)| *id == issue).and_then(|(_, session)| session.as_ref());
            let sum = self.past.entry(issue).or_default();
            sessions.iter().filter(|(id, _)| Some(id) != own).for_each(|(_, cost)| *sum += *cost);
        }
        self.past_for = Some(now);
    }

    /// Задачи, которые очередь не ведёт, закрыли или открыли снова: прежняя работа — не о них. Смотрит по
    /// разу на каждое чтение задач: иначе отказ `claude stop` держал бы каждый шаг.
    fn start_over_closed(&mut self, engine: &mut Engine, world: &mut impl World) -> Result<()> {
        if self.closed_at.replace(self.tasks_at) == Some(self.tasks_at) {
            return Ok(());
        }
        let queue = engine.queue();
        let mut gone = Vec::new();
        for is in self.forest.issues() {
            let known = [self.past.contains_key(&is.id), self.former.contains_key(&is.id)];
            let remembered = known.contains(&true) || queue.raised.contains_key(&is.id);
            let free = queue.job(&is.id).is_none() && queue.parked(&is.id).is_none();
            // И открытую снова: сессия, занятая при закрытии, могла закончить ход позже.
            if free && if is.closed() { remembered } else { self.closed.contains(&is.id) } {
                gone.push((is.id.clone(), is.closed()));
            } else if !free && !is.closed() {
                self.closed.remove(&is.id);
            }
        }
        self.closed.extend(self.forest.issues().filter(|is| is.closed()).map(|is| is.id.clone()));
        if gone.is_empty() {
            return Ok(());
        }
        let before = queue.clone();
        for (issue, closed) in gone {
            if self.start_over(engine, world, &issue) && !closed {
                self.closed.remove(&issue);
            }
        }
        self.read_past(world, engine.queue());
        if before != *engine.queue() {
            world.save(engine.queue())?;
        }
        Ok(())
    }

    /// Стирает память о задаче и то, что из неё уже прочитано; `false` — не вышло.
    fn start_over(&mut self, engine: &mut Engine, world: &mut impl World, issue: &str) -> bool {
        let answer = start_over(engine, world, issue);
        let done = self.heard(world, "память о прежней работе", answer).is_some();
        self.former.remove(issue);
        self.past_for = None;
        // В прежнем списке остановленная сессия ещё числится и отложила бы задачу.
        self.read_agents(world);
        self.read_guards(world, engine.queue());
        engine.sessions(self.sessions(), self.agents_at);
        done
    }

    /// Расходы с начала очереди и за сегодня — только те, на которые есть предел. `None` — не
    /// прочитались: тогда новых сессий не начинать, иначе предел молча перестал бы держать.
    fn spent(&mut self, world: &mut impl World, queue: &Queue) -> Option<[u64; 2]> {
        let now = world.now();
        let today = now.to_zoned_datetime(TimeZone::system()).start_of_day().map_or(now, |z| z.timestamp());
        let mut spent = [0; 2];
        for (out, (limit, since)) in spent.iter_mut().zip([(queue.budget, queue.started), (queue.day_budget, today)]) {
            if limit.is_some() {
                let answer = world.spent(since);
                *out = self.heard(world, "расходы", answer)?;
            }
        }
        Some(spent)
    }

    /// Запускает сессию. Отказ ещё не значит, что её нет: claude мог не успеть ответить.
    fn launch<W: World>(
        &mut self,
        world: &mut W,
        is: &Issue,
        start: impl FnOnce(&mut W) -> Result<String>,
    ) -> Result<String> {
        let known: HashSet<String> = self.agents.iter().flatten().map(|a| a.id.clone()).collect();
        let before = mark(world);
        let answer = start(world);
        self.woke(world, before);
        answer.or_else(|e| {
            self.read_agents(world);
            let new = self.agents.iter().flatten().find(|a| a.issue() == is.id && !known.contains(&a.id));
            new.map(|a| a.id.clone()).ok_or(e)
        })
    }

    /// Отдаёт движку ответ запуска и записывает очередь.
    fn settle(
        &mut self,
        engine: &mut Engine,
        world: &mut impl World,
        issue: &str,
        done: impl FnOnce(&str) -> String,
        answer: Result<String>,
    ) -> Result<()> {
        let before = engine.queue().clone();
        match answer {
            Ok(session) => {
                engine.launched(issue, session.clone(), world.now());
                // Сначала очередь: сессию, о которой она не знает, запустили бы второй раз.
                self.record(engine, world, &before)?;
                world.say(Some(issue), &done(&session));
                if let Err(e) = world.started(issue, &session) {
                    world.say(Some(issue), &format!("расход сессии не записывается: {e:#}"));
                }
                return Ok(());
            }
            Err(e) => engine.launch_failed(issue, format!("{e:#}"), world.now()),
        }
        self.record(engine, world, &before)
    }

    /// Записывает изменившуюся очередь, говорит, что изменилось, и закрывает ненужные сессии.
    /// Зовёт человека, если без него дальше нельзя: об одной причине одной задачи — один раз.
    fn call(&mut self, engine: &mut Engine, world: &mut impl World) -> Result<()> {
        let queue = engine.queue();
        let mut calls: Vec<(Option<String>, String, String)> = Vec::new();
        let (habits, zone) = (world.habits(), world.zone());
        // Вопросы ночи ждут человека и приходят одним зовом. Своей памяти у них нет: что ждёт, видно по самой
        // очереди, поэтому перезапуск посреди ночи ничего не теряет.
        let gone = habits.holds(world.now(), &zone);
        let (mut asked, mut stands, mut kept) = (Vec::new(), None, Vec::new());
        // Срок уже вышел — значит, правило велит агенту решать сразу: отвлекать человека незачем.
        let now = world.now();
        let due = |p: &Parked| match &p.why {
            Why::Question { text } => self.terms.get(&(p.issue.clone(), text.clone())).is_some_and(|at| *at <= now),
            _ => false,
        };
        for p in queue.parked.iter().filter(|p| !p.why.returns() && !p.why.writes() && !due(p)) {
            let whole = words::trouble(&p.why);
            let why = words::line(&whole);
            // О новом плане зовут снова, а в уведомление его пункты не помещаются.
            let (key, why) = match p.why {
                Why::Plan { .. } => (whole.clone(), whole.lines().next().unwrap_or_default().to_owned()),
                _ => (why.clone(), why),
            };
            let key = format!("{}: {key}", p.issue);
            if p.why.asks() && (gone || habits.holds(p.since, &zone)) {
                if !queue.called.contains(&key) {
                    asked.push((p.issue.clone(), why));
                    kept.push(key);
                }
                continue;
            }
            calls.push((Some(p.issue.clone()), key, why));
        }
        // Пока прогон идёт, `Closed` — это «Пауза» самого человека: звать не о чем.
        let own = |p: &Pause| p.by_person() || (*p == Pause::Closed && queue.whole == WholeRun::Goes);
        if let Some(pause) = queue.pause.as_ref().filter(|p| !own(p)) {
            let why = words::line(&format!("очередь стоит: {}", words::stands(pause)));
            // Встала снова, сделав что-то ещё, — это новая остановка.
            let key = format!("{} {why}", queue.done.len());
            let mut left = queue.parked.iter().filter(|p| !p.why.returns() && !p.why.writes()).peekable();
            let asks = match pause {
                Pause::Ask { .. } | Pause::Closed => true,
                Pause::NothingReady => left.peek().is_some() && left.all(|p| p.why.asks()),
                Pause::Whole { .. } => world.asks_to_land(),
                _ => false,
            };
            // Когда очередь встала, не записано: утром её остановка — ночная, если ночные и вопросы.
            if !asks || !gone && asked.is_empty() {
                calls.push((None, key, why));
            } else if !queue.called.contains(&key) {
                stands = Some(why);
                kept.push(key);
            }
        }
        calls.extend(world.calls().into_iter().map(|why| (None, why.clone(), why)));
        calls.retain(|(_, key, _)| engine.call(key.clone()));
        if !gone && !kept.is_empty() {
            let why = words::questions_kept(&asked, stands.as_deref());
            calls.push((None, String::new(), why));
            for key in kept {
                engine.call(key);
            }
        }
        if calls.is_empty() {
            return Ok(());
        }
        // Сначала запомнить: убитая посреди вызова очередь не позовёт второй раз.
        world.save(engine.queue())?;
        for (issue, _, why) in calls {
            if let Err(e) = world.call(issue.as_deref(), &why)
                && !self.deaf
            {
                self.deaf = true;
                world.say(None, &words::not_called(&format!("{e:#}")));
            }
        }
        Ok(())
    }

    fn record(&self, engine: &mut Engine, world: &mut impl World, before: &Queue) -> Result<()> {
        let after = &engine.queue().clone();
        if before == after {
            return Ok(());
        }
        world.save(after)?;
        let sessions = before.jobs.iter().map(|j| (&j.issue, &j.session));
        for (issue, session) in sessions.chain(before.parked.iter().map(|p| (&p.issue, &p.session))) {
            if before.done.contains(issue) || !after.done.contains(issue) {
                continue;
            }
            // Сессию взятой человеком закрыли тогда же, и итог её уже снят.
            let session = session.as_ref().filter(|_| !before.mine.contains(issue));
            // Без сессии тоже сделана: иначе расход прежней жизни остался бы открытой снова.
            let ending = session.filter(|s| over(self.state_of(s), || handed(world.pulse(s))));
            let mut closed = world.finished(issue, session.map(String::as_str));
            if let Some(session) = ending {
                closed = closed.and(world.retire(session));
            }
            closed = closed.and(start_over(engine, world, issue));
            if let Err(e) = closed {
                world.say(Some(issue), &format!("{e:#}"));
            }
        }
        for p in &after.parked {
            // О начале плана говорит само решение: здесь о нём сказали бы второй раз.
            if matches!(p.why, Why::Ready | Why::Planning | Why::Taking)
                || before.parked(&p.issue).is_some_and(|old| old.why == p.why)
            {
                continue;
            }
            let mine = after.mine.contains(&p.issue);
            world.say(Some(&p.issue), &if mine { words::parked_yours(p) } else { words::parked(p) });
            // Отказ изнутри сессии — например, нет такой модели — без его слов не понять.
            let halt = p.session.as_ref().and_then(|s| self.pulses.get(s)?.halt.as_ref());
            if let Some(halt) = halt.filter(|h| p.why == Why::NoAccess && !h.said.is_empty()) {
                world.say(Some(&p.issue), &words::claude_said(&halt.said));
            }
            // У взятой человеком она уже остановлена.
            if let Some(session) = p.session.as_ref().filter(|_| !p.why.open() && !mine)
                && let Err(e) = world.retire(session)
            {
                world.say(Some(&p.issue), &format!("{e:#}"));
            }
        }
        if let Some(why) = after
            .pause
            .as_ref()
            .filter(|p| before.pause.is_none() || matches!(p, Pause::Unmerged { .. } | Pause::Closed))
        {
            let said = match why {
                Pause::Budget { .. } => words::pause(why),
                _ => format!("{}{}", words::QUEUE_STANDS, words::pause(why)),
            };
            world.say(None, &said);
        }
        Ok(())
    }

    /// Кого держит общий файл: каждому задержка, если нет другой, и строка в ленте — одна, пока причина та же.
    fn tell_clashes(
        &mut self,
        world: &mut impl World,
        queue: &Queue,
        clashes: Vec<(String, Hold)>,
        delays: &mut Vec<Delay>,
    ) {
        for (id, hold) in &clashes {
            if let Hold::SharedFile(with, path) = hold
                && self.starts_itself(queue, id)
                && !delays.iter().any(|d| d.tasks.contains(id))
            {
                delay(delays, Reason::File { with: with.clone(), path: path.clone() }, id);
            }
        }
        let now: BTreeSet<(String, String)> = clashes.into_iter().map(|(id, h)| (id, words::hold(&h))).collect();
        for (id, text) in now.difference(&self.clashes) {
            world.say(Some(id), text);
        }
        self.clashes = now;
    }

    /// Открытые задачи чужой сессии. Обычно одна; с прежним ID переименованной — все с тем же
    /// заголовком: лишнюю подождать дешевле, чем сделать дважды.
    fn issues_of(&self, a: &Agent) -> Vec<&str> {
        if let Some(is) = self.forest.get(a.issue()) {
            return if is.closed() { Vec::new() } else { vec![&is.id] };
        }
        self.forest.issues().filter(|is| !is.closed() && a.titled(is)).map(|is| is.id.as_str()).collect()
    }

    fn state_of(&self, session: &str) -> Option<State> {
        self.agents.iter().flatten().find(|a| a.id == session).map(Agent::state)
    }

    /// Задачи, проверку безопасности которых сейчас ждут.
    fn reviewing(&self, queue: &Queue) -> BTreeSet<String> {
        let runs =
            |job: &&Job| job.session.as_ref().is_some_and(|s| matches!(self.guards.get(s), Some(Guard::Runs(_))));
        queue.jobs.iter().filter(runs).map(|job| job.issue.clone()).collect()
    }

    /// Говорит о занятых сессиях, которые давно ничего не пишут, — один раз на каждое молчание.
    fn tell_quiet(&mut self, world: &mut impl World, queue: &Queue) {
        for job in &queue.jobs {
            let Some(session) = &job.session else { continue };
            let Some(pulse) = self.pulses.get(session) else { continue };
            let last = pulse.last.max(job.since).max(self.awake);
            // Ждущую проверку безопасности называют ею, а не молчанием.
            let guarded = matches!(self.guards.get(session), Some(Guard::Runs(_)));
            let quiet = !guarded && world.now().duration_since(last) >= QUIET_TOO_LONG;
            if !quiet || self.state_of(session) != Some(State::Working) {
                self.told.remove(session);
            } else if self.told.insert(session.clone()) {
                world.say(Some(&job.issue), &format!("полчаса ничего не пишет. Посмотреть: claude attach {session}"));
            }
        }
    }

    /// Отмечает, что сейчас с каждой задачей очереди; пишется только смена.
    fn keep_time(&mut self, world: &mut impl World, queue: &Queue) {
        for (from, to) in std::mem::take(&mut self.naps) {
            world.slept(from, to);
        }
        let now = world.now();
        let mut all = Vec::new();
        for job in &queue.jobs {
            let (mut phase, mut at) = (Phase::Works, now);
            let session = job.session.as_deref();
            let state = session.and_then(|s| self.state_of(s));
            let guarded = session.is_some_and(|s| matches!(self.guards.get(s), Some(Guard::Runs(_))));
            // Разбуженный замечанием агент работает, хотя прежнюю проверку ещё не отбросили. Сданный ход
            // список тоже показывает занятым.
            let ready = session.and_then(|s| self.pulses.get(s)).is_some_and(|p| p.ready);
            let woken = self.held.contains_key(&job.issue) && state == Some(State::Working) && !ready;
            if self.checking.contains(&job.issue) && !woken || guarded {
                phase = Phase::Checks;
            } else if state == Some(State::Waiting) || job.stopped && queue.pause == Some(Pause::Stopped) {
                phase = Phase::Human;
            } else if job.stopped {
                phase = Phase::Limit;
            } else if state == Some(State::Working)
                && let Some(session) = session
                && let Some(last) = world.wrote(session).or_else(|| self.pulses.get(session).map(|p| p.last))
            {
                // Молчание до запуска, до сна и во сне — не этой сессии.
                let last = last.max(job.since).max(self.awake);
                if now.duration_since(last) >= world.brief(SILENT) {
                    (phase, at) = (Phase::Silent, last);
                }
            }
            all.push((job.issue.clone(), phase, at));
        }
        for p in &queue.parked {
            let phase = match () {
                () if self.checking.contains(&p.issue) => Phase::Checks,
                () if p.why == Why::Planning => Phase::Works,
                () if p.why == Why::Taking => Phase::Human,
                () if p.why.returns() => Phase::Limit,
                () => Phase::Human,
            };
            all.push((p.issue.clone(), phase, now));
        }
        // Ушедшую из очереди открытой заново отмечают снова, даже в той же фазе.
        self.phases.retain(|issue, _| all.iter().any(|(id, ..)| id == issue));
        for (issue, phase, at) in all {
            if self.phases.insert(issue.clone(), phase) != Some(phase) {
                world.phase(&issue, at, phase);
            }
        }
    }

    /// Кого держит только перегрузка: каждому задержка, а в ленте одна строка на всю перегрузку.
    fn tell_strain(&mut self, world: &mut impl World, strained: &[String], delays: &mut Vec<Delay>) {
        let (Some(strain), now) = (self.strain, world.now()) else { return };
        // Время идёт и тогда, когда ждать некому: перегрузка от этого не кончилась.
        if self.strained.replace(now).is_none_or(|at| now.duration_since(at) >= CALM) {
            self.strain_told = false;
        }
        strained.iter().for_each(|id| delay(delays, Reason::Machine { strain }, id));
        if !strained.is_empty() && !std::mem::replace(&mut self.strain_told, true) {
            world.say(None, &words::strained(strain));
        }
    }

    fn write_delays(&mut self, world: &mut impl World, delays: Vec<Delay>) {
        if self.delays.as_ref() != Some(&delays) {
            let written = world.delays(&delays);
            if self.heard(world, "задержки", written).is_some() {
                self.delays = Some(delays);
            }
        }
    }

    /// Начнёт ли очередь готовую задачу сама: взятые, убранные и ждущие человека — нет.
    fn starts_itself(&self, queue: &Queue, id: &str) -> bool {
        let alone = |is: &Issue| !for_person(is) && (queue.bare.contains(id) || !rate::unspecified(is));
        !ours_issue(queue, id) && !queue.dropped.contains(id) && self.forest.get(id).is_some_and(alone)
    }

    /// Делит слишком большие задачи раньше плана и кода, когда так велел человек. `false` — новый список не
    /// прочитался: начинать рано.
    fn split_first(&mut self, world: &mut impl World, queue: &Queue, opt: Options) -> bool {
        if !opt.patience.split || queue.pause.is_some() || queue.begin.is_some_and(|at| world.now() < at) {
            return true;
        }
        // Без списка сессий не видно, не взялся ли за задачу кто-то другой.
        let Some(agents) = &self.agents else { return true };
        let taken: HashSet<&str> = agents.iter().flat_map(|a| self.issues_of(a)).collect();
        let fresh = |id: &str| {
            !queue.coded.contains(id)
                && !queue.launches.contains_key(id)
                && !queue.plans.contains_key(id)
                && !taken.contains(id)
                // Части легли бы рядом с ней, а очередь запущена на неё одну.
                && queue.target.name() != id
        };
        let now = world.now();
        let again = |id: &str| self.split.get(id).is_none_or(|at| at.is_some_and(|at| at <= now));
        let rows = self.forest.set(&queue.target).into_iter().flat_map(|s| s.0);
        let ready: HashSet<String> = rows.filter(|r| r.ready).map(|r| r.id).collect();
        // Часть второй раз не делят; спрятанную оставил упавший посреди деления процесс, и её доделывают.
        let big = |is: &Issue| {
            let part = is.labels.iter().any(|l| l.starts_with(PART_PREFIX));
            let due = ready.contains(&is.id) && rate::oversized(is).is_some();
            !rate::mine(is) && !part && (due || is.held() && is.splitting())
        };
        // Спрятанной в наборе нет, поэтому все задачи цели.
        let all = self.forest.all_ids(&queue.target).into_iter();
        let big: Vec<String> = all
            .filter(|id| again(id) && fresh(id) && self.starts_itself(queue, id))
            .filter(|id| self.forest.get(id).is_some_and(big))
            .map(str::to_owned)
            .collect();
        let mut changed = false;
        for id in big {
            let first = self.split.insert(id.clone(), None).is_none();
            match world.split(&id) {
                Ok(Parted::Not) => continue,
                Ok(Parted::Into(ids)) => world.say(Some(&id), &words::split_done(&id, &ids)),
                Ok(Parted::Whole(why)) => world.say(Some(&id), &words::split_failed(&why)),
                Err(e) => {
                    self.split.insert(id.clone(), Some(now + LOOK_AGAIN));
                    if !first {
                        continue;
                    }
                    let why = words::split_stuck(&format!("{e:#}"));
                    world.say(Some(&id), &why);
                    let called = world.call(Some(&id), &why);
                    self.heard(world, "уведомление", called);
                }
            }
            changed = true;
        }
        !changed || self.read_tasks(world)
    }

    /// Оценивает задачи раньше кода, когда от их сложности или риска зависит, показывать ли план и на сколько
    /// частей делить. `false` — новые метки не прочитались: начинать рано.
    fn rate_first(&mut self, world: &mut impl World, queue: &Queue, opt: Options) -> bool {
        let plans = queue.rules.rates_first() && !queue.always;
        if !(plans || opt.patience.split) || queue.pause.is_some() {
            return true;
        }
        let rows = self.forest.set(&queue.target).into_iter().flat_map(|s| s.0).filter(|r| r.ready);
        // Ради одного деления маленькую не оценивают: она цела при любой сложности.
        let unknown = |is: &Issue| {
            Level::of(is).is_none() && (plans && !rate::moded(is) || opt.patience.split && rate::may_split(is))
        };
        let new: Vec<Issue> = rows
            .filter(|r| !queue.coded.contains(&r.id) && self.starts_itself(queue, &r.id) && !self.sized.contains(&r.id))
            .filter_map(|r| self.forest.get(&r.id).filter(|is| unknown(is)).cloned())
            .collect();
        new.iter().for_each(|is| world.size(is));
        if !new.is_empty() && !self.read_tasks(world) {
            return false;
        }
        // И те, кого оценить не вышло: не спрашивать на каждом шаге, их поведут как обычные.
        self.sized.extend(new.into_iter().map(|is| is.id));
        true
    }

    /// Задачи, за которые пока не браться, — с объяснением, один раз на причину; ждущие готовые — ещё и
    /// задержками.
    fn later(
        &mut self,
        world: &mut impl World,
        queue: &Queue,
        opt: Options,
        shut: Option<Timestamp>,
        power_unknown: bool,
    ) -> (HashSet<String>, Vec<Delay>) {
        let now = world.now();
        let mut later = HashSet::new();
        let mut why = BTreeMap::new();
        let mut delays = Vec::new();
        let ready: Vec<_> = self.forest.set(&queue.target).into_iter().flat_map(|s| s.0).filter(|r| r.ready).collect();
        let waiting: HashSet<&str> =
            ready.iter().map(|r| r.id.as_str()).filter(|id| self.starts_itself(queue, id)).collect();
        for a in self.agents.iter().flatten().filter(|a| a.state() != State::Done && !ours(queue, &a.id)) {
            for id in self.issues_of(a) {
                later.insert(id.to_owned());
                why.insert(format!("{} {id}", a.id), (Some(id.to_owned()), words::session_works(&a.id)));
                if waiting.contains(id) {
                    delay(&mut delays, Reason::Session { session: a.id.clone() }, id);
                }
            }
        }
        // Место спрашиваем, только когда есть что начинать.
        let free = ready.iter().any(|r| !ours_issue(queue, &r.id)).then(|| world.free_space()).flatten();
        if let Some(free) = free.filter(|free| *free < opt.min_free) {
            why.insert("место".to_owned(), (None, words::cramped(free, opt.min_free)));
            later.extend(ready.iter().map(|r| r.id.clone()));
            // До десятой гигабайта, как в словах: иначе запись менялась бы на каждом шаге.
            let free = (free + 50_000_000) / 100_000_000 * 100_000_000;
            for row in ready.iter().filter(|r| waiting.contains(r.id.as_str())) {
                delay(&mut delays, Reason::Disk { free, need: opt.min_free }, &row.id);
            }
        }
        // Окно всех моделей держит любую задачу, окно одной — смотря какая у задачи модель.
        let by_model = self.limits.verdict(None, opt.week_limit, opt.pace, now).by_model;
        for row in &ready {
            let Some(is) = self.forest.get(&row.id) else { continue };
            let raised = queue.raised(&row.id);
            // Задаче с сессией, без критериев или уже отложенной новой сессии сейчас не будет.
            // Задачу человека очередь не берёт, поэтому оценивать её незачем: оценщик на ней ошибётся.
            let starts = || !queue.jobs.iter().any(|j| j.issue == row.id) && !later.contains(&row.id);
            if by_model
                && shut.is_none()
                && !self.unplugged
                && queue.pause.is_none()
                && starts()
                && !for_person(is)
                && !rate::unspecified(is)
                && world.model(is, raised).is_none()
            {
                world.size(is);
            }
            let verdict = self.limits.verdict(world.model(is, raised).as_deref(), opt.week_limit, opt.pace, now);
            let Some(block) = verdict.block else { continue };
            let (window, until) = (block.window, block.until);
            let name = window.name();
            let (key, text, reason) = match block.cause {
                Cause::Spent => (
                    format!("{name} потрачен"),
                    words::limit_holds(&name, words::SPENT_HOW, until),
                    Reason::Spent { window, until },
                ),
                Cause::WeekLimit => {
                    let text = words::week_limit(&name, window.used, opt.week_limit, window.resets);
                    (
                        format!("{name} {}", opt.week_limit),
                        format!("{text}. Новых задач до тех пор нет"),
                        Reason::WeekLimit { window, limit: opt.week_limit, until },
                    )
                }
                // Срок сдвигается с каждым чтением лимитов: повтором это не считается.
                Cause::Pace => (
                    format!("{name} {}", words::PACE_HOW),
                    words::limit_holds(&name, words::PACE_HOW, until),
                    Reason::Pace { window, until },
                ),
            };
            // Спрашиваем, только когда строка сказана впервые: это запрос на каждый аккаунт.
            if !matches!(block.cause, Cause::Pace) && !self.waits.contains(&key) && !why.contains_key(&key) {
                world.spare(None, world.model(is, raised).as_deref(), opt.week_limit);
            }
            why.entry(key).or_insert((None, text));
            later.insert(row.id.clone());
            // Живую сессию прежней очереди эта возьмёт как свою: лимиты её не задерживают.
            let former = self.former.get(&row.id).and_then(|(session, _)| self.state_of(session));
            if waiting.contains(row.id.as_str()) && former.is_none_or(|state| state == State::Done) {
                delay(&mut delays, reason, &row.id);
            }
        }
        // До своего часа очередь не начнёт ни одной, хоть бы остальное и прошло: названа причина, что кончится
        // последней. Назначенное на час ждёт его, и об этом уже сказано.
        let begins = queue.begin.is_some_and(|at| now < at);
        self.shut = None;
        if let Some(until) = shut.filter(|_| !begins && !waiting.is_empty()) {
            delays.retain(|d| d.why.until().is_some_and(|at| at > until));
            let named: HashSet<String> = delays.iter().flat_map(|d| d.tasks.iter().cloned()).collect();
            for row in ready.iter().filter(|r| waiting.contains(r.id.as_str()) && !named.contains(&r.id)) {
                delay(&mut delays, Reason::Hours { until }, &row.id);
            }
            if queue.pause.is_none() {
                self.shut = Some(until);
                why.insert(format!("часы {until}"), (None, words::off_hours(until)));
            }
        }
        // Срока у розетки нет, и без неё не поможет ничто другое: названа она одна.
        if self.unplugged && !begins && !waiting.is_empty() {
            delays.clear();
            for row in ready.iter().filter(|r| waiting.contains(r.id.as_str())) {
                delay(&mut delays, Reason::Unplugged, &row.id);
            }
            why.insert("розетка".to_owned(), (None, words::UNPLUGGED.to_owned()));
        }
        if power_unknown {
            why.insert("питание".to_owned(), (None, words::POWER_UNKNOWN.to_owned()));
        }
        // Сессию остановил сам лимит: задача ждёт сброса, а у другого аккаунта он может быть.
        // Сессию другого аккаунта будят на нём же: переход очереди ей не поможет.
        let away = world.away();
        let own = |p: &&Parked| !p.session.as_ref().is_some_and(|s| away.contains(s));
        for p in queue.parked.iter().filter(|p| matches!(p.why, Why::Limit { .. })).filter(own) {
            let key = format!("{} запас", p.issue);
            if !self.waits.contains(&key) {
                let model = self.forest.get(&p.issue).and_then(|is| world.model(is, queue.raised(&p.issue)));
                world.spare(Some(&p.issue), model.as_deref(), opt.week_limit);
            }
            // Строки нет, есть только ключ: не спрашивать на каждом шаге.
            why.insert(key, (Some(p.issue.clone()), String::new()));
        }
        let fresh = why.iter().filter(|(key, (_, text))| !self.waits.contains(*key) && !text.is_empty());
        for (_, (issue, text)) in fresh {
            world.say(issue.as_deref(), text);
        }
        self.waits = why.into_keys().collect();
        (later, delays)
    }

    fn sessions(&self) -> Option<Vec<Session>> {
        let all = self.agents.as_ref()?;
        Some(all.iter().map(|a| Session { id: a.id.clone(), state: a.state() }).collect())
    }

    fn view(&self, world: &mut impl World, queue: &Queue, opt: Options, later: HashSet<String>) -> View<'_> {
        let idle = self.agents.iter().flatten().filter(|a| a.state() == State::Done && !ours(queue, &a.id));
        let busy = self.agents.iter().flatten().filter(|a| a.state() != State::Done && !ours(queue, &a.id));
        // Очередь не начинала только те, у которых нашлась чужая сессия, нет критериев или согласия с планом.
        let new = |why: &Why| matches!(why, Why::HasSession | Why::NoCriteria) || why.plans();
        let parked = queue.parked.iter().filter(|p| !new(&p.why)).map(|p| &p.issue);
        let ids = queue.jobs.iter().map(|j| &j.issue).chain(parked);
        let begun = ids.filter(|id| !queue.merged.contains(*id));
        let closed = begun.filter(|id| self.forest.get(id).is_some_and(Issue::closed));
        // Git не ответил — считаем, что код не дошёл: лучше лишний раз спросить.
        let unmerged = closed.filter(|id| !world.landed(id).unwrap_or(false)).cloned().collect();
        let mut pulses = self.pulses.clone();
        self.hear(world, queue, &mut pulses);
        let (late, waits): (Vec<_>, Vec<_>) = self.guards.iter().partition(|(_, g)| **g == Guard::Late);
        let chosen = |j: &Job| world.chosen(self.forest.get(&j.issue)?, j.session.as_ref()?);
        let models = queue.jobs.iter().filter_map(|j| Some((j.issue.clone(), chosen(j)?))).collect();
        View {
            forest: &self.forest,
            listed: self.tasks_at,
            now: world.now(),
            hours: opt.hours,
            zone: world.zone(),
            unplugged: self.unplugged,
            gone: world.habits().holds(world.now(), &world.zone()),
            absent: world.habits().present.closed_until(world.now(), &world.zone()).is_some(),
            parallel: opt.parallel,
            ahead: opt.ahead,
            ask: opt.ask,
            // Без списка сессий неизвестно, нет ли у задачи уже своей.
            hold: self.agents.is_none(),
            strain: self.strain,
            later,
            blind: self.agents.is_none(),
            busy: busy.flat_map(|a| self.issues_of(a)).map(str::to_owned).collect(),
            fresh_above: opt.fresh_above,
            patience: opt.patience,
            models,
            idle: idle.flat_map(|a| self.issues_of(a)).map(str::to_owned).collect(),
            alone: opt.alone,
            unmerged,
            pulses,
            grace: world.brief(LAUNCH_GRACE),
            former: self.former.clone(),
            away: world.away(),
            guarded: waits.into_iter().map(|(session, _)| session.clone()).collect(),
            unreviewed: late.into_iter().map(|(session, _)| session.clone()).collect(),
            changed: self.changed.clone(),
            saved: self.saved.clone(),
            awake: self.awake,
            slept: self.slept,
            calm: self.calm.clone(),
            cap: opt.cap,
            cap_bug_tokens: opt.cap_bug_tokens,
            past: self.past.clone(),
            spent: 0,
            spent_today: 0,
        }
    }
}

/// Поднимает сервер базы и читает задачи, пока не остынет предохранитель bd. Ошибка — почему
/// не вышло.
fn raise(world: &mut impl World) -> Result<Vec<Issue>> {
    world.start_dolt()?;
    let until = world.now() + world.brief(DOLT_COOLDOWN);
    loop {
        match world.tasks() {
            Ok(issues) => {
                world.say(None, words::DOLT_RAISED);
                return Ok(issues);
            }
            Err(e) if world.now() >= until || world.interrupted() => return Err(e),
            Err(_) => world.sleep(Duration::from_secs(1)),
        }
    }
}

/// Говорит, что работу вернули сессии и почему.
fn tell_returned(world: &mut impl World, issue: &str, words: &Words) {
    match words {
        Words::Fix(flaw) => world.say(Some(issue), &format!("{}{}", words::RETURNED, words::flaw(flaw))),
        Words::Slept => world.say(Some(issue), words::AFTER_SLEEP),
        _ => {}
    }
}

/// Доллары из командной строки в миллионные доли.
pub fn micros(dollars: u32) -> u64 {
    u64::from(dollars) * 1_000_000
}

/// Добавляет задачу к задержке с той же причиной.
fn delay(delays: &mut Vec<Delay>, why: Reason, task: &str) {
    match delays.iter_mut().find(|d| d.why == why) {
        Some(d) => d.tasks.push(task.to_owned()),
        None => delays.push(Delay { why, tasks: vec![task.to_owned()] }),
    }
}

/// Задачу делает человек.
fn for_person(is: &Issue) -> bool {
    is.labels.iter().any(|l| l == crate::model::HUMAN_LABEL)
}

/// Задача уже взята очередью: ждёт она не места на диске.
fn ours_issue(queue: &Queue, issue: &str) -> bool {
    queue.jobs.iter().any(|j| j.issue == issue) || queue.parked.iter().any(|p| p.issue == issue)
}

/// Сессия очереди, а не чужая.
fn ours(queue: &Queue, session: &str) -> bool {
    let jobs = queue.jobs.iter().filter_map(|j| j.session.as_deref());
    jobs.chain(queue.parked.iter().filter_map(|p| p.session.as_deref())).any(|s| s == session)
}
