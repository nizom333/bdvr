//! Поручения страницы очереди: те же и теми же значениями, что с экрана терминала.

use std::path::Path;

use bdvr::board::{Board, Demand, Plan};
use bdvr::engine::{Engine, Pause, Queue, WholeRun, Why};
use bdvr::finish::Flaw;
use bdvr::forest::{Forest, Target};
use bdvr::how::{self, How};
use bdvr::settings::Value;
use bdvr::store::{Id, New};
use bdvr::tasks::Door;
use bdvr::{accept, config, digest, exits, merge, rate, settings, tab, watch, words, work};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{diff, fixes};

/// Что странице позволено просить: остального очередь от окна не услышит.
#[derive(Clone, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Act {
    Pause,
    Resume,
    /// «Звать меня»: `accept` — очередь принимает сама.
    Call {
        accept: bool,
        /// «Всегда»: человек нужен перед каждым планом и слиянием.
        #[serde(default)]
        always: bool,
    },
    Answer {
        issue: String,
        text: String,
    },
    /// «Отдать модели сильнее».
    Stronger {
        issue: String,
        since: Timestamp,
    },
    /// «Убрать этот критерий»: `what` — тот, что был на карточке.
    Unmet {
        issue: String,
        since: Timestamp,
        what: String,
    },
    /// «Впредь сразу отдавать модели сильнее».
    Auto {
        on: bool,
    },
    /// «Начать»: назначить запуск эпика или группы на `at`, а без него — следом за идущей.
    Start {
        target: Target,
        at: Option<Timestamp>,
        parallel: u8,
        accept: bool,
        #[serde(default)]
        always: bool,
        /// «Ночью решать самой»: только этот запуск.
        #[serde(default)]
        alone: bool,
    },
    /// Отменить назначенный запуск.
    Unstart {
        target: Target,
    },
    /// Выключатель «сама».
    Chain {
        on: bool,
    },
    /// «Новая задача»: запись одной строкой.
    New {
        title: String,
    },
    /// Вернуть отложенную: у остановки перед слиянием это «Влить».
    Retry {
        issue: String,
        since: Timestamp,
    },
    /// «Прочитал» у места, что читать самому; `key` — из показанного.
    Read {
        key: String,
    },
    /// «Влить» после прочтения: `tip` — коммит, что был показан. `issue` — задача, эпик или группа.
    Land {
        issue: String,
        tip: String,
        since: Option<Timestamp>,
    },
    /// «Вернуть с замечанием» эпику или группе: замечание становится задачей в них же.
    Return {
        issue: String,
        tip: String,
        text: String,
    },
    /// «Режим» задач.
    Mode {
        issues: Vec<String>,
        mode: Way,
    },
    /// «Сдать на проверку» свою работу.
    Submit {
        issue: String,
    },
    /// «Открыть в редакторе» копию задачи.
    Folder {
        issue: String,
    },
    /// Что не названо, то не закрепляется за задачей: его по-прежнему выбирает правило.
    Model {
        issue: String,
        model: Option<String>,
        effort: Option<String>,
    },
    /// Порядок запуска ждущих задач, первая — первой.
    Order {
        issues: Vec<String>,
    },
    /// «Начать с этих»: названные встают в начало порядка, остальной порядок прежний.
    First {
        issues: Vec<String>,
    },
    /// «В группу», как `bdvr group add`.
    Group {
        issues: Vec<String>,
        name: String,
    },
    /// «Объединить», как `bdvr merge`: всё вливается в первую.
    Merge {
        issues: Vec<String>,
    },
    /// Убрать из готовых: очередь отложенную не берёт.
    Defer {
        issues: Vec<String>,
    },
    /// Отмена «Отложить»: задача снова среди готовых.
    Undefer {
        issues: Vec<String>,
    },
    /// «Записать»: предложенные критерии, что человек уже видел.
    Criteria {
        issue: String,
        criteria: Vec<String>,
    },
    /// «Исправить»: пропавший файл `from` в описании заменяется нынешним путём или убирается.
    Path {
        issue: String,
        from: String,
    },
    /// «Закрыть как дубль» задачи `of`, как `bdvr task close --duplicate-of`.
    Duplicate {
        issue: String,
        of: String,
        /// Была отложена: отмена откладывает снова.
        deferred: bool,
    },
    /// Отмена «Закрыть как дубль».
    Reopen {
        issue: String,
        of: String,
        deferred: bool,
    },
    /// «Оставить»: о задаче молчат, пока не появится признак не из `signs`.
    Keep {
        issue: String,
        signs: Vec<String>,
    },
}

/// Что выбрали в «Режиме».
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    /// По правилу: без своей метки.
    Rule,
    Auto,
    Stop,
    Step,
    Mine,
}

const MODELS: [&str; 4] = ["haiku", "sonnet", "opus", "fable"];
const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// Почему отказано. Слова на обоих языках — в `window/ui/words.ts`.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "why", rename_all = "snake_case")]
pub enum Refusal {
    NoHome,
    NoBoard,
    NoQueue,
    AlreadyStopped,
    NotLed {
        command: String,
    },
    EmptyAnswer,
    EmptyTitle,
    ForeignTask {
        issue: String,
    },
    /// «По шагам» у задачи, код которой уже пишут.
    Coded {
        issue: String,
    },
    /// Себе задачу сейчас не взять; `reason` — почему.
    NotTaken {
        reason: String,
    },
    NotAsked {
        issue: String,
    },
    /// Готовое ждёт «Влить»: продолжение очереди и есть согласие на слияние.
    AwaitsLand {
        issue: String,
    },
    AlreadyTold {
        issue: String,
    },
    /// Прогон после «Влить» ещё не ответил: возвращать готовое рано.
    Runs {
        issue: String,
    },
    /// Задача ждёт уже не того, что на карточке.
    Changed {
        issue: String,
    },
    /// Очередь за задачу уже бралась: модель ей не меняют.
    Started {
        issue: String,
    },
    /// Задачу держит очередь или чужое слияние: откладывать нельзя.
    Held {
        issue: String,
    },
    NotSession {
        session: String,
    },
    /// Очередь этого проекта её не ведёт: писать туда из окна нельзя.
    ForeignSession {
        session: String,
    },
    /// Что-то из отмеченного читать самому ещё не прочитано.
    Unread {
        issue: String,
    },
    NoEditor,
    /// Файла нет там, где его открывать.
    NoFile,
    /// Строка агенту не доставлена: сессия не приняла ввод.
    Unsent,
    NoClipboard,
    /// Mac не пустил к папке проекта.
    Denied,
    /// Проект велит ждать человека (`queue.accept_changes`).
    ProjectCalls,
    /// Без ревью всей работы очередь сама не принимает.
    NoReview,
    /// Проект выключил подъём на модель сильнее (`queue.stronger`).
    ProjectForbids,
    /// Что сказала библиотека или система: показывается как есть.
    Other {
        text: String,
    },
}

impl From<anyhow::Error> for Refusal {
    fn from(e: anyhow::Error) -> Self {
        Self::Other { text: format!("{e:#}") }
    }
}

pub type Result<T> = std::result::Result<T, Refusal>;

fn ensure(holds: bool, or: impl FnOnce() -> Refusal) -> Result<()> {
    if holds { Ok(()) } else { Err(or()) }
}

fn other(text: String) -> Refusal {
    Refusal::Other { text }
}

pub fn board(home: &Path, project: &Path) -> Result<Board> {
    let root = home.join(".config/bdvr");
    // `open` завёл бы доску и там, где её не было.
    ensure(Board::place(&root, project).join("board.db").is_file(), || Refusal::NoBoard)?;
    Ok(Board::open(&root, project)?)
}

/// Хранилище задач то же, что у идущей очереди.
pub(crate) fn tasks(home: &Path, project: &Path, board: &Board) -> Result<Door> {
    let how = match board.note::<How>(how::KEY)? {
        Some(how) => how,
        None => How::new(settings::Layer::flags([]), config::layers(home, project).0),
    };
    Ok(Door::named(how.store, home, project))
}

/// Режим и модель — метки задачи: их пишут в хранилище задач, очередь прочтёт их сама, даже идущая.
fn mark(home: &Path, project: &Path, board: &Board, issue: &str, set: &[(&str, Option<&str>)]) -> Result<()> {
    let tasks = tasks(home, project, board)?;
    let all = tasks.list()?;
    let is = all.iter().find(|is| is.id == issue).ok_or_else(|| Refusal::ForeignTask { issue: issue.to_owned() })?;
    for &(pin, value) in set {
        let new = value.map(|value| format!("{pin}{value}"));
        for old in is.labels.iter().filter(|l| l.starts_with(pin) && Some(*l) != new.as_ref()) {
            tasks.unlabel(issue, old)?;
        }
        if let Some(new) = new.filter(|new| !is.labels.contains(new)) {
            tasks.label(issue, &new)?;
        }
    }
    Ok(())
}

/// Отложить — статус задачи, а не поручение: пишется в хранилище задач сразу.
fn defer(home: &Path, project: &Path, board: &Board, issues: &[String]) -> Result<()> {
    let queue = board.queue()?;
    let tasks = tasks(home, project, board)?;
    let all = tasks.list()?;
    // Сначала проверяются все: отказ на третьей не должен оставить две отложенными.
    for issue in issues {
        let held = queue.as_ref().is_some_and(|q| {
            q.job(issue).is_some() || q.parked(issue).is_some_and(|p| p.why.returns() || p.why.open())
        });
        let is = all.iter().find(|is| is.id == *issue).ok_or_else(|| Refusal::ForeignTask { issue: issue.clone() })?;
        let merging = all.iter().any(|main| !main.closed() && main.merging().any(|of| of == issue));
        ensure(!held && !is.closed() && !is.held() && !merging, || Refusal::Held { issue: issue.clone() })?;
    }
    issues.iter().try_for_each(|issue| Ok(tasks.defer(issue)?))
}

fn group(home: &Path, project: &Path, board: &Board, name: &str, issues: &[String]) -> Result<()> {
    let tasks = tasks(home, project, board)?;
    let all = tasks.list()?;
    if let Some(issue) = issues.iter().find(|id| !all.iter().any(|is| is.id == **id)) {
        return Err(Refusal::ForeignTask { issue: issue.clone() });
    }
    Ok(bdvr::group::add(&tasks, name, issues, |_| {})?)
}

fn merge(home: &Path, project: &Path, board: &Board, issues: &[String]) -> Result<()> {
    let Some((keep, others)) = issues.split_first() else { return Err(other(words::MERGE_NOTHING.to_owned())) };
    let tasks = tasks(home, project, board)?;
    let plan = merge::plan(&Forest::new(tasks.list()?), keep, others, &merge::taken(board)?)?;
    Ok(merge::apply(&tasks, &accept::root(home), &work::main_tree(project), &plan)?)
}

pub fn perform(home: &Path, project: &Path, act: Act) -> Result<()> {
    let board = board(home, project)?;
    // Этим поручениям идущая очередь не нужна.
    match &act {
        Act::Chain { on } => return Ok(board.set_chain(*on)?),
        Act::Read { key } => return diff::mark_read(&board, key.clone()),
        Act::Land { issue, tip, since } => return land(home, project, &board, issue, tip, *since),
        Act::Return { issue, tip, text } => return send_back(home, project, &board, issue, tip, text),
        Act::Start { target, at, parallel, accept, always, alone } => {
            return start(
                home,
                project,
                &board,
                Plan {
                    target: target.clone(),
                    at: *at,
                    parallel: (*parallel).clamp(1, 3),
                    accept: *accept && !*always,
                    always: *always,
                    alone: *alone,
                },
            );
        }
        Act::Unstart { target } => return unstart(&board, target),
        Act::Auto { on } => return auto(home, project, &board, *on),
        Act::New { title } => return add(home, project, title),
        Act::Defer { issues } => return defer(home, project, &board, issues),
        Act::Undefer { issues } => {
            let tasks = tasks(home, project, &board)?;
            return issues.iter().try_for_each(|issue| Ok(tasks.undefer(issue)?));
        }
        Act::Group { issues, name } => return group(home, project, &board, name.trim(), issues),
        Act::Merge { issues } => return merge(home, project, &board, issues),
        Act::Criteria { issue, criteria } => return fixes::write(home, project, &board, issue, criteria),
        Act::Path { issue, from } => return fixes::repath(home, project, &board, issue, from),
        Act::Duplicate { issue, of, .. } => return fixes::duplicate(home, project, &board, issue, of),
        Act::Reopen { issue, of, deferred } => return fixes::reopen(home, project, &board, issue, of, *deferred),
        Act::Keep { issue, signs } => return fixes::keep(&board, issue, signs),
        Act::Mode { issues, mode } => return set_mode(home, project, &board, issues, *mode),
        Act::Folder { issue } => return diff::open_folder(home, project, issue),
        Act::Model { issue, model, effort } => {
            let (model, effort) = (model.as_deref(), effort.as_deref());
            let known = model.is_none_or(|m| MODELS.contains(&m)) && effort.is_none_or(|e| EFFORTS.contains(&e));
            ensure(known && (model.is_some() || effort.is_some()), || {
                other([model, effort].into_iter().flatten().collect::<Vec<_>>().join(", "))
            })?;
            let taken = board
                .queue()?
                .is_some_and(|q| q.job(issue).is_some() || q.parked(issue).is_some() || q.done.contains(issue));
            ensure(!taken, || Refusal::Started { issue: issue.clone() })?;
            let asked = [(rate::MODEL_PIN, model), (rate::EFFORT_PIN, effort)];
            let set: Vec<_> = asked.into_iter().filter(|(_, value)| value.is_some()).collect();
            return mark(home, project, &board, issue, &set);
        }
        _ => {}
    }
    let queue = board.queue()?.ok_or(Refusal::NoQueue)?;
    let resume = || words::at_project("bdvr resume", project);
    let act = match act {
        Act::First { mut issues } => {
            let rest: Vec<String> = queue.order.iter().filter(|id| !issues.contains(id)).cloned().collect();
            issues.extend(rest);
            Act::Order { issues }
        }
        act => act,
    };
    let demand = match act {
        Act::Order { issues } => {
            // Стоящая очередь поручений не читает, а окно должно показать новый порядок сразу: под её замком
            // пишем сами.
            if let Some(_led) = Board::hold(board.dir()) {
                let mut queue = queue;
                queue.order = issues;
                board.save(&queue)?;
                return Ok(());
            }
            Demand::Order { issues }
        }
        Act::Pause => {
            ensure(board.running(), || Refusal::AlreadyStopped)?;
            Demand::Pause
        }
        Act::Resume => {
            ensure(board.running(), || Refusal::NotLed { command: resume() })?;
            // Согласие на слияние даёт только «Влить»: там сверяют прочитанное и показанный коммит.
            let name = queue.target.name();
            if let Some(landing) = digest::landing(&board)?.filter(|l| l.name == name) {
                ensure(!landing.awaits(&queue), || Refusal::AwaitsLand { issue: name.to_owned() })?;
                // Показанное раньше не вольётся и потом, когда закроют нынешние задачи: его покажут снова.
                digest::refuse(&board, Some(name))?;
            }
            resume_demand(home, project, &board)?
        }
        Act::Call { accept, always } => {
            let accept = accept && !always;
            match how::call(&board, &config::applied(home, project).0, accept, always)? {
                Some(how::Uncalled::Project) => return Err(Refusal::ProjectCalls),
                Some(how::Uncalled::NoReview) => return Err(Refusal::NoReview),
                None => {}
            }
            // Стоящая очередь прочтёт выбор с доски, когда продолжится.
            if !board.running() {
                return Ok(());
            }
            Demand::Call { accept, always }
        }
        Act::Submit { issue } => {
            ensure(queue.mine.contains(&issue), || Refusal::NotAsked { issue: issue.clone() })?;
            Demand::Check { issue }
        }
        Act::Answer { issue, text } => {
            let text = text.trim().to_owned();
            ensure(!text.is_empty(), || Refusal::EmptyAnswer)?;
            let queued = queue.job(&issue).is_some() || queue.parked(&issue).is_some() || queue.done.contains(&issue);
            ensure(queued, || Refusal::ForeignTask { issue: issue.clone() })?;
            ensure(Engine::new(queue).takes_answer(&issue), || Refusal::NotAsked { issue: issue.clone() })?;
            let waits = board.demands()?;
            let told = waits.iter().any(|(_, d)| matches!(d, Demand::Answer { issue: of, .. } if *of == issue));
            ensure(!told, || Refusal::AlreadyTold { issue: issue.clone() })?;
            Demand::Answer { issue, text }
        }
        Act::Retry { issue, since } => {
            seen(&board, &queue, &issue, since)?;
            // Слияние ждёт прочтения и с кнопки «Вернуть отложенную».
            if held(&queue, &issue) {
                read_all(home, project, &issue)?;
            }
            ensure(Engine::new(queue).takes_retry(&issue), || Refusal::NotAsked { issue: issue.clone() })?;
            Demand::Retry { issue }
        }
        Act::Stronger { issue, since } => {
            seen(&board, &queue, &issue, since)?;
            ensure(Engine::new(queue).takes_raise(&issue), || Refusal::NotAsked { issue: issue.clone() })?;
            Demand::Stronger { issue }
        }
        Act::Unmet { issue, since, what } => {
            seen(&board, &queue, &issue, since)?;
            let tasks = tasks(home, project, &board)?;
            let root = accept::root(home);
            let checks = accept::list(&root, project, &issue)?;
            let flaw = queue.parked(&issue).and_then(|p| match &p.why {
                Why::Check { flaw, .. } => Some(flaw),
                _ => None,
            });
            let now = flaw.and_then(|flaw| exits::unmet(&checks, flaw));
            ensure(now.is_some_and(|c| c.what == what), || Refusal::Changed { issue: issue.clone() })?;
            exits::drop_criterion(&root, project, &board, &tasks, &issue, None)?;
            Demand::Retry { issue }
        }
        Act::Defer { .. } | Act::Undefer { .. } | Act::Mode { .. } | Act::Model { .. } | Act::Folder { .. } => {
            return Ok(());
        }
        Act::Group { .. } | Act::Merge { .. } => return Ok(()),
        Act::Criteria { .. } | Act::Path { .. } => return Ok(()),
        Act::Duplicate { .. } | Act::Reopen { .. } | Act::Keep { .. } => return Ok(()),
        Act::Read { .. } | Act::Land { .. } | Act::Return { .. } => unreachable!(),
        Act::Chain { .. } | Act::New { .. } | Act::Auto { .. } | Act::First { .. } => unreachable!(),
        Act::Start { .. } | Act::Unstart { .. } => unreachable!(),
    };
    Ok(board.demand(&demand)?)
}

fn resume_demand(home: &Path, project: &Path, board: &Board) -> Result<Demand> {
    // Как клавиша экрана: новые настройки доходят до идущей очереди.
    let (revised, _) = how::reload(board, home, project, None)?;
    let how = revised.map(|(how, _)| how);
    if let Some(how) = &how {
        how::send_rules(board, how)?;
    }
    let week_limit = how.as_ref().map(|h| h.week_limit);
    let patience = how.as_ref().map(|h| h.patience);
    let hours = how.as_ref().map(|h| h.hours);
    let accept = how.as_ref().is_some_and(|h| h.accepts());
    let (parallel, ask) = (how.as_ref().map(|h| h.parallel), how.map(|h| h.ask));
    Ok(Demand::Resume { parallel, ask, week_limit, patience, hours, budget: None, day_budget: None, accept })
}

/// Ставит задачам режим. Все проверяются раньше первой правки: отказ не должен оставить половину сделанной.
/// Начатой задаче «Делаю сам» и уход от него передаются очереди поручением, остальное — метки.
fn set_mode(home: &Path, project: &Path, board: &Board, issues: &[String], mode: Way) -> Result<()> {
    let queue = board.queue()?;
    let tasks = tasks(home, project, board)?;
    let forest = Forest::new(tasks.list()?);
    let alone = board.note::<How>(how::KEY)?.is_some_and(|how| how.no_branch);
    let mut demands = Vec::new();
    for issue in issues {
        ensure(forest.get(issue).is_some(), || Refusal::ForeignTask { issue: issue.clone() })?;
        let Some(q) = &queue else { continue };
        let engine = Engine::new(q.clone());
        let parked = q.parked(issue);
        let coded = q.job(issue).is_some() || parked.is_some_and(|p| p.session.is_some() && !p.why.plans());
        let yours = q.mine.contains(issue);
        ensure(mode != Way::Step || !coded && !yours, || Refusal::Coded { issue: issue.clone() })?;
        if mode == Way::Mine && !yours && (q.job(issue).is_some() || parked.is_some()) {
            let takes = engine.takes_over(issue, &forest, alone);
            takes.map_err(|why| Refusal::NotTaken { reason: words::not_taken(&why) })?;
            demands.push(Demand::Take { issue: issue.clone() });
        }
        if mode != Way::Mine && yours {
            ensure(engine.gives(issue), || Refusal::NotAsked { issue: issue.clone() })?;
            demands.push(Demand::Give { issue: issue.clone() });
        }
    }
    // Начало метки: всё с ним, кроме новой, снимается.
    let (stop, merge) = rate::STOP.split_at(rate::STOP.len() - "merge".len());
    let own = match mode {
        Way::Auto => Some(rate::AUTO),
        Way::Step => Some(rate::STEPS),
        Way::Mine => Some(rate::MINE),
        Way::Rule | Way::Stop => None,
    };
    let mut set = [(stop, (mode == Way::Stop).then_some(merge)), ("mode:", own.map(|l| &l["mode:".len()..]))];
    // Сначала новая метка: упавшая посреди правка не оставит задачу без остановки.
    set.sort_by_key(|(_, value)| value.is_none());
    for issue in issues {
        mark(home, project, board, issue, &set)?;
    }
    demands.iter().try_for_each(|demand| Ok(board.demand(demand)?))
}

/// Задача стоит перед слиянием и ждёт согласия.
fn held(queue: &Queue, issue: &str) -> bool {
    queue.parked(issue).is_some_and(|p| matches!(p.why, Why::Check { flaw: Flaw::Held { .. }, .. }))
}

/// Всё отмеченное прочитано; отдаёт коммит, что показан.
fn read_all(home: &Path, project: &Path, issue: &str) -> Result<String> {
    let review = diff::review(home, project, issue)?;
    let unread = review.files.iter().any(|f| f.place.is_some() && !f.read);
    ensure(!unread, || Refusal::Unread { issue: issue.to_owned() })?;
    // Пустой ответ git не отличить от пустой разницы: вслепую не вливают.
    ensure(!review.files.is_empty(), || Refusal::Changed { issue: issue.to_owned() })?;
    Ok(review.tip)
}

/// Что изменило «Больше не останавливать здесь»: по нему страница называет, как вернуть.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "rule", rename_all = "snake_case")]
pub enum Dropped {
    /// Метка остановки снята с задачи.
    Label,
    /// `git.land` убран из названных файлов.
    Land { project: bool, person: bool },
    /// Очередь принимает сама («Звать меня: в беде»).
    Call,
}

/// Меняет правило, что остановило; само слияние по-прежнему за «Влить».
pub fn never_here(home: &Path, project: &Path, issue: &str) -> Result<Dropped> {
    let changed = || Refusal::Changed { issue: issue.to_owned() };
    let board = board(home, project)?;
    if board.queue()?.is_some_and(|queue| held(&queue, issue)) {
        let mode = Way::Auto;
        perform(home, project, Act::Mode { issues: vec![issue.to_owned()], mode })?;
        return Ok(Dropped::Label);
    }
    let landing = digest::landing(&board)?.filter(|l| l.name == issue).ok_or_else(changed)?;
    if landing.rule == digest::Rule::Risky {
        perform(home, project, Act::Call { accept: true, always: false })?;
        return Ok(Dropped::Call);
    }
    let entry = settings::find("git.land").map_err(other)?;
    let still = || settings::resolve(entry, &config::layers(home, project).0).0.text() != Some("auto");
    let in_project = still() && config::save(&config::project(project)?, entry, None, false)?;
    let in_person = still() && config::save(&config::person(home), entry, None, true)?;
    // Остановку задают ещё и флаги запуска: тогда файлы ничего не меняют.
    ensure(!still(), || Refusal::ProjectForbids)?;
    Ok(Dropped::Land { project: in_project, person: in_person })
}

/// Эпик или группа всё ещё ждут слова, и в их ветке тот самый коммит, что человек видел.
fn standing(home: &Path, project: &Path, board: &Board, issue: &str, tip: &str) -> Result<Target> {
    let changed = || Refusal::Changed { issue: issue.to_owned() };
    let queue = board.queue()?.ok_or(Refusal::NoQueue)?;
    let waits = digest::landing(board)?.is_some_and(|l| l.awaits(&queue));
    let stands = waits || matches!(queue.pause, Some(Pause::Whole { .. }));
    let ours = stands && queue.target.name() == issue;
    ensure(ours, changed)?;
    let scope = diff::scope(home, project, board, issue)?;
    let head = diff::commit(project, &format!("refs/heads/{}", scope.branch));
    ensure(scope.tip == tip && head.is_none_or(|head| head == tip), changed)?;
    ensure(board.running(), || Refusal::NotLed { command: words::at_project("bdvr resume", project) })?;
    let told = demands_resume(board)?;
    ensure(!told, || Refusal::AlreadyTold { issue: issue.to_owned() })?;
    Ok(queue.target)
}

fn demands_resume(board: &Board) -> Result<bool> {
    Ok(board.demands()?.iter().any(|(_, d)| matches!(d, Demand::Resume { .. })))
}

fn land(home: &Path, project: &Path, board: &Board, issue: &str, tip: &str, since: Option<Timestamp>) -> Result<()> {
    let changed = || Refusal::Changed { issue: issue.to_owned() };
    let queue = board.queue()?.ok_or(Refusal::NoQueue)?;
    if held(&queue, issue) {
        let since = since.ok_or_else(changed)?;
        seen(board, &queue, issue, since)?;
        ensure(read_all(home, project, issue)? == tip, changed)?;
        return perform(home, project, Act::Retry { issue: issue.to_owned(), since });
    }
    standing(home, project, board, issue, tip)?;
    read_all(home, project, issue)?;
    digest::refuse(board, None)?;
    Ok(board.demand(&resume_demand(home, project, board)?)?)
}

fn send_back(home: &Path, project: &Path, board: &Board, issue: &str, tip: &str, text: &str) -> Result<()> {
    let text = text.trim();
    ensure(!text.is_empty(), || Refusal::EmptyAnswer)?;
    let target = standing(home, project, board, issue, tip)?;
    // Идущий прогон вольёт готовое, не дожидаясь доделки: возвращать можно, только когда он ответил.
    let goes = board.queue()?.is_some_and(|q| q.whole == WholeRun::Goes);
    ensure(!goes, || Refusal::Runs { issue: issue.to_owned() })?;
    let title = line_of(text);
    let labels = match &target {
        Target::Group(name) => vec![bdvr::group::label(name)],
        _ => Vec::new(),
    };
    let id = match &target {
        Target::Epic(name) => Id::In(name),
        _ => Id::Any,
    };
    // Без критериев очередь задачу не начнёт, а спрашивать их у вернувшего замечание незачем.
    let acceptance = words::REMARK_CRITERIA;
    let new = New { id, title: &title, description: text, acceptance, labels: &labels, ..New::default() };
    // Раньше задачи: закроют её без кода — готовое всё равно покажут снова, а не вольют.
    digest::refuse(board, Some(issue))?;
    let made = tasks(home, project, board)?.create(&new)?;
    // Это починка готового: тесты её сессия запускает и тогда, когда прогон отложен на конец эпика.
    board.put(&digest::repair_note(&made), &true)?;
    Ok(board.demand(&resume_demand(home, project, board)?)?)
}

/// Название задачи — первая строка замечания.
fn line_of(text: &str) -> String {
    let first = text.lines().next().unwrap_or_default();
    first.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(100).collect()
}

/// Очередь этой цели, что ещё не начинала и ждёт своего часа.
fn waiting(board: &Board, target: &Target) -> Result<Option<Queue>> {
    let fresh = |q: &Queue| q.jobs.is_empty() && q.parked.is_empty() && q.done.is_empty();
    Ok(board.queue()?.filter(|q| q.target == *target && fresh(q) && q.begin.is_some_and(|at| at > Timestamp::now())))
}

/// Вторую очередь в проекте окно не заводит: либо меняет ту, что ждёт, либо записывает назначение — его
/// возьмёт ведущий или следующий запуск.
fn start(home: &Path, project: &Path, board: &Board, plan: Plan) -> Result<()> {
    let files = config::applied(home, project).0;
    let how = board.note::<How>(how::KEY)?;
    match how::uncalled(how.as_ref(), &files, plan.accept) {
        Some(how::Uncalled::Project) => return Err(Refusal::ProjectCalls),
        Some(how::Uncalled::NoReview) => return Err(Refusal::NoReview),
        None => {}
    }
    let Some(mut queue) = waiting(board, &plan.target)? else {
        let started = board.queue()?.is_some_and(|q| q.target == plan.target);
        ensure(!started, || Refusal::Started { issue: plan.target.name().to_owned() })?;
        return Ok(board.set_plan(Some(&plan))?);
    };
    how::call(board, &files, plan.accept, plan.always)?;
    if let Some(_led) = Board::hold(board.dir()) {
        queue.always = plan.always;
        (queue.begin, queue.alone) = (plan.at, plan.alone);
        if let Some(mut how) = board.note::<How>(how::KEY)? {
            how.parallel = plan.parallel;
            board.put(how::KEY, &how)?;
        }
        return Ok(board.save(&queue)?);
    }
    // Идущая держит «Звать меня» в памяти: запись на доске до неё не доходит.
    board.demand(&Demand::Call { accept: plan.accept && !plan.always, always: plan.always })?;
    Ok(board.demand(&Demand::Begin { at: plan.at, parallel: plan.parallel, alone: plan.alone })?)
}

fn unstart(board: &Board, target: &Target) -> Result<()> {
    if board.plan()?.is_some_and(|p| p.target == *target) {
        board.set_plan(None)?;
    } else if waiting(board, target)?.is_some() {
        match Board::hold(board.dir()) {
            Some(_led) => {
                board.clear()?;
            }
            None => board.demand(&Demand::Stop)?,
        }
    }
    Ok(())
}

/// Карточка не устарела, и об этой задаче очереди ещё ничего не передано.
fn seen(board: &Board, queue: &Queue, issue: &str, since: Timestamp) -> Result<()> {
    // Согласие даётся на то, что человек видел на карточке.
    let other = queue.parked(issue).is_some_and(|p| p.since != since);
    ensure(!other, || Refusal::Changed { issue: issue.to_owned() })?;
    let told = board
        .demands()?
        .iter()
        .any(|(_, d)| matches!(d, Demand::Retry { issue: of } | Demand::Stronger { issue: of } if of == issue));
    ensure(!told, || Refusal::AlreadyTold { issue: issue.to_owned() })
}

/// Пишет `queue.stronger` в файл человека; идущая очередь берёт это сразу.
fn auto(home: &Path, project: &Path, board: &Board, on: bool) -> Result<()> {
    let entry = settings::find("queue.stronger").map_err(other)?;
    config::save(&config::person(home), entry, Some(Value::Bool(on)), true)?;
    // Файл проекта может только выключить: тогда ваш выбор ничего не меняет.
    let now = settings::resolve(entry, &config::layers(home, project).0).0.on();
    ensure(now == on, || Refusal::ProjectForbids)?;
    if board.running() {
        board.demand(&Demand::Auto { stronger: on })?;
    }
    Ok(())
}

/// Заводит задачу с одним названием в хранилище проекта.
fn add(home: &Path, project: &Path, title: &str) -> Result<()> {
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    ensure(!title.is_empty(), || Refusal::EmptyTitle)?;
    Door::of(home, project)?.create(&New { title: &title, ..New::default() })?;
    Ok(())
}

/// Строка для буфера: сессия — как клавиша `Y` на экране терминала, без неё — продолжить очередь.
pub fn command(home: &Path, project: &Path, session: Option<&str>) -> Result<String> {
    let Some(session) = session else { return Ok(words::at_project("bdvr resume", project)) };
    // Строку вставят в оболочку.
    let plain = session.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    ensure(plain, || Refusal::NotSession { session: session.to_owned() })?;
    let account = watch::queue_claude(&board(home, project)?, home, project).of(session).account;
    Ok(tab::line(account.as_deref(), project, session))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::process::Command;

    use bdvr::engine::{Job, Parked, Queue, Why, Words};
    use bdvr::forest::Target;
    use bdvr::model::Status;
    use bdvr::store::Store;

    use super::*;
    use crate::diff::tests::{commit_file, git, repo, whole};

    /// Свой дом с доской проекта, где `a` спрашивает.
    fn stand(name: &str) -> (PathBuf, PathBuf, Board) {
        let home = std::env::temp_dir().join(format!("bdvr-act-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let project = home.join("shop");
        std::fs::create_dir_all(&project).expect("папка проекта");
        let board = Board::open(&home.join(".config/bdvr"), &project).expect("доска");
        let mut queue = Queue::new(Target::Project, Timestamp::UNIX_EPOCH);
        let why = Why::Question { text: "Синий?".into() };
        let since = Timestamp::UNIX_EPOCH;
        queue.parked.push(Parked { issue: "a".into(), session: None, since, why, words: Words::GoOn });
        board.save(&queue).expect("очередь");
        (home, project, board)
    }

    fn demands(board: &Board) -> Vec<Demand> {
        board.demands().expect("поручения").into_iter().map(|(_, d)| d).collect()
    }

    fn answer(issue: &str, text: &str) -> Act {
        Act::Answer { issue: issue.into(), text: text.into() }
    }

    fn refusal(home: &Path, project: &Path, act: Act) -> Refusal {
        perform(home, project, act).expect_err("отказ")
    }

    /// Очередь идёт. Отпущенный замок ещё миг держит программа, которую в это время запускает соседний тест.
    fn lead(board: &Board) -> std::fs::File {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            if let Some(led) = Board::hold(board.dir()) {
                return led;
            }
            assert!(std::time::Instant::now() < until, "замок очереди");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// Ведущий пишет новое и отпускает замок, пока действие окна ещё идёт.
    fn meanwhile(
        board: &Board,
        project: &Path,
        led: std::fs::File,
        write: impl FnOnce(&Board) + Send,
        act: impl FnOnce(),
    ) {
        let root = board.dir().parent().expect("корень досок");
        std::thread::scope(|s| {
            s.spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(100));
                write(&Board::open(root, project).expect("доска"));
                drop(led);
            });
            act();
        });
    }

    #[test]
    fn the_window_never_writes_over_what_a_running_queue_saved_last() {
        let (home, project, board) = stand("meanwhile");
        // Очередь кончила последний шаг и убрала себя: старая вернуться не должна.
        let led = lead(&board);
        meanwhile(
            &board,
            &project,
            led,
            |b| assert!(!b.clear().expect("убрать")),
            || drop(perform(&home, &project, Act::Order { issues: vec!["a".into()] })),
        );
        assert_eq!(board.queue().expect("доска"), None, "порядок");

        let target = Target::Group("search".into());
        let mut waits = Queue::new(target.clone(), Timestamp::now());
        waits.begin = Some(Timestamp::now() + std::time::Duration::from_secs(3600));
        let mut began = waits.clone();
        began.done.push("b".into());
        let start =
            Act::Start { target: target.clone(), at: None, parallel: 2, accept: false, always: true, alone: false };
        for (name, act) in [("начать", start), ("отменить", Act::Unstart { target })] {
            board.save(&waits).expect("очередь");
            let led = lead(&board);
            meanwhile(
                &board,
                &project,
                led,
                |b| b.save(&began).expect("очередь"),
                || perform(&home, &project, act.clone()).expect("поручение"),
            );
            assert_eq!(board.queue().expect("доска"), Some(began.clone()), "{name}");
        }
    }

    #[test]
    fn a_queue_waiting_for_its_hour_learns_that_the_person_is_always_called() {
        let (home, project, board) = stand("start_always");
        let target = Target::Group("search".into());
        let mut queue = Queue::new(target.clone(), Timestamp::now());
        queue.begin = Some(Timestamp::now() + std::time::Duration::from_secs(3600));
        let start =
            || Act::Start { target: target.clone(), at: None, parallel: 2, accept: false, always: true, alone: false };

        board.save(&queue).expect("очередь");
        perform(&home, &project, start()).expect("начать без ведущего");
        assert_eq!(board.queue().expect("очередь").map(|q| q.always), Some(true));

        board.save(&queue).expect("очередь");
        let _led = lead(&board);
        perform(&home, &project, start()).expect("начать у идущей");
        let call = Demand::Call { accept: false, always: true };
        assert_eq!(demands(&board).first(), Some(&call));
    }

    #[test]
    fn starting_another_target_plans_it_and_never_makes_a_second_queue() {
        let (home, project, board) = stand("start");
        let target = Target::Group("search".into());
        let start = |at, parallel| Act::Start {
            target: target.clone(),
            at,
            parallel,
            accept: false,
            always: false,
            alone: false,
        };
        let at = Timestamp::now() + std::time::Duration::from_secs(3600);

        perform(&home, &project, start(Some(at), 2)).expect("назначить");
        perform(&home, &project, start(None, 7)).expect("передумать");

        let plan = Plan { target: target.clone(), at: None, parallel: 3, accept: false, always: false, alone: false };
        assert_eq!(board.plan().expect("назначение"), Some(plan));
        assert_eq!(board.queue().expect("очередь").map(|q| q.target), Some(Target::Project), "прежняя на месте");
        assert_eq!(demands(&board), []);
        perform(&home, &project, Act::Unstart { target: target.clone() }).expect("отменить");
        assert_eq!(board.plan().expect("назначение"), None);

        // Очередь этой цели ещё ждёт своего часа: меняется она сама, а идущей о сроке говорят поручением.
        let mut queue = Queue::new(target.clone(), Timestamp::now());
        queue.begin = Some(at);
        board.save(&queue).expect("очередь");
        perform(&home, &project, start(None, 2)).expect("начать сейчас");
        assert_eq!(board.queue().expect("очередь").and_then(|q| q.begin), None);
        board.save(&queue).expect("очередь");
        let led = lead(&board);
        perform(&home, &project, start(None, 2)).expect("начать сейчас");
        let call = Demand::Call { accept: false, always: false };
        assert_eq!(demands(&board), [call, Demand::Begin { at: None, parallel: 2, alone: false }]);
        drop(led);
        assert_eq!(board.plan().expect("назначение"), None);
    }

    #[test]
    fn an_answer_lies_on_the_board_once_even_with_nobody_leading() {
        let (home, project, board) = stand("answer");

        perform(&home, &project, answer("a", "  синий \n")).expect("ответ");

        let told = [Demand::Answer { issue: "a".into(), text: "синий".into() }];
        assert_eq!(demands(&board), told);
        assert_eq!(refusal(&home, &project, answer("a", "зелёный")), Refusal::AlreadyTold { issue: "a".into() });
        assert_eq!(demands(&board), told);
    }

    #[test]
    fn empty_and_foreign_answers_are_refused_and_the_board_stays() {
        let (home, project, board) = stand("refused");

        assert_eq!(refusal(&home, &project, answer("a", " \n")), Refusal::EmptyAnswer);
        let foreign = Refusal::ForeignTask { issue: "чужая".into() };
        assert_eq!(refusal(&home, &project, answer("чужая", "да")), foreign);
        assert_eq!(refusal(&home, &home.join("bank"), answer("a", "да")), Refusal::NoBoard);
        assert_eq!(demands(&board), []);
        assert!(!Board::place(&home.join(".config/bdvr"), &home.join("bank")).exists());
    }

    #[test]
    fn a_failed_check_goes_to_a_stronger_model_once_and_a_question_does_not() {
        let (home, project, board) = stand("stronger");
        let since = Timestamp::UNIX_EPOCH;
        let stronger = || Act::Stronger { issue: "a".into(), since };
        let _led = lead(&board);

        assert_eq!(refusal(&home, &project, stronger()), Refusal::NotAsked { issue: "a".into() });
        let mut queue = board.queue().expect("доска").expect("очередь");
        let flaw = bdvr::finish::Flaw::CheckChanged;
        (queue.parked[0].session, queue.parked[0].why) = (Some("qa".into()), Why::Check { flaw, repeated: false });
        board.save(&queue).expect("очередь");
        // Работа ждёт согласия, а не переделки.
        assert_eq!(refusal(&home, &project, stronger()), Refusal::NotAsked { issue: "a".into() });
        queue.parked[0].why =
            Why::Check { flaw: bdvr::finish::Flaw::Uncommitted { files: "a.rs".into() }, repeated: false };
        board.save(&queue).expect("очередь");

        perform(&home, &project, stronger()).expect("поручение");

        assert_eq!(refusal(&home, &project, stronger()), Refusal::AlreadyTold { issue: "a".into() });
        assert_eq!(demands(&board), [Demand::Stronger { issue: "a".into() }]);
    }

    #[test]
    fn the_stronger_model_setting_is_written_unless_the_project_forbids_it() {
        let (home, project, _) = stand("auto");
        let entry = settings::find("queue.stronger").expect("настройка");
        let now = || settings::resolve(entry, &config::layers(&home, &project).0).0.on();

        perform(&home, &project, Act::Auto { on: true }).expect("настройка");
        assert!(now());

        std::fs::create_dir_all(project.join(".bdvr")).expect("папка");
        std::fs::write(project.join(".bdvr/config.json"), r#"{"queue":{"stronger":false}}"#).expect("файл проекта");
        assert_eq!(refusal(&home, &project, Act::Auto { on: true }), Refusal::ProjectForbids);
    }

    #[test]
    fn pause_and_resume_go_to_a_led_queue_only() {
        let (home, project, board) = stand("pause");
        assert_eq!(refusal(&home, &project, Act::Pause), Refusal::AlreadyStopped);
        let command = words::at_project("bdvr resume", &project);
        let said = serde_json::to_value(refusal(&home, &project, Act::Resume)).expect("json");
        assert_eq!(said, serde_json::json!({"why": "not_led", "command": command}));
        let _led = lead(&board);

        perform(&home, &project, Act::Pause).expect("пауза");
        perform(&home, &project, Act::Resume).expect("дальше");

        // Настроек запуска на доске нет: как и экран, ничего не меняет.
        let resume = Demand::Resume {
            parallel: None,
            ask: None,
            week_limit: None,
            patience: None,
            hours: None,
            budget: None,
            day_budget: None,
            accept: false,
        };
        assert_eq!(demands(&board), [Demand::Pause, resume]);
    }

    #[test]
    fn the_chain_switch_stays_on_the_board_without_any_queue() {
        let (home, project, board) = stand("chain");
        board.clear().expect("очереди нет");

        perform(&home, &project, Act::Chain { on: true }).expect("включить");
        assert!(board.chain().expect("выключатель"));
        perform(&home, &project, Act::Chain { on: false }).expect("выключить");
        assert!(!board.chain().expect("выключатель"));
    }

    #[test]
    fn a_new_task_is_one_line_in_the_project_store() {
        let (home, project, board) = stand("new");
        // Начатая очередь без своих настроек значит beads, а его видно и из временной папки.
        board.clear().expect("очереди нет");
        std::fs::create_dir_all(home.join(".config/bdvr")).expect("настройки");
        std::fs::write(home.join(".config/bdvr/config.json"), r#"{"tasks":{"store":"own"}}"#).expect("настройки");
        let git = std::process::Command::new("git").args(["init", "-q"]).current_dir(&project).status();
        assert!(git.expect("git").success());
        bdvr::store::Store::create(&home.join(".config/bdvr"), &project, "shop", "t").expect("хранилище");
        // Иначе запись уйдёт в настоящий beads по `BEADS_DIR`.
        assert_eq!(Door::of(&home, &project).expect("дверь").kind(), bdvr::tasks::Kind::Own);

        perform(&home, &project, Act::New { title: "  Чек\n на почту ".into() }).expect("запись");

        let tasks = Door::of(&home, &project).expect("дверь").list().expect("задачи");
        assert_eq!(tasks.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["Чек на почту"]);
        assert_eq!(refusal(&home, &project, Act::New { title: " \n ".into() }), Refusal::EmptyTitle);
    }

    #[test]
    fn a_new_order_goes_to_a_led_queue_and_straight_to_the_board_of_a_stopped_one() {
        let (home, project, board) = stand("order");
        let order = |ids: &[&str]| Act::Order { issues: ids.iter().map(|id| (*id).into()).collect() };

        perform(&home, &project, order(&["b", "a"])).expect("очередь стоит");
        assert_eq!(board.queue().expect("очередь").expect("есть").order, ["b", "a"]);
        assert_eq!(demands(&board), []);

        let _led = lead(&board);
        perform(&home, &project, order(&["a", "b"])).expect("очередь идёт");
        assert_eq!(demands(&board), [Demand::Order { issues: vec!["a".into(), "b".into()] }]);
    }

    /// Своё хранилище с задачами по названиям; отдаёт их номера.
    fn own(home: &Path, project: &Path, board: &Board, titles: &[&str]) -> Vec<String> {
        board.clear().expect("очереди нет");
        std::fs::create_dir_all(home.join(".config/bdvr")).expect("настройки");
        std::fs::write(home.join(".config/bdvr/config.json"), r#"{"tasks":{"store":"own"}}"#).expect("настройки");
        let git = std::process::Command::new("git").args(["init", "-q"]).current_dir(project).status();
        assert!(git.expect("git").success());
        Store::create(&home.join(".config/bdvr"), project, "shop", "t").expect("хранилище");
        for title in titles {
            perform(home, project, Act::New { title: (*title).into() }).expect("запись");
        }
        let all = Door::of(home, project).expect("дверь").list().expect("задачи");
        let id = |title: &&str| all.iter().find(|t| t.title == *title).expect("задача").id.clone();
        titles.iter().map(id).collect()
    }

    #[test]
    fn chosen_tasks_get_a_mode_a_group_and_a_deferral_together_or_not_at_all() {
        let (home, project, board) = stand("bulk");
        let ids = own(&home, &project, &board, &["Сжать картинки", "Ленивая загрузка", "Обновить Laravel"]);
        let two = ids[..2].to_vec();
        let task = |id: &str| {
            let all = Door::of(&home, &project).expect("дверь").list().expect("задачи");
            all.into_iter().find(|t| t.id == id).expect("задача")
        };

        perform(&home, &project, Act::Mode { issues: two.clone(), mode: Way::Stop }).expect("режим");
        perform(&home, &project, Act::Group { issues: two.clone(), name: " speed ".into() }).expect("группа");
        assert!(
            two.iter().all(|id| task(id).labels.iter().any(|l| l == "group:speed") && rate::stops(&task(id), false))
        );
        assert!(task(&ids[2]).labels.is_empty());

        let said = refusal(&home, &project, Act::Group { issues: two.clone(), name: "a b".into() });
        assert_eq!(said, other(words::group_name_bad("a b")));

        let foreign = Refusal::ForeignTask { issue: "чужая".into() };
        let issues = vec![ids[2].clone(), "чужая".into()];
        assert_eq!(refusal(&home, &project, Act::Defer { issues: issues.clone() }), foreign);
        assert_eq!(refusal(&home, &project, Act::Group { issues, name: "x".into() }), foreign);
        assert_eq!(task(&ids[2]).status, Status::Open);
        assert!(task(&ids[2]).labels.is_empty());
        perform(&home, &project, Act::Defer { issues: two.clone() }).expect("отложить");
        assert!(two.iter().all(|id| task(id).status == Status::Deferred));
    }

    #[test]
    fn chosen_tasks_merge_into_the_first_one_as_the_command_does() {
        let (home, project, board) = stand("merge");
        let ids = own(&home, &project, &board, &["Сжать картинки", "Ленивая загрузка"]);
        let task = |id: &str| {
            let all = Door::of(&home, &project).expect("дверь").list().expect("задачи");
            all.into_iter().find(|t| t.id == id).expect("задача")
        };

        let said = refusal(&home, &project, Act::Merge { issues: ids[..1].to_vec() });
        assert_eq!(said, other(words::MERGE_NOTHING.to_owned()));
        perform(&home, &project, Act::Merge { issues: ids.clone() }).expect("объединить");

        assert!(task(&ids[0]).description.contains("Ленивая загрузка"));
        assert!(task(&ids[1]).closed());
    }

    #[test]
    fn start_with_these_puts_them_first_and_keeps_the_rest_of_the_order() {
        let ids = |ids: &[&str]| ids.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>();
        // Соседний тест, запуская программу, ещё миг держит только что отпущенный замок (см. `lead`): тогда порядок
        // уходит поручением, будто очередь идёт. Проверяется попытка, где этого не случилось.
        let board = (0..50).find_map(|_| {
            let (home, project, board) = stand("first");
            perform(&home, &project, Act::Order { issues: ids(&["a", "b", "c"]) }).expect("порядок");
            perform(&home, &project, Act::First { issues: ids(&["c", "d"]) }).expect("с этих");
            demands(&board).is_empty().then_some(board)
        });

        let queue = board.expect("замок так и не освободился").queue().expect("очередь").expect("есть");
        assert_eq!(queue.order, ["c", "d", "a", "b"]);
    }

    #[test]
    fn a_retry_is_told_once_and_not_to_a_question() {
        let (home, project, board) = stand("retry");
        let retry = || Act::Retry { issue: "a".into(), since: Timestamp::UNIX_EPOCH };
        assert_eq!(refusal(&home, &project, retry()), Refusal::NotAsked { issue: "a".into() });
        let mut queue = board.queue().expect("доска").expect("очередь");
        queue.parked[0].why = Why::Ended;
        board.save(&queue).expect("очередь");

        let stale = Act::Retry { issue: "a".into(), since: Timestamp::from_second(1).expect("время") };
        assert_eq!(refusal(&home, &project, stale), Refusal::Changed { issue: "a".into() });
        perform(&home, &project, retry()).expect("вернуть");

        assert_eq!(refusal(&home, &project, retry()), Refusal::AlreadyTold { issue: "a".into() });
        assert_eq!(demands(&board), [Demand::Retry { issue: "a".into() }]);
    }

    #[test]
    fn each_mode_leaves_exactly_its_own_label_and_taking_a_begun_task_is_told_to_the_queue() {
        let (home, project, board) = stand("ways");
        let ids = own(&home, &project, &board, &["Сжать картинки"]);
        let set = |mode| perform(&home, &project, Act::Mode { issues: ids.clone(), mode });
        let labels = || {
            let all = tasks(&home, &project, &board).expect("дверь").list().expect("задачи");
            all[0].labels.iter().filter(|l| !l.starts_with("complexity:")).cloned().collect::<Vec<_>>()
        };

        for (mode, label) in [
            (Way::Step, vec![rate::STEPS]),
            (Way::Stop, vec![rate::STOP]),
            (Way::Mine, vec![rate::MINE]),
            (Way::Auto, vec![rate::AUTO]),
            (Way::Rule, vec![]),
        ] {
            set(mode).expect("режим");
            assert_eq!(labels(), label, "{mode:?}");
        }

        let mut queue = Queue::new(Target::Project, Timestamp::UNIX_EPOCH);
        let since = Timestamp::UNIX_EPOCH;
        queue.jobs.push(Job {
            issue: ids[0].clone(),
            session: Some("s".into()),
            since,
            stopped: false,
            words: Words::GoOn,
        });
        board.save(&queue).expect("запись");
        let said = refusal(&home, &project, Act::Mode { issues: ids.clone(), mode: Way::Step });
        assert_eq!(said, Refusal::Coded { issue: ids[0].clone() });
        set(Way::Mine).expect("себе");
        assert_eq!(
            (labels(), demands(&board)),
            (vec![rate::MINE.to_owned()], vec![Demand::Take { issue: ids[0].clone() }])
        );
    }

    #[test]
    fn mode_and_model_are_labels_of_one_task_and_a_taken_task_keeps_its_model() {
        let (home, project, _board) = stand("labels");
        std::fs::create_dir_all(project.join(".bdvr")).expect("папка");
        // Своё хранилище узнаёт проект по папке git.
        assert!(Command::new("git").arg("init").arg("-q").arg(&project).status().expect("git").success());
        std::fs::write(project.join(".bdvr/config.json"), r#"{"tasks":{"store":"own"}}"#).expect("настройки");
        Store::create(&home.join(".config/bdvr"), &project, "shop", "Анна").expect("хранилище");
        let tasks = Door::named(bdvr::tasks::Kind::Own, &home, &project);
        let new = |title: &str| tasks.add(&Target::Project, title, "").expect("задача");
        let (one, two) = (new("Первая"), new("Вторая"));
        let labels = |id: &str| tasks.list().expect("задачи").into_iter().find(|is| is.id == id).expect(id).labels;
        let model = |issue: &str, model: &str| Act::Model {
            issue: issue.into(),
            model: Some(model.into()),
            effort: Some("low".into()),
        };

        perform(&home, &project, Act::Mode { issues: vec![one.clone()], mode: Way::Stop }).expect("режим");
        perform(&home, &project, model(&one, "opus")).expect("модель");
        perform(&home, &project, model(&one, "haiku")).expect("модель");

        let mut said = labels(&one);
        said.sort();
        assert_eq!(said, ["effort:low", "model:haiku", "stop:merge"]);
        assert_eq!(labels(&two), Vec::<String>::new());
        perform(&home, &project, Act::Mode { issues: vec![one.clone()], mode: Way::Auto }).expect("режим");
        assert!(!labels(&one).contains(&"stop:merge".to_owned()));
        assert_eq!(refusal(&home, &project, model("a", "opus")), Refusal::Started { issue: "a".into() });
        assert!(matches!(refusal(&home, &project, model(&two, "gpt")), Refusal::Other { .. }));
    }

    #[test]
    fn a_free_task_is_deferred_and_a_held_or_closed_one_is_not() {
        let (home, project, board) = stand("defer");
        std::fs::create_dir_all(project.join(".bdvr")).expect("папка");
        // Своё хранилище узнаёт проект по папке git.
        assert!(Command::new("git").arg("init").arg("-q").arg(&project).status().expect("git").success());
        std::fs::write(project.join(".bdvr/config.json"), r#"{"tasks":{"store":"own"}}"#).expect("настройки");
        Store::create(&home.join(".config/bdvr"), &project, "shop", "Анна").expect("хранилище");
        let tasks = Door::named(bdvr::tasks::Kind::Own, &home, &project);
        let new = |title: &str| tasks.add(&Target::Project, title, "").expect("задача");
        let (free, held) = (new("Свободная"), new("Ждёт лимита"));
        let mut queue = board.queue().expect("доска").expect("очередь");
        queue.parked[0].issue = held.clone();
        // Ждущую лимита очередь вернёт сама: откладывать её нечем.
        queue.parked[0].why = Why::Limit { until: Timestamp::UNIX_EPOCH };
        board.save(&queue).expect("очередь");
        let defer = |issue: &str| Act::Defer { issues: vec![issue.into()] };
        let status = |id: &str| tasks.list().expect("задачи").into_iter().find(|is| is.id == id).expect(id).status;

        perform(&home, &project, defer(&free)).expect("отложить");

        assert_eq!(status(&free), Status::Deferred);
        assert_eq!(refusal(&home, &project, defer(&held)), Refusal::Held { issue: held.clone() });
        assert_eq!(status(&held), Status::Open);
        let foreign = Refusal::ForeignTask { issue: "чужая".into() };
        assert_eq!(refusal(&home, &project, defer("чужая")), foreign);
    }

    #[test]
    fn calling_is_remembered_on_the_board_and_told_to_a_led_queue_without_unpausing_it() {
        let (home, project, board) = stand("call");
        let called = || board.note::<Option<bool>>(how::CALL).expect("запись").flatten();

        perform(&home, &project, Act::Call { accept: true, always: false }).expect("выбор при стоящей очереди");
        assert_eq!(called(), Some(true));
        assert_eq!(demands(&board), []);

        let _led = lead(&board);
        perform(&home, &project, Act::Call { accept: false, always: false }).expect("выбор на ходу");
        assert_eq!(called(), Some(false));
        assert_eq!(demands(&board), [Demand::Call { accept: false, always: false }]);
    }

    #[test]
    fn a_project_that_waits_for_a_person_refuses_to_accept_by_itself() {
        let (home, project, board) = stand("forbidden");
        std::fs::create_dir_all(project.join(".bdvr")).expect("папка");
        std::fs::write(project.join(".bdvr/config.json"), r#"{"queue":{"accept_changes":false}}"#).expect("файл");

        assert_eq!(refusal(&home, &project, Act::Call { accept: true, always: false }), Refusal::ProjectCalls);
        assert_eq!(board.note::<Option<bool>>(how::CALL).expect("запись"), None);
        perform(&home, &project, Act::Call { accept: false, always: false }).expect("звать можно всегда");
    }

    #[test]
    fn the_page_cannot_ask_for_anything_else() {
        for other in [r#"{"do":"stop"}"#, r#"{"do":"drop","issue":"a"}"#, r#"{"do":"check","issue":"a"}"#] {
            assert!(serde_json::from_str::<Act>(other).is_err(), "{other}");
        }
    }

    #[test]
    fn the_copied_line_is_the_one_of_the_terminal_screen() {
        let (home, project, _board) = stand("copy");

        let line = command(&home, &project, Some("ab12")).expect("строка");

        assert_eq!(line, tab::line(None, &project, "ab12"));
        assert_eq!(command(&home, &project, None).expect("строка"), words::at_project("bdvr resume", &project));
        assert!(command(&home, &project, Some("a; rm -rf /")).is_err());
    }

    #[test]
    fn a_held_task_lands_only_after_reading_and_only_the_code_that_was_shown() {
        let (home, project, board) = repo("land");
        let since = Timestamp::UNIX_EPOCH;
        let land = |tip: &str| Act::Land { issue: "a".into(), tip: tip.into(), since: Some(since) };
        let shown = diff::review(&home, &project, "a").expect("разница");
        let unread = Refusal::Unread { issue: "a".into() };
        let changed = Refusal::Changed { issue: "a".into() };

        assert_eq!(refusal(&home, &project, land(&shown.tip)), unread);
        assert_eq!(refusal(&home, &project, Act::Retry { issue: "a".into(), since }), unread);
        perform(&home, &project, Act::Read { key: shown.files[0].key.clone() }).expect("прочитал");
        assert_eq!(refusal(&home, &project, land("старый")), changed);
        assert_eq!(demands(&board), []);

        perform(&home, &project, land(&shown.tip)).expect("влить");
        assert_eq!(demands(&board), [Demand::Retry { issue: "a".into() }]);
        assert_eq!(refusal(&home, &project, land(&shown.tip)), Refusal::AlreadyTold { issue: "a".into() });
    }

    #[test]
    fn an_epic_lands_by_resuming_and_a_moved_branch_takes_no_consent() {
        let (home, project, board) = repo("epic");
        let tip = whole(&project, &board, &[]);
        let land = || Act::Land { issue: "shop-e".into(), tip: tip.clone(), since: None };
        perform(&home, &project, Act::Read { key: key(&home, &project) }).expect("прочитал");
        let command = words::at_project("bdvr resume", &project);
        assert_eq!(refusal(&home, &project, land()), Refusal::NotLed { command });
        let _led = lead(&board);

        let awaits = Refusal::AwaitsLand { issue: "shop-e".into() };
        assert_eq!(refusal(&home, &project, Act::Resume), awaits, "«Продолжить» не вливает мимо «Влить»");
        assert_eq!(demands(&board), []);

        perform(&home, &project, land()).expect("влить");
        assert!(matches!(demands(&board)[..], [Demand::Resume { .. }]));
        assert_eq!(refusal(&home, &project, land()), Refusal::AlreadyTold { issue: "shop-e".into() });

        git(&project, &["switch", "-q", "shop-e-integration"]);
        commit_file(&project, "late.txt", "после\n");
        assert_eq!(refusal(&home, &project, land()), Refusal::Changed { issue: "shop-e".into() });
    }

    #[test]
    fn resume_is_refused_only_while_the_queue_stands_on_work_that_waits_for_the_merge() {
        let (home, project, board) = repo("resume-table");
        whole(&project, &board, &[]);
        let _led = lead(&board);
        let kept = digest::landing(&board).expect("доска").expect("запись");
        let other = digest::Landing { name: "shop-x".into(), ..kept.clone() };
        let stuck = || Some(Pause::Whole { error: "нет Docker".into() });
        for (pause, landing, refused) in [
            (stuck(), Some(&kept), true),
            (stuck(), None, false),
            (stuck(), Some(&other), false),
            // «Пауза» после «Влить», пока идёт прогон: коммиты поверх согласия читают заново.
            (Some(Pause::Closed), Some(&kept), true),
            (Some(Pause::Closed), None, false),
            (Some(Pause::Closed), Some(&other), false),
            // Прогон завёл задачу: запись стёрта, а пауза — обычная.
            (Some(Pause::User), None, false),
            // Запись переживает «Вернуть с замечанием»: очередь уже занята доделкой.
            (Some(Pause::User), Some(&kept), false),
            (Some(Pause::NothingReady), Some(&kept), false),
            (None, Some(&kept), false),
        ] {
            let mut queue = board.queue().expect("доска").expect("очередь");
            queue.pause = pause.clone();
            board.save(&queue).expect("очередь");
            digest::set_landing(&board, landing).expect("запись");
            let answer = perform(&home, &project, Act::Resume);
            assert_eq!(answer.is_err(), refused, "{pause:?} {landing:?}: {answer:?}");
            // «Продолжить» — не согласие: показанное раньше покажут снова.
            let again = !refused && landing == Some(&kept);
            assert_eq!(digest::refused(&board, "shop-e").expect("доска"), again, "{pause:?} {landing:?}");
            digest::refuse(&board, None).expect("доска");
        }
    }

    #[test]
    fn a_commit_to_the_shared_branch_is_shown_and_lands_after_reading() {
        let (home, project, board) = repo("own-commit");
        let old = whole(&project, &board, &[]);
        let land = |tip: &str| Act::Land { issue: "shop-e".into(), tip: tip.into(), since: None };
        perform(&home, &project, Act::Read { key: key(&home, &project) }).expect("прочитал");
        let _led = lead(&board);
        // Так очередь стоит и после «Паузы», нажатой после «Влить».
        let mut queue = board.queue().expect("доска").expect("очередь");
        queue.pause = Some(Pause::Closed);
        board.save(&queue).expect("очередь");
        git(&project, &["switch", "-q", "shop-e-integration"]);
        commit_file(&project, "app/auth/token.rs", "check()\n");

        assert_eq!(refusal(&home, &project, land(&old)), Refusal::Changed { issue: "shop-e".into() });
        let shown = diff::review(&home, &project, "shop-e").expect("разница");
        let late = shown.files.iter().find(|f| f.path == "app/auth/token.rs").expect("коммит человека виден");
        assert_eq!(refusal(&home, &project, land(&shown.tip)), Refusal::Unread { issue: "shop-e".into() });
        perform(&home, &project, Act::Read { key: late.key.clone() }).expect("прочитал");
        perform(&home, &project, land(&shown.tip)).expect("влить");
        assert!(matches!(demands(&board)[..], [Demand::Resume { .. }]));
    }

    #[test]
    fn a_removed_shared_branch_leaves_the_merge_button_working() {
        let (home, project, board) = repo("gone");
        let tip = whole(&project, &board, &[]);
        perform(&home, &project, Act::Read { key: key(&home, &project) }).expect("прочитал");
        let _led = lead(&board);
        git(&project, &["branch", "-q", "-D", "shop-e-integration"]);

        // Что ветки нет, скажет очередь: она знает, влита ли работа.
        perform(&home, &project, Act::Land { issue: "shop-e".into(), tip, since: None }).expect("влить");
        assert!(matches!(demands(&board)[..], [Demand::Resume { .. }]));
    }

    #[test]
    fn a_remark_to_an_epic_becomes_its_task_and_the_queue_goes_on() {
        let (home, project, board) = repo("remark");
        tasks(&home, &project, &board)
            .expect("задачи")
            .create(&New { id: Id::Named("e"), title: "Оплата", issue_type: "epic", ..New::default() })
            .expect("эпик");
        let tip = whole(&project, &board, &[]);
        let send = |text: &str| Act::Return { issue: "shop-e".into(), tip: tip.clone(), text: text.into() };
        let _led = lead(&board);
        assert_eq!(refusal(&home, &project, send(" \n")), Refusal::EmptyAnswer);

        perform(&home, &project, send("Нет проверки суммы\nв корзине")).expect("вернуть");

        let all = tasks(&home, &project, &board).expect("задачи").list().expect("список");
        let made = all.iter().find(|is| is.id != "shop-e").expect("новая задача");
        assert_eq!((made.title.as_str(), made.id.starts_with("shop-e.")), ("Нет проверки суммы", true));
        assert_eq!(made.description, "Нет проверки суммы\nв корзине");
        assert!(!rate::unspecified(made), "без критериев очередь задачу не начнёт");
        assert_eq!(board.note::<bool>(&digest::repair_note(&made.id)).expect("доска"), Some(true));
        assert!(matches!(demands(&board)[..], [Demand::Resume { .. }]));
    }

    /// Строка — на чём стоит очередь, что с прогоном, о ком запись о готовом и что можно: вернуть и влить.
    #[test]
    fn work_is_sent_back_only_when_no_run_can_land_it() {
        let whole_pause = Some(Pause::Whole { error: "ждёт".into() });
        for (row, (pause, run, whose, back, merge)) in [
            (whole_pause.clone(), WholeRun::Never, Some("shop-e"), true, true),
            (whole_pause.clone(), WholeRun::Ran, Some("shop-e"), true, true),
            // Без своей записи разницу не показывали: вливать и возвращать нечего.
            (whole_pause.clone(), WholeRun::Ran, None, false, false),
            (whole_pause, WholeRun::Ran, Some("shop-x"), false, false),
            (Some(Pause::Closed), WholeRun::Goes, Some("shop-e"), false, true),
            (Some(Pause::Closed), WholeRun::Never, Some("shop-e"), true, true),
            (Some(Pause::Closed), WholeRun::Ran, Some("shop-e"), true, true),
            (Some(Pause::Closed), WholeRun::Ran, None, false, false),
            (Some(Pause::Closed), WholeRun::Ran, Some("shop-x"), false, false),
            (Some(Pause::User), WholeRun::Goes, Some("shop-e"), false, false),
            (Some(Pause::User), WholeRun::Ran, Some("shop-e"), false, false),
            (Some(Pause::User), WholeRun::Ran, None, false, false),
            (None, WholeRun::Goes, Some("shop-e"), false, false),
        ]
        .into_iter()
        .enumerate()
        {
            let (home, project, board) = repo(&format!("back-{row}"));
            let store = tasks(&home, &project, &board).expect("задачи");
            store
                .create(&New { id: Id::Named("e"), title: "Оплата", issue_type: "epic", ..New::default() })
                .expect("эпик");
            let tip = whole(&project, &board, &[]);
            perform(&home, &project, Act::Read { key: key(&home, &project) }).expect("прочитал");
            let _led = lead(&board);
            let mut queue = board.queue().expect("доска").expect("очередь");
            (queue.pause, queue.whole) = (pause.clone(), run);
            board.save(&queue).expect("очередь");
            let kept = digest::landing(&board).expect("доска").expect("запись");
            let landing = whose.map(|name| digest::Landing { name: name.into(), ..kept });
            digest::set_landing(&board, landing.as_ref()).expect("запись");

            let text = "Нет проверки суммы".to_owned();
            let answer = perform(&home, &project, Act::Return { issue: "shop-e".into(), tip: tip.clone(), text });
            assert_eq!(answer.is_ok(), back, "{pause:?} {run:?} {whose:?}: {answer:?}");
            if merge && !back {
                assert_eq!(answer, Err(Refusal::Runs { issue: "shop-e".into() }));
            }
            assert_eq!(store.list().expect("список").len(), 1 + usize::from(back), "отказ задачи не заводит");
            assert_eq!(digest::refused(&board, "shop-e").expect("доска"), back, "возвращённое покажут снова");
            for (id, _) in board.demands().expect("доска") {
                board.settle(id).expect("снято");
            }

            let answer = perform(&home, &project, Act::Land { issue: "shop-e".into(), tip, since: None });
            assert_eq!(answer.is_ok(), merge, "{pause:?} {run:?} {whose:?}: {answer:?}");
            assert!(!merge || !digest::refused(&board, "shop-e").expect("доска"), "«Влить» и есть согласие");
        }
    }

    fn key(home: &Path, project: &Path) -> String {
        diff::review(home, project, "shop-e").expect("разница").files[0].key.clone()
    }

    #[test]
    fn not_stopping_here_again_changes_the_rule_and_names_the_files_it_touched() {
        let (home, project, board) = repo("never");
        assert_eq!(never_here(&home, &project, "shop-e"), Err(Refusal::Changed { issue: "shop-e".into() }));
        whole(&project, &board, &[]);
        std::fs::create_dir_all(project.join(".bdvr")).expect("папка");
        let file = project.join(".bdvr/config.json");
        std::fs::write(&file, r#"{"git":{"land":"ask"}}"#).expect("файл проекта");

        let dropped = never_here(&home, &project, "shop-e").expect("правило");

        assert_eq!(dropped, Dropped::Land { project: true, person: false });
        assert!(!std::fs::read_to_string(&file).expect("файл").contains("ask"));
    }
}
