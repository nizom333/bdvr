//! Ведение очереди: `run`, `resume` и поручения идущей очереди; мир для `engine`.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::os::unix::process::CommandExt;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::process::{self, Child, ExitCode, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, LazyLock, Mutex, PoisonError, TryLockError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::app::{
    GIT, LIMITS, LOG, WAITS, deferred_epic, find, handed_in, later_note, measure, needs, plain, put_off, queue_claude,
    retro_up, sealed_note, secured, show_queue, untested_note,
};
use crate::{Asked, Budget, TargetArgs};
use anyhow::{Context, Result, anyhow, bail, ensure};
use bdvr::accept::Prints;
use bdvr::arch;
use bdvr::board::{Board, Delay, Demand, Flaky, Sum, Total};
use bdvr::brief;
use bdvr::claude::{self, Agent, Claude, Question, Reply};
use bdvr::clean::{self, Clean, Kind};
use bdvr::config::{self, Personal, Stamp};
use bdvr::decided::{self, Case, Decided};
use bdvr::digest;
use bdvr::driver::{self, End, Memory, Options, Outcome, Parted, World};
use bdvr::ending::{self, Ending, Whole};
use bdvr::engine::{Cost, Engine, Queue, Raise, Tried, WholeRun, Why, Words};
use bdvr::environ;
use bdvr::finish::{self, Finish, Flaw, Outside, Proof};
use bdvr::flaky;
use bdvr::flow::{Flow, Land};
use bdvr::forest::{Forest, Hold, Target};
use bdvr::gate::Gate;
use bdvr::handoff;
use bdvr::hours::{self, Habits, WOKEN};
use bdvr::how::{self, How, LOADED, PERSON};
use bdvr::journal::{Journal, Pulse, Spend};
use bdvr::kinds::{self, Before, Rules, Touched};
use bdvr::lesson::{self, Lesson};
use bdvr::machine::Strain;
use bdvr::merge;
use bdvr::model::{HUMAN_LABEL, Issue, Status};
use bdvr::notify;
use bdvr::pace::Limits;
use bdvr::places;
use bdvr::plan::{self, Plan};
use bdvr::proc;
use bdvr::rate::{self, Level, Picks, Rated};
use bdvr::remote;
use bdvr::report::{self, Report};
use bdvr::retro;
use bdvr::revert::{self, Span};
use bdvr::review::{self, Blind, Finding, Look, Place, Seen};
use bdvr::sessions;
use bdvr::settings::{self, Layer, Value};
use bdvr::setup;
use bdvr::shelf;
use bdvr::spans::{self, Mark, Phase, Sleep, Stage};
use bdvr::split;
use bdvr::stale;
use bdvr::study;
use bdvr::tasks::Door;
use bdvr::tidy;
use bdvr::words::{self, dollars};
use bdvr::work::{self, Range, Work};
use bdvr::{accept, dock};
use bdvr::{bd, group, light, machine, rules, stop, summary};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, ZonedDateTime};

/// Сколько раз по 0,1 с ждать, что ушедшая в фон очередь не упала на первом чтении.
pub(crate) const DETACH_WAIT: u32 = 300;

/// Код выхода `bdvr wait`, у которого вышел срок, а очередь идёт.
pub(crate) const STILL_GOING: u8 = 4;

/// Как часто `bdvr wait` смотрит на доску. Дважды подряд одно и то же — значит, не минутное: между
/// `run --detach` и её фоновым `resume` замок ничей.
pub(crate) const WAIT_EVERY: Duration = Duration::from_secs(2);

/// Код выхода прерванной очереди: как у оболочки после Ctrl+C.
pub(crate) const INTERRUPTED: u8 = 130;

/// Запись доски: что очередь сама влила в общую ветку.
pub(crate) fn forwarded_note(into: &str) -> String {
    format!("forwarded {into}")
}

/// Записывает, что очередь влила это в общую ветку: по этому задачу откатывают и узнают, новая ли это работа. Отдаёт, что
/// записать не вышло.
fn record_landing(board: &Board, into: &str, issue: Option<&str>, range: Range) -> Vec<String> {
    let mut left = Vec::new();
    let key = forwarded_note(into);
    let mut ranges: Vec<Range> = board.note(&key).ok().flatten().unwrap_or_default();
    ranges.push(range.clone());
    // Не записалось — очередь лишний раз спросит о хуках из этого слияния.
    if let Err(e) = board.put(&key, &ranges) {
        left.push(format!("влитое не записано: {e:#}"));
    }
    // Последней: по ней `unrecorded` видит, что записано всё.
    if let Some(issue) = issue {
        let key = revert::note(issue);
        let spans = board.note::<Vec<Span>>(&key).map(Option::unwrap_or_default);
        let saved = spans.and_then(|mut spans| {
            spans.push(Span { from: range.0, to: range.1, undone: None });
            board.put(&key, &spans)
        });
        if let Err(e) = saved {
            left.push(format!("границы её работы не записаны, bdvr revert её не откатит: {e:#}"));
        }
    }
    left
}

/// Слияние с концом `to`, которое очередь начала и не успела записать. Чужой сдвиг общей ветки своим не считается: по
/// записанному очередь решает, о каких хуках не спрашивать.
fn unrecorded(board: &Board, issue: &str, to: &str) -> Result<Option<Range>> {
    let spans: Vec<Span> = board.note(&revert::note(issue))?.unwrap_or_default();
    let going: Option<Range> = board.note(&revert::going(issue))?;
    Ok(going.filter(|(_, end)| end == to && !spans.iter().any(|span| span.to == to)))
}

/// Запись доски: сколько раз подряд целое не прошло прогон или не слилось.
pub(crate) fn whole_note(epic: &str) -> String {
    format!("whole {epic}")
}

/// Запись доски: на чём остановилось деление этой задачи очередью. Она же — почему второй раз не делят.
fn split_note(issue: &str) -> String {
    format!("split {issue}")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum Cut {
    Going,
    /// Не вышло, собираем обратно: доделывать такое деление уже нельзя, его части закрыты.
    Undoing,
    Over,
}

/// Сколько ждать при остановке очереди: проверку задачи (до 20 мин) и уборку полного прогона.
pub(crate) const HALT_WAIT: Duration = Duration::from_secs(30 * 60);

/// Сколько раз ещё пробовать закрыть задачу.
pub(crate) const CLOSE_TRIES: u32 = 5;

/// Сколько раз по 200 мс ждать, пока очередь остановится.
pub(crate) const STOP_TRIES: u32 = 150;

/// Сколько файлов рискованной задачи назвать человеку: длинный список никто не прочтёт.
pub(crate) const RISKY_FILES: usize = 5;

impl Asked {
    /// Названное флагами — старший источник настроек.
    pub(crate) fn layer(&self, budget: Budget) -> Layer {
        let flag = |v: Option<bool>| v.map_or(Value::Unset, Value::Bool);
        let int = |v: Option<u32>| v.map_or(Value::Unset, Value::Int);
        let text = |v: &Option<String>| v.clone().map_or(Value::Unset, |t| Value::Text(t.into()));
        Layer::flags([
            ("queue.parallel", int(self.parallel.map(u32::from))),
            ("queue.ask", flag(self.ask)),
            ("queue.accept_changes", flag(self.accept_changes)),
            ("queue.cap", int(self.cap)),
            ("queue.cap_tokens", int(self.cap_tokens)),
            ("queue.budget", int(budget.budget)),
            ("queue.day_budget", int(budget.day_budget)),
            ("queue.pace", flag(self.pace)),
            ("queue.week_limit", int(self.week_limit)),
            ("queue.prompt", text(&self.prompt)),
            ("queue.effort", text(&self.effort)),
            ("queue.base", text(&self.base)),
            ("queue.min_free", int(self.min_free)),
            ("queue.fresh_above", int(self.fresh_above)),
            ("queue.quiet", flag(self.quiet)),
            ("queue.account", text(&self.account)),
        ])
    }

    /// Как вести новую очередь и какие у неё пределы расходов. Второе — действующие настройки по
    /// строке на ключ, для `--dry-run`.
    pub(crate) fn settle(
        self,
        home: &Path,
        project: &Path,
        budget: Budget,
    ) -> Result<(How, Budget, Vec<String>, Stamp)> {
        let (files, skipped, read) = config::applied(home, project);
        skipped.iter().for_each(|why| eprintln!("bdvr: {why}"));
        let layers: Vec<Layer> = std::iter::once(self.layer(budget)).chain(files).collect();
        let shown = settings::TABLE.iter().map(|entry| {
            let (value, origin) = settings::resolve(entry, &layers);
            words::setting(entry, &value, origin)
        });
        let shown = shown.collect();
        let limit = |key| settings::find(key).ok().and_then(|e| settings::resolve(e, &layers).0.int());
        let budget = Budget { budget: limit("queue.budget"), day_budget: limit("queue.day_budget") };
        // Названный явно сильнее переменной окружения; не назван — она, без неё основной.
        let named = settings::find("queue.account").ok().map(|e| settings::resolve(e, &layers).0);
        let account = match named.as_ref().and_then(Value::text) {
            Some(name) => settings::account(&layers, home, name).map_err(|why| anyhow!(why))?.dir,
            None => claude::account_from_env(home).unwrap_or_else(|| home.join(".claude")),
        };
        let mut layers = layers.into_iter();
        let flags = layers.next().unwrap_or_else(|| Layer::flags([]));
        let mut how = How::new(flags, layers.collect());
        (how.model, how.advisor, how.branch) = (self.model, self.advisor, self.branch);
        (how.no_review, how.no_branch) = (self.no_review, self.no_branch);
        how.account = Some(account);
        how.open = Work::at(project).place()?;
        Ok((how, budget, shown, read))
    }
}

/// Сколько `resume` ждёт, пока идущая очередь прочтёт поручение: читает она их на каждом шаге, а шаг
/// бывает долгим — оценка задач или слияние.
const HEARD_WAIT: Duration = Duration::from_secs(3);

/// Прочла ли очередь поручения. `false` — она как раз заканчивала, и прочесть их уже некому.
fn heard(board: &Board) -> Result<bool> {
    let since = Instant::now();
    while board.running() {
        if since.elapsed() >= HEARD_WAIT || board.demands()?.is_empty() {
            return Ok(true);
        }
        thread::sleep(Duration::from_millis(50));
    }
    Ok(board.demands()?.is_empty())
}

/// Передаёт поручение очереди; если её никто не ведёт — она прочтёт его, когда продолжится.
pub(crate) fn pass(board: &Board, demand: &Demand) -> Result<()> {
    let engine = Engine::new(board.queue()?.context("очереди нет")?);
    match demand {
        Demand::Answer { issue, .. } => {
            let last = matches!(engine.queue().parked(issue).map(|p| &p.why), Some(Why::Plan { left: 0, .. }));
            ensure!(!last, "{}", words::no_more_plans(issue));
            ensure!(engine.takes_answer(issue), "{issue} ни о чём не спрашивает: ответ не передан")
        }
        Demand::Give { issue } => ensure!(engine.gives(issue), "{issue}: {}", words::NOT_YOURS),
        Demand::Retry { issue } => {
            ensure!(engine.takes_retry(issue), "{issue} не отложена или ждёт ответа: вернуть нечего")
        }
        Demand::Check { issue } => {
            ensure!(engine.takes_recheck(issue), "{issue} не ждёт ни ответа, ни решения: проверять нечего")
        }
        Demand::Stronger { issue } => {
            ensure!(engine.takes_raise(issue), "{issue} не стоит на непройденной проверке: отдавать нечего")
        }
        _ => {}
    }
    board.demand(demand)?;
    println!(
        "{}",
        if board.running() {
            "передано очереди"
        } else {
            "записано; очередь стоит: bdvr resume"
        }
    );
    Ok(())
}

/// `how::revise` с нынешними файлами настроек; изменения печатаются.
pub(crate) fn revise(
    board: &Board,
    home: &Path,
    project: &Path,
    parallel: Option<u8>,
) -> Result<Option<(How, Vec<String>)>> {
    let (revised, skipped) = how::reload(board, home, project, parallel)?;
    skipped.iter().for_each(|why| eprintln!("bdvr: {why}"));
    revised.iter().flat_map(|(_, said)| said).for_each(|line| println!("{line}"));
    Ok(revised)
}

/// `resume` идущей очереди: настройки и пределы — поручением ей.
pub(crate) fn pass_resume(
    board: &Board,
    home: &Path,
    project: &Path,
    parallel: Option<u8>,
    limits: Budget,
) -> Result<()> {
    let how = revise(board, home, project, parallel)?.map(|(how, _)| how);
    let Budget { budget, day_budget } = limits;
    if let Some(how) = &how {
        how::send_rules(board, how)?;
    }
    let week_limit = how.as_ref().map(|h| h.week_limit);
    let patience = how.as_ref().map(|h| h.patience);
    let hours = how.as_ref().map(|h| h.hours);
    let accept = how.as_ref().is_some_and(How::accepts);
    let (parallel, ask) = (how.as_ref().map(|h| h.parallel).or(parallel), how.map(|h| h.ask));
    board.demand(&Demand::Resume { parallel, ask, week_limit, patience, hours, budget, day_budget, accept })
}

pub(crate) fn in_background(project: &Path, board: &Board) -> Result<ExitCode> {
    if let Some((code, said)) = start_in_background(project, board)? {
        println!("{said}");
        return Ok(ExitCode::from(code));
    }
    println!("очередь идёт в фоне. Смотреть: bdvr, остановить: bdvr pause");
    Ok(ExitCode::SUCCESS)
}

/// Запускает `bdvr resume` отдельно от терминала и ждёт, пока он возьмёт очередь. Если он
/// сразу закончил, отдаёт его код и последние слова.
pub(crate) fn start_in_background(project: &Path, board: &Board) -> Result<Option<(u8, String)>> {
    let log = OpenOptions::new().create(true).append(true).open(board.log())?;
    let mut child = process::Command::new(std::env::current_exe()?)
        .arg("-C")
        .arg(project)
        .args(["resume", "--stay"])
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        // Своя группа: Ctrl+C в этом терминале очередь не тронет.
        .process_group(0)
        .spawn()
        .context("очередь не запустилась")?;
    // Замок виден и у процесса, который сейчас откажется, а первое чтение задач и сессий может
    // упасть и позже: ждём его выхода или первого слова в ленте.
    let since = Timestamp::now();
    let spoke = || board.events(None, 1).is_ok_and(|e| e.iter().any(|e| e.at >= since));
    for n in 0..DETACH_WAIT {
        if n >= 20 && spoke() {
            break;
        }
        thread::sleep(Duration::from_millis(100));
        if let Some(end) = child.try_wait()? {
            let said = fs::read_to_string(board.log()).unwrap_or_default();
            let code = end.code().and_then(|c| u8::try_from(c).ok()).unwrap_or(1);
            return Ok(Some((code, said.lines().last().unwrap_or("очередь ничего не сказала").to_owned())));
        }
    }
    Ok(None)
}

/// Чем кончилось ведение: код выхода и записана ли на доску следующая очередь («сама»).
pub(crate) struct Ended {
    code: ExitCode,
    again: bool,
}

pub(crate) fn drive(mut engine: Engine, mut world: Real, how: &How, stay: bool) -> Result<Ended> {
    // Очередь могла стоять дни: за это время сменились стенд и зависимости.
    world.board.forget_proofs()?;
    // Ветки `develop` в проекте может и не быть: окно узнаёт это отсюда, а не гадает по настройкам.
    world.board.set_base(world.work.as_ref().and_then(|w| w.base.as_deref()))?;
    world.save(engine.queue())?;
    if let Err(e) = world.close_landed(engine.queue()) {
        world.say(None, &format!("влитые, но не закрытые задачи не проверены: {e:#}"));
    }
    match world.sweep(None) {
        Ok((gone, moved)) => {
            if gone > 0 {
                world.say(None, &words::removed(gone));
            }
            if moved > 0 {
                world.say(None, &words::shelved(moved, &world.board.journals()));
            }
        }
        Err(e) => world.say(None, &format!("законченные сессии не убраны из списка Claude: {e:#}")),
    }
    // Первый сигнал — доделать начатую проверку и выйти, второй — выйти сразу. У закрытого терминала
    // второй — не просьба: zsh шлёт свой следом за системным, в ту же миллисекунду [проба 24.12.2026].
    for signal in [SIGINT, SIGTERM] {
        signal_hook::flag::register_conditional_shutdown(signal, INTERRUPTED.into(), Arc::clone(&world.signal))?;
    }
    for signal in [SIGINT, SIGTERM, SIGHUP] {
        signal_hook::flag::register(signal, Arc::clone(&world.signal))?;
    }
    let opt = Options {
        parallel: how.parallel.into(),
        ahead: how.ahead,
        ask: how.ask,
        hours: how.hours,
        alone: how.no_branch,
        pace: how.pace,
        week_limit: how.week_limit,
        cap: Cost { micros: u64::from(how.cap) * 1_000_000, tokens: u64::from(how.cap_tokens) * 1_000_000 },
        cap_bug_tokens: u64::from(how.cap_tokens_bug) * 1_000_000,
        min_free: u64::from(how.min_free) * 1_000_000_000,
        fresh_above: how.fresh_above.map(|thousands| u64::from(thousands) * 1000),
        patience: how.patience,
        stay,
    };
    let outcome = match driver::run(&mut engine, &mut world, opt) {
        Ok(o) => o,
        Err(e) => {
            // Из фона об этом узнают только с доски.
            world.say(None, &format!("очередь упала: {e:#}"));
            // Проверка, оборванная между слиянием и закрытием, стоила бы ещё одной сессии.
            land(&mut engine, &mut world);
            return Err(e);
        }
    };
    show_queue(engine.queue(), true, &HashMap::new(), &HashMap::new());
    let mut again = false;
    let code = match outcome {
        Outcome::Finished => {
            world.say(None, words::ALL_DONE);
            let halted = forget_queue(&world.board, engine.queue())?;
            // Пауза обещает не брать новых задач, и следующая очередь — тоже они.
            if !halted && engine.queue().pause.is_none() {
                match follow(&mut world, engine.queue()) {
                    Ok(next) => again = next,
                    // Сделанное сделано: из-за следующей очереди эта не падает.
                    Err(e) => world.say(None, &words::next_not_begun(&format!("{e:#}"))),
                }
            }
            ExitCode::SUCCESS
        }
        Outcome::Stopped => {
            land(&mut engine, &mut world);
            forget_queue(&world.board, engine.queue())?;
            ExitCode::SUCCESS
        }
        Outcome::Paused => {
            land(&mut engine, &mut world);
            if stay && world.board.replaced() {
                world.say(None, words::LEFT_FOR_NEW);
            }
            ExitCode::from(WAITS)
        }
        Outcome::Interrupted => {
            land(&mut engine, &mut world);
            let project = &world.claude.project;
            let why = if clean::vanished(project) { words::vanished(project) } else { words::INTERRUPTED.into() };
            world.say(None, &why);
            ExitCode::from(INTERRUPTED)
        }
    };
    Ok(Ended { code, again })
}

/// Записывает на доску очередь следующего эпика или группы, если выключатель «сама» включён: с теми же
/// настройками и пределами, что у законченной. `false` — брать нечего или не просили.
fn follow(world: &mut Real, done: &Queue) -> Result<bool> {
    // Очередь, что не сделала ни одной задачи, следующую не начинает: иначе эпики, где всё за
    // человеком, сменяли бы друг друга без конца.
    let chain = world.board.chain()? && !done.done.is_empty();
    let plan = world.board.plan()?;
    if plan.is_none() && !chain {
        return Ok(false);
    }
    let forest = Forest::new(world.tasks.list()?);
    let dropped = world.board.dropped()?;
    // Назначенное человеком берут раньше, чем следующее по выключателю «сама», и без него.
    let plan = plan.filter(|p| forest.set(&p.target).is_some_and(|set| !set.all_closed()));
    let next = match &plan {
        Some(plan) => Some(plan.target.clone()),
        None if chain => forest.upcoming(Some(&done.target), &dropped).into_iter().next().map(|(target, ..)| target),
        None => None,
    };
    let Some(target) = next else { return Ok(false) };
    let mut how: How = world.board.note(how::KEY)?.context(words::HOW_FORGOTTEN)?;
    // Общую ветку, названную флагом, уже влили: у следующей она своя.
    how.branch = None;
    if let Some(plan) = &plan {
        how.parallel = plan.parallel;
        (how.called, how.accept_changes, how.always) = (Some(plan.accept), plan.accept, plan.always);
        world.board.put(how::CALL, &Some(plan.accept))?;
        world.board.put(how::ALWAYS, &plan.always)?;
    }
    world.board.put(how::KEY, &how)?;
    let said = words::chain_next(&target);
    let inside = forest.ids(&target);
    let mut queue = Queue::new(target, Timestamp::now());
    (queue.always, queue.rules, queue.kept) = (how.always, how.rules.clone(), how.project_rules.clone());
    queue.alone = plan.as_ref().is_some_and(|plan| plan.alone);
    queue.inherit(world.board.raised()?, world.board.unreviewed()?, &forest);
    queue.dropped = dropped.intersection(&inside).cloned().collect();
    queue.budget = done.budget;
    queue.day_budget = done.day_budget;
    queue.begin = plan.as_ref().and_then(|p| p.at);
    world.board.save(&queue)?;
    world.board.set_plan(None)?;
    world.board.take_dropped(&inside)?;
    world.say(None, &said);
    if let Some(at) = queue.begin.filter(|at| *at > Timestamp::now()) {
        world.say(None, &words::begins(at));
    }
    Ok(true)
}

/// Конец ведения без конца очереди: доводит начатые проверки и записывает влитое сделанным, иначе
/// `stop` забыл бы очередь без этих задач в итоге.
fn land(engine: &mut Engine, world: &mut Real) {
    for (issue, result) in world.wind_down() {
        engine.checked(&issue, result);
    }
    world.beat();
    // Следующего взгляда, чтобы позвать, уже не будет, а о чём звали раньше, помнит только очередь.
    let calls: Vec<String> = world.calls().into_iter().filter(|why| engine.call(why.clone())).collect();
    if !calls.is_empty() {
        let saved = world.save(engine.queue());
        if let Err(e) = calls.iter().map(|why| world.call(None, why)).fold(saved, Result::and) {
            world.say(None, &words::not_called(&format!("{e:#}")));
        }
    }
    let landed = engine.settle();
    if landed.is_empty() {
        return;
    }
    let agents = world.agents().unwrap_or_else(|e| {
        world.say(None, &format!("сессии влитых задач не остановлены: {e:#}"));
        Vec::new()
    });
    // До записи очереди: оборванная здесь оставит задачу в `jobs`, и `resume` доведёт её сам.
    for (issue, session) in &landed {
        let Some(session) = session else { continue };
        let state = agents.iter().find(|a| a.id == *session).map(Agent::state);
        if driver::over(state, || driver::handed(world.pulse(session)))
            && let Err(e) = world.retire(session)
        {
            world.say(Some(issue), &format!("{e:#}"));
        }
    }
    if let Err(e) = world.save(engine.queue()) {
        world.say(None, &format!("{e:#}"));
    }
    for (issue, session) in landed {
        let finished = world.finished(&issue, session.as_deref());
        if let Err(e) = finished.and(driver::start_over(engine, world, &issue)) {
            world.say(Some(&issue), &format!("{e:#}"));
        }
    }
}

/// Перед первой сессией. Без своего скилла сессия начнётся, потратит деньги и ничего не сделает,
/// поэтому его нет вовсе — ошибка. Общая копия Claude Code важнее проектной [code.claude.com/docs/en/skills,
/// 23.12.2026]. Она на месте проектной или скилл отличается от вшитого — строка для ленты: очередь идёт
/// дальше, потому что человек мог сделать это нарочно. Чужую команду не проверяем:
/// она может быть встроенной в Claude Code.
pub(crate) fn skill_check(world: &Real) -> Result<Option<String>> {
    let Some(name) = light::own_skill(&world.prompt) else { return Ok(None) };
    let account = world.claude.account_dir();
    if light::has_command(&account, name) {
        return Ok(Some(words::skill_shared(name, &account)));
    }
    let file = setup::skill_file(name);
    let (now, branch) = match &world.work {
        Some(work) => {
            let mut from = work.source()?;
            // Пробный запуск веток не заводит: файлы он читает там, откуда основную завёл бы настоящий.
            if work.base.as_ref() == Some(&from)
                && let Some((there, _)) = remote::offers(work, &from)?
            {
                from = there;
            }
            (work.find(&from, &file)?, Some(from))
        }
        // Без веток сессия работает в самом проекте и видит незакоммиченное.
        None => (std::fs::read_to_string(world.claude.project.join(&file)).ok(), None),
    };
    let now = now.with_context(|| words::no_skill(name, branch.as_deref()))?;
    Ok(setup::skill_differs(name, &now).then(|| words::skill_drift(name)))
}

pub(crate) fn show_clashes(forest: &Forest, target: &Target) {
    let set = forest.set(target).unwrap_or_default();
    let clashes = forest.clashes(&set);
    for row in &set.0 {
        if let Some(hold) = clashes.get(&row.id) {
            println!("⊘ {}  — {}", row.id, words::hold(hold));
        }
    }
}

/// Открытые задачи цели, в которых критериев больше, чем на одну сессию.
pub(crate) fn oversized<'a>(forest: &'a Forest, target: &Target) -> Vec<(&'a str, usize)> {
    let rows = forest.set(target).map(|s| s.0).unwrap_or_default();
    let tasks = rows.iter().filter_map(|r| forest.get(&r.id));
    tasks.filter_map(|is| Some((is.id.as_str(), rate::oversized(is)?))).collect()
}

pub(crate) fn wait(board: &Board, timeout: Option<u32>) -> Result<ExitCode> {
    let since = Timestamp::now();
    let deadline = timeout.map(|minutes| Instant::now() + Duration::from_secs(u64::from(minutes) * 60));
    let mut seen = false;
    // Что ждало человека в прошлый раз.
    let mut before = None;
    loop {
        let Some(queue) = board.queue()? else {
            ensure!(seen, "очереди нет");
            let done = board.events(None, LOG)?.iter().any(|e| e.at >= since && e.text == words::ALL_DONE);
            ensure!(done, "очереди нет: её забыли раньше, чем она всё сделала");
            println!("{}", words::ALL_DONE);
            return Ok(ExitCode::SUCCESS);
        };
        seen = true;
        let demands: Vec<Demand> = board.demands()?.into_iter().map(|(_, d)| d).collect();
        let needs = needs(&queue, board.running(), &demands);
        let last = board.events(None, 1)?.pop().map(|e| e.text);
        let late = deadline.is_some_and(|d| Instant::now() >= d);
        let now = (needs.stands || !needs.tasks.is_empty())
            .then(|| words::waited(&needs.tasks, needs.stands, queue.pause.as_ref(), last.as_deref()));
        if let Some(said) = &now
            && (late || before == now)
        {
            println!("{}", plain(said));
            return Ok(ExitCode::from(WAITS));
        }
        if late {
            let working: Vec<&str> = queue.jobs.iter().map(|j| j.issue.as_str()).collect();
            println!("{}", plain(&words::still_going(&working, queue.done.len(), last.as_deref())));
            return Ok(ExitCode::from(STILL_GOING));
        }
        before = now;
        thread::sleep(WAIT_EVERY);
    }
}

/// Что приходит из потока проверки.
pub(crate) enum News {
    /// Проверка дошла до слияния или вернулась к проверке.
    Phase {
        issue: String,
        at: Timestamp,
        phase: Phase,
    },
    Stage {
        name: String,
        at: Timestamp,
        stage: Option<Stage>,
    },
    Said {
        issue: Option<String>,
        text: String,
    },
    /// Из-за чего позвать человека, хотя очередь идёт дальше.
    Call(String),
    /// Во что обошлось ревью.
    Reviewed {
        name: String,
        spend: Spend,
    },
    /// Кончилась проверка того, что человек сохранил.
    Tried {
        issue: String,
        result: Tried,
    },
    /// План задачи составлен или не вышел.
    Planned {
        issue: String,
        spend: Spend,
        result: Result<Vec<String>, String>,
    },
    Done {
        issue: String,
        result: Result<(), Flaw>,
    },
    /// Прогон и ревью всего сделанного закончились.
    Whole(Result<Whole>),
}

/// Прогон, ревью и слияние всего сделанного.
#[derive(Default)]
pub(crate) enum Final {
    #[default]
    Ahead,
    Goes,
    /// С вершиной общей ветки, на которой он шёл: `None` — её не прочесть, тогда верим ответу.
    Over(Box<Result<Whole>>, Option<String>),
    /// Ревью помешал лимит или сбой: начать снова в это время.
    Later(Timestamp),
}

impl Final {
    /// Нужен ли новый прогон, сейчас или в свой срок; `tip` — нынешняя вершина общей ветки.
    fn repeats(&self, tip: impl FnOnce() -> Option<String>) -> bool {
        match self {
            Self::Ahead | Self::Later(_) => true,
            Self::Goes => false,
            Self::Over(whole, _) if matches!(**whole, Ok(Whole::Moved)) => true,
            Self::Over(_, seen) => seen.is_some() && tip() != *seen,
        }
    }
}

/// Срок по часам; в отладочной сборке, которую гоняют тесты, — вчетверо короче. Меньше нельзя: под
/// нагрузкой поддельная сессия не успела бы отметить конец хода.
pub(crate) fn brief(d: SignedDuration) -> SignedDuration {
    if cfg!(debug_assertions) { d / 4 } else { d }
}

pub(crate) fn close_task(tasks: &Door, issue: &str) -> Result<()> {
    let mut closed = tasks.close(issue);
    for _ in 0..CLOSE_TRIES {
        if closed.is_ok() {
            break;
        }
        // Базу на мгновение могла занять другая сессия.
        thread::sleep(brief(SignedDuration::from_secs(2)).unsigned_abs());
        closed = tasks.close(issue);
    }
    closed
}

/// Дописывает тем, кто ждал задачу, что она сделала и где; отдаёт, кому дописал. Повтор не
/// дублирует записку.
pub(crate) fn hand_over(tasks: &Door, board: &Board, issue: &str, report: &str) -> Result<Vec<String>> {
    let forest = Forest::new(tasks.list()?);
    let title = forest.get(issue).map(|x| x.title.clone()).unwrap_or_default();
    let Some(note) = handoff::note(issue, &title, report, &board.touched(issue)) else { return Ok(Vec::new()) };
    let mut told = Vec::new();
    for heir in handoff::heirs(&forest, issue) {
        if forest.get(heir).is_some_and(|x| x.notes.contains(&handoff::mark(issue))) {
            continue;
        }
        tasks.append_notes(heir, &note)?;
        told.push(heir.to_owned());
    }
    Ok(told)
}

/// Руки проверки, которая идёт в своём потоке.
pub(crate) struct Hands {
    pub(crate) claude: Claude,
    pub(crate) tasks: Door,
    /// Задача; у конца группы её нет.
    pub(crate) issue: Option<String>,
    /// Имя задачи, эпика или группы — для записей о расходе и прошедших проверках.
    pub(crate) name: String,
    pub(crate) news: Sender<News>,
    /// Своя связь с доской: записи о прошедших проверках нужны прямо посреди проверки.
    pub(crate) board: Arc<Mutex<Board>>,
    /// В чьих пределах прошедшую проверку не повторяют.
    pub(crate) epic: String,
    /// Общая ветка; пусто — её нет.
    pub(crate) into: String,
    /// Влить велел сам человек: сдал свою работу или принял чужую как есть.
    pub(crate) told: bool,
}

impl Hands {
    /// Заводит отложенную задачу о проверке, которая мигнула в третий раз. Доска всё это время
    /// занята: иначе две проверки, упавшие разом, завели бы по задаче.
    pub(crate) fn unstable(&self, board: &Board) -> Result<()> {
        let all = board.flaky()?;
        if flaky::repeated(&all, |_| None).is_none() {
            return Ok(());
        }
        let forest = Forest::new(self.tasks.list()?);
        // После закрытой задачи счёт начинается заново.
        let since = |key: &str| {
            let id = board.note::<String>(&flaky::note(key)).ok().flatten()?;
            // Удалённую человек, значит, заводить не хотел.
            let closed = forest.get(&id).filter(|is| is.closed()).and_then(|is| is.closed_at);
            Some(closed.unwrap_or(Timestamp::MAX))
        };
        let Some(repeat) = flaky::repeated(&all, since) else { return Ok(()) };
        let (title, text) = words::unstable_task(&repeat);
        let id = self.tasks.found(self.issue.as_deref(), &title, &text)?;
        board.put(&flaky::note(&repeat.key), &id)?;
        self.say(&format!("проверка мигнула уже раз: {}. Отложена в {id}: {title}", repeat.seen.len()));
        Ok(())
    }
}

impl Hands {
    fn entered(&self, phase: Phase) {
        if let Some(issue) = self.issue.clone() {
            let _ = self.news.send(News::Phase { issue, at: Timestamp::now(), phase });
        }
    }
}

impl Outside for Hands {
    fn say(&self, text: &str) {
        // Очередь уже закрылась — сказать некому.
        let _ = self.news.send(News::Said { issue: self.issue.clone(), text: text.to_owned() });
    }

    fn call(&self, why: &str) {
        let _ = self.news.send(News::Call(why.to_owned()));
    }

    fn merging(&self, on: bool) {
        self.entered(if on { Phase::Merge } else { Phase::Checks });
    }

    fn accepting(&self) {
        self.entered(Phase::Accept);
    }

    fn stage(&self, stage: Option<Stage>) {
        let _ = self.news.send(News::Stage { name: self.name.clone(), at: Timestamp::now(), stage });
    }

    fn close(&self, issue: &str) -> Result<()> {
        close_task(&self.tasks, issue)
    }

    fn stops(&self, issue: &str, before: Before, touched: &dyn Fn() -> Result<Touched>) -> Result<bool> {
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        let how = board.note::<How>(how::KEY)?.unwrap_or_default();
        let Some(mut is) = self.tasks.list()?.into_iter().find(|is| is.id == issue) else { return Ok(false) };
        // Метку агент мог снять: вид задачи не мягче того, с каким её запускали.
        if board.note::<String>(&rate::risk_note(issue))?.is_some_and(|risk| risk != "low") {
            is.labels.push(rate::RISK.into());
        }
        let begun = board.note::<Option<Level>>(&rate::level_note(issue))?.flatten();
        let away = how.habits.present.closed_until(Timestamp::now(), &TimeZone::system()).is_some();
        let alone = away && board.queue()?.is_some_and(|q| q.alone);
        // Снимая остановку, надо знать изменения и без правил: иначе миграция из diff прошла бы мимо человека.
        let touched = if how.rules.idle() && !alone { Touched::default() } else { touched()? };
        let (always, rules) = if alone {
            kinds::unattended(&is, how.always, &how.rules, &how.project_rules, begun, &touched)
        } else {
            (how.always, &how.rules)
        };
        Ok(kinds::before(before, &is, always, rules, begun, &touched))
    }

    fn neighbours(&self, issue: &str) -> Result<Vec<String>> {
        Ok(self.tasks.list()?.into_iter().map(|is| is.id).filter(|id| id != issue).collect())
    }

    fn undock(&self, copy: &Path) -> Result<Vec<String>> {
        dock::clean(copy, &self.claude.project)
    }

    fn review(&self, look: &Look) -> Result<Seen, Blind> {
        // Из переписки нужны решения: остальное в комментариях — рассказ автора о своей работе.
        let said = |is: &Issue| {
            let all = self.tasks.comments(&is.id).unwrap_or_default();
            all.into_iter().filter(|c| bd::decides(c)).collect()
        };
        // Время до наносекунды заранее не угадать, а больше от этого слова ничего не нужно.
        let mark = format!("{:x}", Timestamp::now().as_nanosecond());
        let board = || self.board.lock().unwrap_or_else(PoisonError::into_inner);
        let tight = review::tight(&self.name);
        // Прошлому ревью этой работы предела не хватило, а человек вернул очередь: это согласие на полный.
        let limit = match board().note::<bool>(&tight) {
            Ok(Some(true)) => look.rules.budget,
            _ => review::budget(&look.diff, look.rules),
        };
        let question = Question {
            prompt: review::prompt(look, said, &mark),
            schema: review::SCHEMA,
            model: &look.rules.model,
            effort: if look.fixes.is_some() { &look.rules.fixes_effort } else { &look.rules.effort },
            stranger: Some((look.copy, &limit.to_string())),
        };
        // Без ответа неизвестно, сколько потрачено: сам по себе такой запрос не повторяется.
        let lost = |e: anyhow::Error| Blind::Lost(format!("{e:#}"));
        let Reply { answer, spend, lasting } = self.claude.ask(&question).map_err(lost)?;
        let cost = dollars(spend.micros);
        let _ = self.news.send(News::Reviewed { name: self.name.clone(), spend });
        match answer {
            Ok(answer) => {
                let found = review::parse(answer).map_err(lost)?;
                let board = board();
                let _ = board.put(&tight, &false);
                if let Err(e) = tidy::remember(&board, &self.name, &found.findings, Timestamp::now()) {
                    self.say(&format!("находки ревью не записаны для уборки: {e:#}"));
                }
                Ok(Seen { found, cost })
            }
            // Лимит и сбой проходят сами, а потраченное впустую повторять без человека нельзя.
            Err(error) if !lasting && cost == 0.0 || error.contains("resets ") => Err(Blind::Later(error)),
            Err(_) if limit < look.rules.budget && cost >= f64::from(limit) * 0.9 => {
                let saved = board().put(&tight, &true);
                Err(Blind::Lost(words::review_tight(limit, saved.ok().map(|()| look.rules.budget))))
            }
            Err(error) => Err(Blind::Lost(error)),
        }
    }

    fn found(&self, f: &Finding) -> Result<String> {
        let text = words::old_defect(f);
        self.tasks.found(self.issue.as_deref(), &words::title(&f.what), &text)
    }

    fn put_off(&self, f: &Finding, mark: &str) -> Result<String> {
        let text = words::minor_defect(f, mark);
        self.tasks.found_once(self.issue.as_deref(), &words::title(&f.what), &text, mark)
    }

    // Не прочиталось или не записалось — проверка просто запустится ещё раз.
    fn proven(&self, proof: &Proof) -> Option<String> {
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        board.proven(&self.epic, proof).ok().flatten()
    }

    fn prove(&self, proof: &Proof, passed: bool) {
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = board.prove(&self.epic, proof, &self.name, passed);
    }

    fn fit(&self, commit: &str) {
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        if let Err(e) = board.fit(commit) {
            self.say(&words::fit_unsaved(&format!("{e:#}")));
        }
    }

    fn flaky(&self, tail: &str) {
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        let one = Flaky { at: Timestamp::now(), issue: self.name.clone(), tail: tail.to_owned() };
        let line = flaky::failures(tail).into_iter().next().unwrap_or_default();
        let case = Case::Repeated { fell: one.at, line };
        if let Err(e) = board.add_flaky(&one).and_then(|()| self.unstable(&board)) {
            self.say(&format!("нестабильная проверка не записана: {e:#}"));
        }
        self.keep(&board, case);
    }

    fn decided(&self, case: Case) {
        if self.told && matches!(case, Case::Merged { .. }) {
            return;
        }
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        self.keep(&board, case);
    }

    fn flakes(&self) -> Vec<Flaky> {
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        board.flaky().unwrap_or_default()
    }

    fn reseal(&self, prints: &Prints) {
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        // Не записалось — очередь спросит о тех же проверках ещё раз.
        if let Err(e) = board.put(&sealed_note(&self.name), &Some(prints)) {
            self.say(&format!("отпечатки проверок не записаны: {e:#}"));
        }
    }

    fn postponed(&self, issue: &str, prints: &Prints) -> Result<()> {
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        board.put(&later_note(issue), &Some(prints))
    }

    fn reseal_git(&self, prints: &Prints) {
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        if let Err(e) = board.put(GIT, prints) {
            self.say(&format!("отпечатки .git не записаны: {e:#}"));
        }
    }

    fn reseal_person(&self, stamp: &Stamp) {
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        if let Err(e) = board.put(PERSON, stamp) {
            self.say(&format!("согласие на личный файл настроек не записано: {e:#}"));
        }
    }

    fn heeded_person(&self, loaded: &Stamp) {
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        // Новый `resume` мог тем временем прочесть другое: то остаётся.
        let forget = || -> Result<()> {
            let mut all: Vec<Stamp> = board.note(LOADED)?.unwrap_or_default();
            all.retain(|one| one != loaded);
            board.put(LOADED, &all)
        };
        if let Err(e) = forget() {
            self.say(&format!("согласие на личный файл настроек не записано: {e:#}"));
        }
    }

    fn forwarded(&self, range: Range) {
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        record_landing(&board, &self.into, self.issue.as_deref(), range).iter().for_each(|text| self.say(text));
    }

    fn forwarding(&self, range: &Range) {
        let Some(issue) = &self.issue else { return };
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        // Без записи потерялись бы только границы слияния, оборванного прямо сейчас: задачу это не держит.
        if let Err(e) = board.put(&revert::going(issue), range) {
            self.say(&format!("начатое слияние не записано: {e:#}"));
        }
    }

    fn unrecorded(&self, to: &str) -> Option<Range> {
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        unrecorded(&board, self.issue.as_deref()?, to).ok().flatten()
    }

    fn landed(&self, base: &str, range: Range) {
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        let at = Timestamp::now();
        let one = digest::Landed { at, name: self.name.clone(), base: base.to_owned(), range };
        if let Err(e) = digest::landed(&board, one).and_then(|()| decided::landed(&board, &self.into, base, at)) {
            self.say(&format!("слияние не записано для сводки: {e:#}"));
        }
    }

    fn accepted(&self, lines: &[String], at: &str) -> Result<()> {
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        let key = ending::accepted_note(&self.name);
        // Открытая заново задача приносит новые строки к прежним, ещё не просмотренным.
        // Не записанное ревью не увидит: ошибка останавливает слияние.
        let mut all: Vec<(String, String)> = board.note(&key)?.unwrap_or_default();
        for line in lines {
            let record = (at.to_owned(), line.clone());
            if !all.contains(&record) {
                all.push(record);
            }
        }
        board.put(&key, &all)?;
        Ok(())
    }

    fn overlapped(&self, files: &str, at: &str) -> Result<()> {
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        let key = ending::overlap_note(&self.name);
        let mut all: Vec<(String, String)> = board.note(&key)?.unwrap_or_default();
        let record = (at.to_owned(), files.to_owned());
        if !all.contains(&record) {
            all.push(record);
            board.put(&key, &all)?;
        }
        Ok(())
    }

    fn look(&self, places: &[Place], range: Range) {
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        let one = digest::Look { at: Timestamp::now(), name: self.name.clone(), places: places.to_vec(), range };
        if let Err(e) = digest::look(&board, one) {
            self.say(&format!("что прочесть, не записано для сводки: {e:#}"));
        }
    }

    fn beyond(&self, places: &[Place], range: Range) {
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        let one = digest::Look { at: Timestamp::now(), name: self.name.clone(), places: places.to_vec(), range };
        if let Err(e) = digest::beyond(&board, one) {
            self.say(&format!("сделанное сверх задачи не записано для сводки: {e:#}"));
        }
    }

    fn ranges(&self) -> Vec<Range> {
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        board.note(&forwarded_note(&self.into)).ok().flatten().unwrap_or_default()
    }
}

impl Hands {
    fn keep(&self, board: &Board, case: Case) {
        let one = Decided { at: Timestamp::now(), issue: Some(self.name.clone()), case };
        // Без записи человек узнает об этом только из ленты: работу это не держит.
        if let Err(e) = decided::add(board, one) {
            self.say(&words::not_kept(&format!("{e:#}")));
        }
    }

    /// Настройки git, на которые согласился человек.
    fn prints(&self) -> Result<Option<Prints>> {
        self.board.lock().unwrap_or_else(PoisonError::into_inner).note(GIT)
    }

    /// Личный файл настроек. Записи нет — сверяют с пустым: есть файл, значит спросить.
    fn person(&self, path: &Path) -> Result<Personal> {
        let board = self.board.lock().unwrap_or_else(PoisonError::into_inner);
        let sealed = board.note(PERSON)?.unwrap_or_default();
        let loaded = board.note::<Vec<Stamp>>(LOADED)?.unwrap_or_default();
        Ok(Personal { path: path.to_owned(), sealed, loaded })
    }
}

/// Начало сессии задачи.
#[derive(Default)]
pub(crate) struct Opening {
    pub(crate) prompt: String,
    /// Файлы рабочей копии, названные в сообщении.
    pub(crate) attached: places::Attached,
    /// Что написать до запуска: пробный запуск этого не делает.
    texts: Vec<(PathBuf, String)>,
}

/// Ответ `/usage` и время, когда о нём спросили.
type Reading = (Timestamp, Result<Limits>);

/// Запросы лимитов в своих потоках. Очередь кончилась — они прерываются вместе с `claude`.
#[derive(Default)]
struct Usage {
    stop: Arc<AtomicBool>,
    /// Одновременно идёт один `/usage`.
    turn: Arc<Mutex<()>>,
    reading: Option<JoinHandle<Reading>>,
    others: Vec<JoinHandle<()>>,
}

impl Drop for Usage {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Без ожидания процесс вышел бы раньше, чем поток снимет свой `claude`.
        if let Some(reading) = self.reading.take() {
            let _ = reading.join();
        }
        for other in self.others.drain(..) {
            let _ = other.join();
        }
    }
}

/// Как часто проверка сохранённого смотрит, не освободилась ли очередь проверок.
const TURN_EVERY: Duration = Duration::from_millis(100);

/// Идущая проверка того, что человек сохранил.
struct Trial {
    issue: String,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Trial {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Иначе её команда осталась бы работать в копии, где уже пишет агент.
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Настоящий мир: bd, claude и диск.
pub(crate) struct Real {
    pub(crate) claude: Claude,
    pub(crate) tasks: Door,
    pub(crate) board: Board,
    pub(crate) proofs: Arc<Mutex<Board>>,
    pub(crate) target: Target,
    pub(crate) prompt: String,
    pub(crate) rule: String,
    /// Правило запрещает сессиям запускать тесты.
    pub(crate) tests_later: bool,
    /// Модель, которую назвал человек.
    pub(crate) model: Option<String>,
    /// `run --effort`: уровень всех сессий; `None` — по настройкам уровней.
    pub(crate) effort: Option<String>,
    /// `run --advisor`.
    pub(crate) advisor: Option<String>,
    /// Что Claude Code уже ответил о советниках: принимает ли.
    pub(crate) advisors: HashMap<String, bool>,
    /// Настройки выбора по сложности.
    pub(crate) picks: Picks,
    /// Оценить сложность не вышло: второй раз не спрашиваем.
    pub(crate) unrated: bool,
    /// Оценки, полученные после последнего чтения задач: в прочитанном меток ещё нет.
    pub(crate) rated: HashMap<String, Rated>,
    /// Журналы сессий с их полными id.
    pub(crate) journals: HashMap<String, (String, Journal)>,
    /// Цена каждой сессии, уже записанная на доску.
    pub(crate) priced: HashMap<String, (u64, u64)>,
    /// `run --quiet`: не звать человека уведомлениями.
    pub(crate) quiet: bool,
    /// Запросы лимитов, идущие рядом с очередью.
    usage: Usage,
    /// `caffeinate`, пока есть работа.
    pub(crate) awake: Option<Child>,
    /// `None` — общей ветки нет.
    pub(crate) work: Option<Work>,
    /// `git.*`: говорит ли очередь с сервером.
    flow: Flow,
    /// Какие изменённые настройки git уже назвали: повторять на каждой задаче незачем.
    pub(crate) told_git: Option<String>,
    /// То же о личном файле настроек.
    pub(crate) told_person: Option<String>,
    /// Когда смотрели, не пора ли прислать итоги.
    looked: Option<Instant>,
    /// Из-за чего ещё не позвали человека.
    calls: Vec<String>,
    /// Составленные планы, которые очередь ещё не взяла.
    planned: Vec<(String, Result<Vec<String>, String>)>,
    /// Проверка сохранённого человеком: идёт одна.
    trial: Option<Trial>,
    /// Законченные такие проверки, которых очередь ещё не взяла.
    tried: Vec<(String, Tried)>,
    /// Папка приёмочных проверок.
    pub(crate) accept: PathBuf,
    /// Чьи проверки сейчас идут.
    pub(crate) checking: HashSet<String>,
    /// Их разрешения вливать.
    gates: HashMap<String, Arc<Gate>>,
    /// Проверки идут по одной: каждая вливает в общую ветку и занимает компьютер целиком.
    pub(crate) turn: Arc<Mutex<()>>,
    pub(crate) news: (Sender<News>, Receiver<News>),
    pub(crate) whole: Final,
    /// Сколько раз подряд ревью помешал лимит или сбой.
    pub(crate) blind: usize,
    /// Останавливает полный прогон.
    pub(crate) halt: Arc<AtomicBool>,
    /// Пришёл SIGINT, SIGTERM или SIGHUP.
    pub(crate) signal: Arc<AtomicBool>,
}

impl Real {
    /// Об этой остановке скажет открытая программа с окном. О своей работе человека, что не прошла проверку,
    /// она не говорит: готовых ответов там нет, и в её списке ждущих такой задачи тоже.
    fn told_by_window(&self, issue: &str) -> bool {
        let own = |q: Queue| q.parked(issue).is_none_or(|p| matches!(p.why, Why::Mine { .. }));
        notify::taken_over(&self.claude.home) && !self.board.queue().ok().flatten().is_none_or(own)
    }

    pub(crate) fn new(project: &Path, home: &Path, board: Board, how: &How, target: &Target) -> Result<Self> {
        let tasks = Door::named(how.store, home, project);
        let into = rules::into_branch(how, target);
        ensure!(into.is_some() || how.no_branch, "для всех задач проекта назовите ветку: --branch ИМЯ или --no-branch");
        let base = rules::base_branch(how, target);
        let build = how.session.build.clone();
        let mut work = into.clone().map(|into| Work { project: project.to_owned(), into, base, agreed: None, build });
        if let Some(w) = &mut work
            && let Some(base) = &w.base
            && !w.has(base)?
            && remote::offers(w, base)?.is_none()
        {
            ensure!(how.base.is_none(), "нет ветки {base}");
            w.base = None;
        }
        ensure!(
            work.as_ref().is_none_or(|w| w.base.as_ref() != Some(&w.into)),
            "общая и основная ветка — одна и та же"
        );
        if let Some(w) = &mut work {
            w.agreed = board.note::<Prints>(GIT)?.map(Arc::new);
        }
        if let Some(w) = &work
            && let Some(base) = &w.base
            && let Some(stray) =
                w.strays(|| Ok(Forest::new(tasks.list()?).all_ids(target).into_iter().map(str::to_owned).collect()))?
        {
            bail!(words::stray_branch(&w.into, base, &stray));
        }
        ensure!(how.prompt.contains("{id}"), "в --prompt нет {{id}}: сессия не узнает свою задачу");
        let account = claude::account_of(how.account.clone(), home);
        let away = board.away(&account.clone().unwrap_or_else(|| home.join(".claude")))?;
        let mut world = Self {
            proofs: Arc::new(Mutex::new(board.twin()?)),
            claude: Claude {
                account,
                home: home.to_owned(),
                project: project.to_owned(),
                in_place: how.no_branch,
                marks: Some(board.dir().to_owned()),
                session: Default::default(),
                away,
            },
            tasks,
            board,
            target: target.clone(),
            prompt: how.prompt.clone(),
            rule: String::new(),
            tests_later: false,
            model: how.model.clone(),
            effort: how.effort.clone(),
            advisor: how.advisor.clone(),
            advisors: HashMap::new(),
            picks: how.picks.clone(),
            unrated: false,
            rated: HashMap::new(),
            journals: HashMap::new(),
            priced: HashMap::new(),
            quiet: how.quiet,
            usage: Usage::default(),
            awake: None,
            work,
            flow: Flow::default(),
            told_git: None,
            told_person: None,
            looked: None,
            calls: Vec::new(),
            planned: Vec::new(),
            trial: None,
            tried: Vec::new(),
            accept: accept::root(home),
            checking: HashSet::new(),
            gates: HashMap::new(),
            turn: Arc::default(),
            news: mpsc::channel(),
            whole: Final::default(),
            blind: 0,
            halt: Arc::default(),
            signal: Arc::default(),
        };
        world.heed(how);
        Ok(world)
    }

    /// Прерывает проверку сохранённого; с `issue` — только если она этой задачи.
    fn end_trial(&mut self, issue: Option<&str>) {
        self.trial.take_if(|t| issue.is_none_or(|id| t.issue == id));
    }

    /// Берёт `session.*` и `git.*`: с ними запускаются следующие сессии.
    fn heed(&mut self, how: &How) {
        self.flow = how.flow.clone();
        let into = self.work.as_ref().map(|w| w.into.as_str());
        self.tests_later = how.tests_later(&self.target);
        self.rule = rules::session(&self.claude.project, into, how.cap, self.tests_later, how.store);
        self.claude.session = how.session.clone();
        if let Some(work) = &mut self.work {
            work.build = how.session.build.clone();
        }
    }

    /// Всё, что сделано под этой целью. Прочитано заново: метки и задачи могли смениться.
    pub(crate) fn ending(&self, mut work: Work) -> Result<Ending> {
        // С доски: согласие последней задачи записал её поток.
        work.agreed = Some(Arc::new(self.board.note::<Prints>(GIT)?.unwrap_or_default()));
        let forest = Forest::new(self.tasks.list()?);
        let spec = match &self.target {
            Target::Epic(id) => Some(forest.get(id).cloned().context("эпика больше нет")?),
            Target::Group(_) | Target::Project => None,
        };
        let name = self.target.name().to_owned();
        let rows = forest.set(&self.target).map(|s| s.0).unwrap_or_default();
        let tasks: Vec<Issue> = rows.iter().filter(|r| r.closed).filter_map(|r| forest.get(&r.id)).cloned().collect();
        let mut risky = Vec::new();
        for is in tasks.iter().filter(|is| rate::risky(is) || self.was_risky(&is.id)) {
            let why = words::risky_task(&is.id, &is.title);
            let code = self.board.touched(&is.id).into_iter().filter(|f| study::is_code(f));
            risky.extend(code.take(RISKY_FILES).map(|place| Place { place, why: why.clone() }));
        }
        // Из записи доски: `resume --no-review` мог сказать это уже идущей очереди.
        let how = self.board.note::<How>(how::KEY)?.unwrap_or_default();
        let also = also(&work, &how.flow)?;
        let accept_changes = how.passes_risky();
        let (unseen, review, minutes) = (how.no_review, how.review, how.checks.final_minutes);
        let remerges = how.patience.remerges;
        let full = spec.is_some() || matches!(self.target, Target::Group(_)) && how.land_groups;
        let accept_limit = bdvr::finish::minutes(how.checks.accept_minutes);
        let logs = self.board.checks(&name);
        let (mut accepted, mut overlapped) = (Vec::new(), Vec::new());
        let (mut later, mut merged) = (Vec::new(), Vec::new());
        for is in &tasks {
            let spans: Vec<Span> = self.board.note(&revert::note(&is.id))?.unwrap_or_default();
            merged.extend(spans.into_iter().map(|span| span.to));
            // По записи, а не по настройке: её могли сменить, а проверки уже отложены. В ветке группы
            // кода задач, влитых в ветку эпика, нет.
            if spec.is_some()
                && let Some(prints) = self.postponed(&is.id)?
            {
                later.push((is.id.clone(), prints));
            }
            let lines: Vec<(String, String)> = self.board.note(&ending::accepted_note(&is.id))?.unwrap_or_default();
            accepted.extend(lines.into_iter().map(|(at, line)| (at, format!("{}: {line}", is.id))));
            let files: Vec<(String, String)> = self.board.note(&ending::overlap_note(&is.id))?.unwrap_or_default();
            overlapped.extend(files.into_iter().map(|(at, line)| (at, format!("{}: {line}", is.id))));
        }
        // Порядок задач меняется вместе с ними, а сравнивают потом всё целиком.
        merged.sort();
        let path = config::person(&self.claude.home);
        let sealed = self.board.note(PERSON)?.unwrap_or_default();
        let loaded = self.board.note::<Vec<Stamp>>(LOADED)?.unwrap_or_default();
        let person = Some(Personal { path, sealed, loaded });
        let stop = self.halt.clone();
        let queue = self.board.queue()?.map(|queue| queue.started).unwrap_or_default();
        Ok(Ending {
            work,
            name,
            spec,
            full,
            tasks,
            risky,
            accepted,
            overlapped,
            accept_changes,
            flow: how.flow,
            queue,
            merged,
            also,
            unseen,
            person,
            review,
            minutes,
            remerges,
            later,
            accept: self.accept.clone(),
            accept_limit,
            logs,
            stop,
        })
    }

    pub(crate) fn start_whole(&mut self, work: Work) -> Result<End> {
        let ending = self.ending(work)?;
        if digest::refused(&self.board, &ending.name)? {
            ending.take_back(true)?;
            digest::refuse(&self.board, None)?;
        }
        // Прошлый раз оборвался, уже убрав ветку: проверять нечего, а закрыть могли не успеть.
        if ending.is_tidied()? && digest::landed_since(&self.board, &ending.name, ending.queue)? {
            return self.finish_whole(Whole::Passed);
        }
        // Эпик закрывается сам, вместе с последней задачей (в bd и в своём хранилище), а он ещё не проверен. Цель из одной
        // задачи закрыла сама очередь, влив её: открытую снова она взяла бы второй раз.
        if let Some(spec) = &ending.spec
            && spec.closed()
            && !Forest::new(self.tasks.list()?).children(&spec.id).is_empty()
        {
            self.tasks.reopen(&spec.id)?;
        }
        if let Some(spec) = &ending.spec {
            digest::titled(&self.board, &spec.id, &spec.title)?;
        }
        let news = self.news.0.clone();
        let hands = Hands {
            claude: self.claude.clone(),
            tasks: self.tasks.clone(),
            issue: ending.spec.as_ref().map(|s| s.id.clone()),
            name: ending.name.clone(),
            news: news.clone(),
            board: Arc::clone(&self.proofs),
            epic: ending.name.clone(),
            into: ending.work.into.clone(),
            told: false,
        };
        thread::spawn(move || {
            let run = panic::catch_unwind(AssertUnwindSafe(|| ending.run(&hands)));
            let _ = news.send(News::Whole(run.unwrap_or_else(|_| Err(anyhow!("проверка целого упала сама")))));
        });
        self.whole = Final::Goes;
        Ok(End::Running)
    }

    /// По этой записи считают, с какого времени очередь никто не ведёт.
    fn beat(&self) {
        if let Err(e) = self.board.beat(Timestamp::now()) {
            eprintln!("{e:#}");
        }
    }

    /// Очередь забывают. Идущий полный прогон уберёт за собой стенд и папку, а начатую проверку
    /// задачи доводим до конца: между слиянием и закрытием работа осталась бы влитой в открытой
    /// задаче до следующего запуска (`close_landed`), а люди всё это время считали бы её несделанной.
    /// Возвращает ответы этих проверок: движку они ещё не отданы.
    pub(crate) fn wind_down(&mut self) -> Vec<(String, Result<(), Flaw>)> {
        let mut answers = Vec::new();
        self.end_trial(None);
        if matches!(self.whole, Final::Goes) {
            self.halt.store(true, Ordering::SeqCst);
            self.say(None, "останавливаю полный прогон");
        }
        // Без разрешения они ничего не влили, а дать его уже некому: сданную работу возьмёт
        // следующая очередь.
        self.gates.values().for_each(|g| g.drop_check());
        let merging = |id: &&String| self.gates.get(*id).is_none_or(|g| g.wait().is_some());
        let mut ids: Vec<_> = self.checking.iter().filter(merging).cloned().collect();
        if !ids.is_empty() {
            ids.sort();
            self.say(None, &format!("жду конца проверки {}: она вливает работу", ids.join(", ")));
        }
        let until = Instant::now() + HALT_WAIT;
        while !self.checking.is_empty() || matches!(self.whole, Final::Goes) {
            let Some(left) = until.checked_duration_since(Instant::now()) else { break };
            match self.news.1.recv_timeout(left) {
                Ok(News::Whole(result)) => {
                    self.whole = Final::Ahead;
                    // Успело влиться — закрыть: иначе код уже в основной ветке, а эпик открыт.
                    let done = matches!(result, Ok(Whole::Passed));
                    let closed = if done { self.finish_whole(Whole::Passed).map(drop) } else { Ok(()) };
                    match closed {
                        Err(e) => self.say(None, &format!("{e:#}")),
                        Ok(()) if !done => self.say(None, "полный прогон остановлен"),
                        Ok(()) => {}
                    }
                }
                Ok(News::Done { issue, result }) => {
                    self.checking.remove(&issue);
                    let how =
                        result.as_ref().map_or_else(|f| format!("не влита: {}", words::flaw(f)), |()| "влита".into());
                    self.say(Some(&issue), &how);
                    answers.push((issue, result));
                }
                Ok(News::Said { issue, text }) => self.say(issue.as_deref(), &text),
                Ok(News::Call(why)) => self.calls.push(why),
                Ok(News::Phase { issue, at, phase }) => self.phase(&issue, at, phase),
                Ok(News::Stage { name, at, stage }) => self.stage(&name, at, stage),
                Ok(News::Reviewed { name, spend }) => {
                    let _ = self.board.reviewed(&name, spend, Timestamp::now());
                }
                Ok(News::Planned { issue, spend, .. }) => {
                    let _ = self.board.planned(&issue, spend, Timestamp::now());
                }
                // Не записанную проверку сохранённого начнёт заново следующая очередь.
                Ok(News::Tried { .. }) => {}
                Err(_) => break,
            }
        }
        if !self.checking.is_empty() || matches!(self.whole, Final::Goes) {
            self.say(None, "проверки не кончились в срок: очередь выходит без них");
        }
        answers
    }

    /// Убирает из списка Claude законченные сессии сделанной задачи `issue`, а без неё — всех
    /// закрытых, и переносит их переписку на доску; возвращает, сколько убрано и сколько перенесено.
    pub(crate) fn sweep(&mut self, issue: Option<&str>) -> Result<(usize, usize)> {
        let runs = self.board.runs(Timestamp::UNIX_EPOCH)?;
        let own = runs.into_iter().filter(|r| !r.side() && issue.is_none_or(|i| r.issue == i));
        let board: HashMap<String, String> = own.map(|r| (r.session, r.issue)).collect();
        if board.is_empty() {
            return Ok((0, 0));
        }
        let closed = match issue {
            Some(issue) => HashSet::from([issue.to_owned()]),
            None => self.tasks.list()?.into_iter().filter(Issue::closed).map(|is| is.id).collect(),
        };
        let listed = self.claude.listed()?;
        let shelved = self.board.journals();
        let mut projects: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
        let (mut gone, mut moved, mut refused, mut stayed) = (0, 0, Vec::new(), Vec::new());
        for (session, in_list) in sessions::unneeded(&listed, &board, &closed) {
            let account = self.claude.of(session).account_dir();
            let entries = projects.entry(account).or_insert_with_key(|dir| shelf::entries(dir));
            let files = shelf::of(entries, session);
            if !in_list && files.is_empty() {
                continue;
            }
            // Сначала расход и разбор — на доску: после уборки за ними никто не придёт.
            measure(&self.board, &self.claude, session, None)?;
            self.journals.remove(session);
            if in_list {
                if let Err(e) = self.claude.rm(session) {
                    refused.push(format!("{session}: {e:#}"));
                    continue;
                }
                gone += 1;
            }
            if !files.is_empty() {
                match shelf::shelve(&files, &shelved) {
                    Ok(()) => moved += 1,
                    Err(e) => stayed.push(format!("{session}: {e:#}")),
                }
            }
        }
        if let Some(first) = refused.first() {
            self.say(issue, &words::not_removed(refused.len(), first));
        }
        if let Some(first) = stayed.first() {
            self.say(issue, &words::not_shelved(stayed.len(), first));
        }
        Ok((gone, moved))
    }

    /// Очередь убили между слиянием и закрытием: влитая задача закрывается без новой сессии.
    pub(crate) fn close_landed(&mut self, queue: &Queue) -> Result<()> {
        let Some(work) = self.work.clone() else { return Ok(()) };
        let forest = Forest::new(self.tasks.list()?);
        let Some(set) = forest.set(&queue.target) else { return Ok(()) };
        for row in set.0.iter().filter(|r| !r.closed && !queue.dropped.contains(&r.id)) {
            let id = row.id.as_str();
            let human = forest.get(id).is_some_and(|x| x.labels.iter().any(|l| l == HUMAN_LABEL));
            match work.delivered(id) {
                Ok(true) if !human => {}
                Ok(_) => continue,
                Err(e) => {
                    self.say(Some(id), &format!("не проверить, влита ли: {e:#}"));
                    continue;
                }
            }
            self.say(Some(id), "уже влита: закрываю");
            if let Err(e) = self.recorded(&work, id) {
                self.say(Some(id), &format!("границы её работы не записаны, bdvr revert её не откатит: {e:#}"));
            }
            if let Err(e) = close_task(&self.tasks, id) {
                self.say(Some(id), &format!("{e:#}"));
                continue;
            }
            bdvr::finish::forget(&self.board.checks(id));
            // Задачу, которую очередь помнит, доведёт движок, как любую закрытую.
            if queue.job(id).is_none() && queue.parked(id).is_none() {
                self.done(id, None)?;
            }
        }
        Ok(())
    }

    /// Дописывает слияние задачи, если очередь убили раньше, чем она его записала.
    fn recorded(&mut self, work: &Work, issue: &str) -> Result<()> {
        let tip = work.commit(&rules::task_branch(issue))?;
        if let Some(range) = unrecorded(&self.board, issue, &tip)? {
            bdvr::finish::record_work(work, &self.board.checks(issue), &range);
            bdvr::finish::sum_landed(&self.board.checks(issue), &range.1);
            let left = record_landing(&self.board, &work.into, Some(issue), range);
            left.iter().for_each(|text| self.say(Some(issue), text));
        }
        Ok(())
    }

    /// Всё, что следует за закрытием: строка «сделана», уборка и записка следующей задаче.
    /// Без `session` — очередь её не помнит, и отчёт берётся у последней сессии задачи.
    pub(crate) fn done(&mut self, issue: &str, session: Option<&str>) -> Result<()> {
        // Откроют задачу снова — это будет другая работа, и проверки запомнятся заново.
        self.board.put(&sealed_note(issue), &None::<Prints>)?;
        summary::resumed(&self.board, issue, Timestamp::now())?;
        let runs = self.board.runs(Timestamp::UNIX_EPOCH)?;
        // Вместе с прежними сессиями: столько стоила задача.
        let own: Vec<_> = runs.iter().filter(|r| r.issue == issue).collect();
        // Откроют её снова — прежнее READY будет уже не о ней.
        for r in own.iter().filter(|r| !r.side() && r.ended.is_none()) {
            self.board.measured(&r.session, &r.total, Some(Timestamp::now()))?;
        }
        // Задачу без сессий слили не мы: говорить, чего она стоила, не о чем.
        if session.is_some() || !own.is_empty() {
            let sum: Sum = own.iter().copied().collect();
            let now = Timestamp::now();
            let marks: Vec<Mark> = self.board.note(&spans::note(issue))?.unwrap_or_default();
            let sleeps: Vec<Sleep> = self.board.note(spans::SLEEPS)?.unwrap_or_default();
            let split = sum.from.map(|from| spans::split(&marks, &sleeps, from, now));
            let time = sum.from.zip(split).map(|(from, s)| now.duration_since(from) - s.asleep - s.closed);
            let went = words::went(time.unwrap_or_default(), split.as_ref().filter(|_| !marks.is_empty()));
            self.say(Some(issue), &(words::done(time, &sum) + &went));
            // Откроют задачу снова — промежуток до этого не работа агента.
            self.phase(issue, now, Phase::Closed);
        }
        let last = own.iter().rfind(|r| session.map_or(!r.total.report.is_empty(), |s| r.session == s));
        let said = last.map(|r| r.total.report.clone()).unwrap_or_default();
        let mut handed = handed_in(&self.board, issue)?;
        if let Some(r) = &mut handed {
            r.files = self.board.touched(issue);
            r.commits = self.board.landed_lines(issue, finish::COMMITS);
            r.checks = self.board.landed_lines(issue, finish::CHECKS);
            self.board.put(&report::note(issue), r)?;
        }
        let report = handed.map_or(said, |r| r.text());
        // Очередь убили между закрытием задачи и уборкой: влитое убирается сейчас.
        if let Some(w) = self.work.clone().filter(|w| w.dir(issue).exists() && w.landed(issue).unwrap_or(false)) {
            let copy = w.dir(issue);
            if let Ok(names) = dock::clean(&copy, &self.claude.project)
                && !names.is_empty()
            {
                self.say(Some(issue), &format!("убран Docker задачи: {}", names.join(", ")));
            }
            let said = RefCell::new(Vec::new());
            let tidied = w.tidy(issue, &|text| said.borrow_mut().push(text.to_owned()));
            said.into_inner().iter().for_each(|text| self.say(Some(issue), text));
            match tidied {
                Ok(()) => self.say(Some(issue), "рабочая копия влитой задачи осталась после перерыва: убрана"),
                Err(e) => self.say(Some(issue), &format!("рабочая копия осталась: {e:#}")),
            }
        }
        for at in self.handouts(issue) {
            let _ = fs::remove_file(at);
        }
        match hand_over(&self.tasks, &self.board, issue, &report) {
            Ok(told) if told.is_empty() => {}
            Ok(told) => self.say(Some(issue), &format!("записка дописана: {}", told.join(", "))),
            Err(e) => self.say(Some(issue), &format!("записка следующей задаче не дописана: {e:#}")),
        }
        // Задача уже закрыта: урок ей не помеха.
        if let Err(e) = self.learn(issue) {
            self.say(Some(issue), &format!("урок бага не записан: {e:#}"));
        }
        Ok(())
    }

    /// Урок влитого бага: кто внёс и почему пропустили.
    fn learn(&mut self, issue: &str) -> Result<()> {
        let all = self.tasks.list()?;
        if !all.iter().any(|is| is.id == issue && is.issue_type == "bug") {
            return Ok(());
        }
        let spans: Vec<Span> = self.board.note(&revert::note(issue))?.unwrap_or_default();
        let ranges: Vec<Range> = spans.into_iter().filter(|s| s.undone.is_none()).map(|s| (s.from, s.to)).collect();
        let ids = all.iter().map(|is| is.id.as_str()).collect();
        let found = self.work.as_ref().map_or_else(|| Ok(Lesson::default()), |w| lesson::find(w, &ranges, issue, &ids));
        // Причина из отчёта нужна урокам и тогда, когда история не прочиталась.
        let mut lesson = found.unwrap_or_else(|e| {
            self.say(Some(issue), &format!("история не прочиталась: {e:#}"));
            Lesson::default()
        });
        lesson.at = Timestamp::now();
        lesson.why = handed_in(&self.board, issue)?.map(|r| r.why).unwrap_or_default();
        self.board.put(&lesson::note(issue), &lesson)?;
        self.say(Some(issue), &words::bug_by(&lesson.tasks));
        Ok(())
    }

    /// Настройка `retro.every`, какая она сейчас.
    fn retro_every(&self) -> u32 {
        let (files, _) = config::layers(&self.claude.home, &self.claude.project);
        settings::find("retro.every").ok().and_then(|e| settings::resolve(e, &files).0.int()).unwrap_or_default()
    }

    /// Убирает после эпика виды мусора, которые человек включил (`clean.*`).
    fn clean_up(&mut self) -> Result<()> {
        let (home, project) = (self.claude.home.clone(), self.claude.project.clone());
        let (layers, _) = config::layers(&home, &project);
        let chosen = Kind::chosen(&layers);
        if chosen.is_empty() {
            return Ok(());
        }
        let root = self.board.dir().parent().context("у доски нет папки")?;
        let (clean, _) = Clean::of(root, &project, &self.tasks, &layers, chosen.contains(&Kind::Servers))?;
        let clean = Clean { held: true, ..clean };
        let mut found = clean.scan(&self.tasks.list()?)?;
        found.items.retain(|item| chosen.contains(&item.kind()));
        let said = RefCell::new(Vec::new());
        let done = clean.remove(&found.items, &self.tasks.list()?, &|text| said.borrow_mut().push(text.to_owned()));
        said.into_inner().iter().for_each(|text| self.say(None, text));
        let done = done?;
        // Что осталось с прошлых раз и почему, говорит `bdvr clean`: после каждого эпика это был бы шум.
        done.kept.iter().for_each(|text| self.say(None, text));
        if done.count > 0 {
            self.say(None, &words::clean_after(done.count, done.freed));
        }
        Ok(())
    }

    /// Очередь встала на готовом: записывает, ждёт ли оно «Влить».
    fn hold_landing(&self, why: Option<String>) -> Result<()> {
        let ending = self.ending(self.work.clone().context("общей ветки нет")?)?;
        let held = ending.awaits()?;
        let held = held.map(|(range, rule)| digest::Landing { name: ending.name.clone(), range, rule, why });
        digest::set_landing(&self.board, held.as_ref())
    }

    /// Прогон готовое забраковал: согласие было на другое, и вливать пока нечего.
    fn drop_landing(&self) -> Result<()> {
        digest::set_landing(&self.board, None)?;
        self.ending(self.work.clone().context("общей ветки нет")?)?.take_back(false)
    }

    /// Закрывает готовое, а о том, что исправит агент, заводит задачу: её возьмёт эта же очередь.
    pub(crate) fn finish_whole(&mut self, whole: Whole) -> Result<End> {
        let work = self.work.clone().context("общей ветки нет")?;
        let ending = self.ending(work)?;
        let note = whole_note(&ending.name);
        let log = ending.log().display().to_string();
        let mut failed = Vec::new();
        if !matches!(whole, Whole::Blind(_)) {
            self.blind = 0;
        }
        let (title, text) = match whole {
            Whole::Passed => {
                self.board.put(&note, &0)?;
                if let Some(spec) = &ending.spec {
                    self.close_epic(&spec.id)?;
                    // Влитое могло сделать ненужным то, что ждёт: без этих строк узнают только из `check`.
                    if let Err(e) = self.say_stale() {
                        self.say(None, &format!("нужны ли ещё открытые задачи, не проверено: {e:#}"));
                    }
                }
                let tidied = ending.spec.is_some() && tidy::due(&self.board)?;
                let arch = ending.spec.is_some() && arch::due(&self.board)?;
                let retro = match &ending.spec {
                    Some(spec) => retro::due(&self.board, &spec.id, self.retro_every())?,
                    None => None,
                };
                if ending.work.base.is_none() {
                    self.say(None, &format!("готовое — в ветке {}", ending.work.into));
                }
                // Влитое и просмотренное следующему ревью этой цели не показывают.
                for is in &ending.tasks {
                    self.board.put(&ending::accepted_note(&is.id), &Vec::<(String, String)>::new())?;
                    self.board.put(&ending::overlap_note(&is.id), &Vec::<(String, String)>::new())?;
                    // Группа отложенных проверок не запускала: они ждут своего эпика.
                    if ending.spec.is_some() {
                        self.board.put(&later_note(&is.id), &None::<Prints>)?;
                    }
                }
                if let Err(e) = ending.tidy() {
                    self.say(None, &format!("ветка {} осталась: {e:#}", ending.work.into));
                }
                // Работа уже влита: неудачная уборка ей не мешает.
                if ending.spec.is_some()
                    && let Err(e) = self.clean_up()
                {
                    self.say(None, &format!("мусор не убран: {e:#}"));
                }
                if tidied {
                    let said = RefCell::new(Vec::new());
                    let run = tidy::up(&self.board, &self.tasks, &self.claude, &|text| {
                        said.borrow_mut().push(text.to_owned())
                    });
                    said.into_inner().iter().for_each(|text| self.say(None, text));
                    if let Err(e) = run {
                        self.say(None, &format!("уборка не вышла: {e:#}"));
                    }
                }
                if let Some(epics) = retro {
                    let said = RefCell::new(Vec::new());
                    let scope = retro::Scope::Epics(epics);
                    let run = retro_up(&self.board, &self.tasks, &self.claude, &scope, &|text| {
                        said.borrow_mut().push(text.to_owned())
                    });
                    said.into_inner().iter().for_each(|text| self.say(None, text));
                    if let Err(e) = run {
                        self.say(None, &format!("уроки не вышли: {e:#}"));
                    }
                }
                // Только строка: проверка платная, запускает её человек.
                if arch {
                    self.say(None, words::ARCH_DUE);
                }
                return Ok(End::Done);
            }
            // `end` начинает заново раньше, чем разбирает ответ.
            Whole::Moved => return self.start_whole(self.work.clone().context("общей ветки нет")?),
            Whole::Late { minutes } => {
                let late = words::late(minutes, "checks.final_minutes");
                return Ok(End::Stuck(format!("полный прогон {late}. Вывод: {log}")));
            }
            Whole::Read { places, code, range } => {
                // Раньше отметки о показе: сбой между ними спросит лишний раз, а не вольёт без спроса.
                let held = digest::Landing { name: ending.name.clone(), range, rule: digest::Rule::Risky, why: None };
                digest::set_landing(&self.board, Some(&held))?;
                ending.shown(code)?;
                let base = ending.work.base.as_deref().unwrap_or(setup::BASE);
                return Ok(End::Stuck(words::read_first(&places, base, &ending.work.into)));
            }
            Whole::Git { what, mark } => {
                ending.settled(mark)?;
                return Ok(End::Stuck(words::git_changed_whole(&what)));
            }
            Whole::Own { what, handed } => {
                let rule = match ending.flow.land {
                    // С pull request вливает сервер: кнопки у человека нет.
                    Land::Pr => None,
                    Land::Ask => Some(digest::Rule::Ask),
                    Land::Auto => Some(digest::Rule::Risky),
                };
                // Раньше отметки о показе, как и выше; точный ответ даёт `hold_landing`.
                if let Some(rule) = rule {
                    let why = (!handed.is_first()).then(|| what.clone());
                    let held = digest::Landing { name: ending.name.clone(), range: handed.range().clone(), rule, why };
                    digest::set_landing(&self.board, Some(&held))?;
                }
                ending.hand(handed)?;
                return Ok(End::Stuck(what));
            }
            Whole::Half { from, to, why } => return Ok(End::Stuck(words::half_landed(&from, &to, &why))),
            Whole::Blind(Blind::Lost(error)) => return Ok(End::Stuck(words::review_lost(&error))),
            Whole::Blind(Blind::Later(error)) => {
                let at = ending::again(&error, self.blind, Timestamp::now());
                self.blind += 1;
                self.whole = Final::Later(at);
                self.say(None, &format!("ревью не вышло ({error}), повторю в {}", words::clock(at)));
                return Ok(End::Running);
            }
            Whole::Defects { findings, last: true } => {
                return Ok(End::Stuck(words::review_stuck(&findings, ending.rounds())));
            }
            // У ревью свой счёт кругов.
            Whole::Defects { findings, last: false } => {
                let (title, text) = words::defects(&findings, &ending.earlier(&findings));
                return self.open_task(&title, &text);
            }
            Whole::Conflict { base, files } => words::conflict(&base, &files),
            Whole::Broken { what } => return Ok(End::Stuck(words::later_broken(&what))),
            Whole::Missing { tasks } => {
                failed = tasks;
                let ids: Vec<&str> = failed.iter().map(|(id, _)| id.as_str()).collect();
                let whats: Vec<&str> = failed.iter().map(|(_, what)| what.as_str()).collect();
                (format!("приёмка {}", ids.join(", ")), whats.join("\n"))
            }
            Whole::Failed { code } => {
                ("Полный прогон не проходит".into(), words::whole(&ending.whole_path()?, code, &log))
            }
        };
        let tries = self.board.note::<u32>(&note)?.unwrap_or(0);
        // Из записи доски, как и срок прогона: `resume` мог поменять это у идущей очереди.
        let most = self.board.note::<How>(how::KEY)?.unwrap_or_default().patience.whole_fixes;
        if tries >= most {
            // Человек вернёт очередь, когда разберётся: счёт начинается заново.
            self.board.put(&note, &0)?;
            let seen = if failed.is_empty() {
                format!("Вывод прогона: {log}")
            } else {
                format!("Не прошло:\n{text}")
            };
            return Ok(End::Stuck(words::whole_stuck(&title, &seen, tries > 0)));
        }
        let end = if failed.is_empty() { self.open_task(&title, &text)? } else { self.open_again(&failed)? };
        self.board.put(&note, &(tries + 1))?;
        Ok(end)
    }

    pub(crate) fn open_task(&mut self, title: &str, text: &str) -> Result<End> {
        let id = self.tasks.add(&self.target, title, text)?;
        self.board.put(&digest::repair_note(&id), &true)?;
        self.say(None, &format!("заведена {id}: {title}"));
        Ok(End::More)
    }

    /// Открывает снова задачи, чьи отложенные приёмочные проверки не прошли: ID и что не работает.
    fn open_again(&mut self, failed: &[(String, String)]) -> Result<End> {
        for (id, what) in failed {
            // Сверять и дальше с теми же отпечатками: новый запуск снял бы их заново.
            self.board.put(&sealed_note(id), &self.postponed(id)?)?;
            self.board.put(&digest::repair_note(id), &true)?;
            // Сначала комментарий: оборванное посередине повторит следующий прогон.
            self.tasks.comment(id, &words::later_failed(what))?;
            self.tasks.reopen(id)?;
            self.say(Some(id), &format!("открыта снова: не прошла приёмка в конце эпика\n{what}"));
        }
        Ok(End::More)
    }

    fn say_stale(&mut self) -> Result<()> {
        let forest = Forest::new(self.tasks.list()?);
        let found = stale::look(&self.claude.project, &forest, &stale::kept(&self.board)?);
        found.iter().for_each(|s| self.say(None, &words::stale_line(s)));
        Ok(())
    }

    pub(crate) fn close_epic(&mut self, epic: &str) -> Result<()> {
        let forest = Forest::new(self.tasks.list()?);
        let open = forest.open_in(epic);
        if forest.get(epic).is_some_and(Issue::closed) {
            self.say(Some(epic), "проверен целиком и закрыт");
        } else if !open.is_empty() {
            self.say(
                Some(epic),
                &format!("проверен целиком, но остаётся открытым: в нём не закрыты {}", open.join(", ")),
            );
        } else {
            self.tasks.close(epic)?;
            self.say(Some(epic), "проверен целиком и закрыт");
        }
        Ok(())
    }

    /// С какой сложностью задачу запускали.
    pub(crate) fn begun(&self, issue: &str) -> Option<Level> {
        self.board.note::<Option<Level>>(&rate::level_note(issue)).ok().flatten().flatten()
    }

    /// Не прочиталось — ошибка, а не «сверять не с чем».
    pub(crate) fn sealed(&self, issue: &str) -> Result<Option<Prints>> {
        Ok(self.board.note::<Option<Prints>>(&sealed_note(issue))?.flatten())
    }

    /// Отпечатки проверок задачи, отложенных до конца эпика.
    fn postponed(&self, issue: &str) -> Result<Option<Prints>> {
        Ok(self.board.note::<Option<Prints>>(&later_note(issue))?.flatten())
    }

    /// Общая ветка вместе с согласованными настройками git: их меняют и согласия в соседнем потоке.
    pub(crate) fn renew(&mut self) -> Result<()> {
        if let Some(work) = &mut self.work {
            work.agreed = self.board.note::<Prints>(GIT)?.map(Arc::new);
        }
        Ok(())
    }

    /// Запоминает настройки git, если их ещё не запоминали, а изменённые называет: задача пойдёт,
    /// но перед слиянием спросят о них.
    pub(crate) fn seal_git(&mut self, issue: &str) -> Result<()> {
        let now = work::git_prints(&self.claude.project);
        // Без общей ветки проект может быть и не репозиторием: сверять нечего.
        let now = match (&self.work, now) {
            (None, Err(_)) => return Ok(()),
            (_, now) => now?,
        };
        let Some(sealed) = self.board.note::<Prints>(GIT)? else {
            self.board.put(GIT, &now)?;
            return self.renew();
        };
        self.renew()?;
        let into = self.work.as_ref().map(|w| w.into.clone()).unwrap_or_default();
        let ranges: Vec<Range> = self.board.note(&forwarded_note(&into))?.unwrap_or_default();
        let known = |_: &str| false;
        let Err(flaw) = bdvr::finish::compare_git(self.work.as_ref(), &sealed, &now, &known, &ranges) else {
            return Ok(());
        };
        let what = words::flaw(&flaw);
        if self.told_git.as_ref() != Some(&what) {
            self.say(Some(issue), &words::git_changed_early(&what));
            self.told_git = Some(what);
        }
        Ok(())
    }

    /// То же, что `seal_git`, для личного файла настроек: запомнить или назвать изменённое.
    pub(crate) fn seal_person(&mut self, issue: &str) -> Result<()> {
        let path = config::person(&self.claude.home);
        let now = Stamp::of(&path)?;
        let Some(sealed) = self.board.note::<Stamp>(PERSON)? else {
            return self.board.put(PERSON, &now);
        };
        if sealed.same(&now) {
            return Ok(());
        }
        let what = words::person_changed(&Personal { path, sealed, loaded: Vec::new() }, &now);
        if self.told_person.as_ref() != Some(&what) {
            self.say(Some(issue), &words::person_changed_early(&what));
            self.told_person = Some(what);
        }
        Ok(())
    }

    pub(crate) fn was_risky(&self, issue: &str) -> bool {
        self.board.note::<String>(&rate::risk_note(issue)).ok().flatten().is_some_and(|risk| risk != "low")
    }

    /// Модель, названная человеком: меткой этой задачи, пока её не подняли, или при запуске для всех.
    fn asked_for<'a>(&'a self, is: &'a Issue, raised: Option<Level>) -> Option<&'a str> {
        rate::pinned(is, rate::MODEL_PIN).filter(|_| raised.is_none()).or(self.model.as_deref())
    }

    /// Что названо при запуске для всех задач сразу.
    pub(crate) fn asked(&self) -> rate::Asked<'_> {
        rate::Asked { model: self.model.as_deref(), effort: self.effort.as_deref(), advisor: self.advisor.as_deref() }
    }

    /// Обойдётся ли сессия задачи без запуска тестов: баг повторяют падающим тестом, а задача об
    /// упавшем прогоне, ревью или слиянии без них — догадка.
    fn untested(&self, is: &Issue) -> bool {
        let repair = || self.board.note::<bool>(&digest::repair_note(&is.id)).ok().flatten().unwrap_or(false);
        self.tests_later && is.issue_type != "bug" && !repair()
    }

    /// Первое сообщение сессии и то, что оно прикладывает. Свой скилл получает справку о задаче и её
    /// файлы; чужой команде лишняя строка может помешать.
    pub(crate) fn opening(&self, is: &Issue, brief: Option<String>) -> Opening {
        let prompt = self.prompt.replace("{id}", &is.id);
        let own = light::own_skill(&prompt).is_some();
        // Правило бага — в сообщении: системный промпт у всех сессий один ради кеша.
        let bug = (is.issue_type == "bug").then(|| rules::bug().to_owned());
        let tests = (self.tests_later && !self.untested(is)).then(|| rules::runs_tests().to_owned());
        let said = |known: Option<String>, files: Option<String>| {
            [Some(prompt), known, files, bug, tests].into_iter().flatten().collect::<Vec<_>>().join("\n\n")
        };
        if !own {
            // Справки у чужой команды нет, а без плана согласие человека ничего бы не значило.
            return Opening { prompt: said(self.agreed_plan(&is.id), None), ..Opening::default() };
        }
        // В копии задачи — код её ветки; до запуска копии ещё нет.
        let copy = self.work.as_ref().map(|w| w.dir(&is.id)).filter(|dir| dir.exists());
        let at = copy.as_deref().unwrap_or(&self.claude.project);
        let attached = places::attach(at, is, &light::closed(&self.claude.home, &self.accept));
        let [about, excerpts] = self.handouts(&is.id);
        let files = attached.message(at, &excerpts).or_else(|| places::hint(&places::find(at, is)));
        let prompt = said(brief.is_some().then(|| brief::message(&about)), files);
        let texts = [(about, brief), (excerpts, attached.excerpts())];
        let texts = texts.into_iter().filter_map(|(at, text)| Some((at, text?))).collect();
        Opening { prompt, attached, texts }
    }

    /// Справка о задаче и куски её больших файлов: вне рабочей копии, чтобы не попали в коммит.
    fn handouts(&self, issue: &str) -> [PathBuf; 2] {
        let name = format!("{}.md", rules::task_branch(issue));
        ["briefs", "excerpts"].map(|dir| self.board.dir().join(dir).join(&name))
    }

    fn agreed_plan(&self, issue: &str) -> Option<String> {
        let queue = self.board.queue().ok().flatten()?;
        queue.plans.get(issue)?.agreed_steps().map(brief::agreed)
    }

    /// Что о задаче уже известно. Сама задача — тоже из `forest`: очередь, запуская её вслед за
    /// предыдущей, держит прочитанное до записки «Done in …».
    fn brief(&self, issue: &str, forest: &Forest) -> Result<String> {
        let is = forest.get(issue).context(bdvr::tasks::said("задачи нет в списке bd", "задачи нет в списке"))?;
        let comments = self.tasks.comments(issue)?;
        let copy = self.work.as_ref().filter(|w| w.dir(&is.id).exists());
        let left = copy.map(|w| w.left(&is.id)).transpose()?;
        let mut text = brief::text(forest, is, &comments, left.as_ref());
        if let Some(plan) = self.agreed_plan(issue) {
            text = text + "\n" + &plan + "\n";
        }
        // Как и файлы в сообщении: из копии задачи, а до запуска копии ещё нет.
        let dir = copy.map(|w| w.dir(&is.id));
        let at = dir.as_deref().unwrap_or(&self.claude.project);
        if let Some(stale) = stale::look(at, forest, &stale::kept(&self.board)?).into_iter().find(|s| s.id == is.id) {
            text = text + "\n" + &brief::doubts(&stale.signs) + "\n";
        }
        if let Some(past) = places::past(at, forest, is) {
            text = text + "\n" + &past + "\n";
        }
        Ok(text)
    }

    /// Узнаёт сложность и риск задачи `issue` и заодно остальных неоценённых задач очереди: одна
    /// короткая сессия читает, метки ставим мы. Что поставил человек, не меняем.
    pub(crate) fn rate(&mut self, issue: &str) -> Result<Rated> {
        let all = self.tasks.list()?;
        let forest = Forest::new(all);
        let set = forest.set(&self.target).map(|s| s.0).unwrap_or_default();
        let mut tasks: Vec<&Issue> = set
            .iter()
            .filter(|r| !r.closed)
            .filter_map(|r| forest.get(&r.id))
            .filter(|is| Level::of(is).is_none() && !is.labels.iter().any(|l| l == HUMAN_LABEL))
            .collect();
        tasks.sort_by_key(|is| is.id != issue);
        tasks.truncate(rate::BATCH);
        let question = Question {
            prompt: rate::prompt(&tasks),
            schema: rate::SCHEMA,
            model: &self.picks.rater,
            effort: rate::EFFORT,
            stranger: None,
        };
        let Reply { answer, spend, .. } = self.claude.ask(&question)?;
        let answer = answer.map_err(|e| anyhow!("оценка сложности: {e}"))?;
        let rated = rate::parse(answer, &tasks)?;
        let mut risky = Vec::new();
        for (is, new) in tasks.iter().filter_map(|is| Some((is, rated.get(&is.id)?))) {
            self.tasks.label(&is.id, &new.level.label())?;
            if new.risky && !rate::risky(is) {
                self.tasks.label(&is.id, rate::RISK)?;
                risky.push(is.id.as_str());
            }
        }
        let risky =
            if risky.is_empty() { String::new() } else { format!(", рискованные: {}", risky.join(", ")) };
        self.say(None, &format!("задачи оценены: {}{risky}, ${:.2}", rated.len(), dollars(spend.micros)));
        if let Err(e) = self.board.rated(spend, Timestamp::now()) {
            self.say(None, &format!("цена оценки не записана: {e:#}"));
        }
        self.rated.extend(rated.iter().filter(|(id, _)| *id != issue).map(|(id, r)| (id.clone(), *r)));
        rated.get(issue).copied().with_context(|| format!("оценка сложности: о {issue} ничего не сказано"))
    }

    /// Общая ветка начинается со свежей основной: чужое с сервера лучше узнать сейчас, чем конфликтом в конце.
    fn freshen(&mut self) {
        let Some(work) = self.work.clone().filter(|_| self.flow.online()) else { return };
        // По настройкам git, на которые человек не соглашался, к серверу не ходят: адрес — одна из них.
        if self.told_git.is_some() || work.has(&work.into).unwrap_or(true) {
            return;
        }
        let Some(base) = &work.base else { return };
        match remote::refresh(&work, base) {
            Ok(None) => {}
            Ok(Some((server, range))) => self.say(None, &words::refreshed(base, &server, &range)),
            Err(e) => self.say(None, &words::server_silent("сервер", &format!("{e:#}"))),
        }
    }

    /// Работа над задачей уже начиналась: у неё есть сессия, ветка или рабочая копия.
    fn worked(&self, id: &str) -> Result<bool> {
        let branch = rules::task_branch(id);
        let kept = match &self.work {
            Some(work) => work.dir(id).exists() || work.has(&branch)?,
            None => false,
        };
        Ok(kept || self.board.costs()?.contains_key(id))
    }

    /// Готовит рабочую копию задачи и её записи; начатую копию берёт как есть.
    fn copy(&mut self, is: &Issue) -> Result<()> {
        // С доски: `resume` мог поменять настройки у идущей очереди.
        if let Some(how) = self.board.note::<How>(how::KEY)? {
            self.heed(&how);
        }
        // До подготовки копии: создавая её, git уже запускает фильтры.
        self.seal_git(&is.id)?;
        self.seal_person(&is.id)?;
        self.freshen();
        if let Some(work) = &self.work {
            let lines = work.start(&is.id).context("рабочая копия задачи не создана")?;
            lines.iter().for_each(|line| self.say(Some(&is.id), line));
        }
        // Первая сессия новой работы: записанное о прежней не должно попасть в её отчёт.
        if !self.board.costs()?.contains_key(&is.id) {
            let alone = self.work.is_none().then_some(self.claude.project.as_path());
            bdvr::finish::anew(&self.board.checks(&is.id), alone)?;
        }
        digest::titled(&self.board, &is.id, &is.title)?;
        Ok(())
    }

    /// Запоминает приёмочные проверки до того, как начнут писать код.
    fn seal_checks(&self, id: &str) -> Result<()> {
        // Повторный запуск запомненного не заменяет — проверки могла поправить прежняя сессия.
        if self.sealed(id)?.is_none() {
            let checks = accept::list(&self.accept, &self.claude.project, id)?;
            self.board.put(&sealed_note(id), &Some(accept::prints(&checks)))?;
        }
        Ok(())
    }

    /// Проверка и слияние задачи с настройками, какие они сейчас.
    fn finish(&self, is: &Issue, agreed: Vec<String>, gate: Arc<Gate>) -> Result<Finish> {
        // Сроки — из записи доски: `resume` мог поменять их у идущей очереди.
        let how = self.board.note::<How>(how::KEY)?.unwrap_or_default();
        Ok(Finish {
            project: self.claude.project.clone(),
            work: self.work.clone(),
            issue: is.id.clone(),
            accept: self.accept.clone(),
            logs: self.board.checks(&is.id),
            agreed,
            accept_changes: how.accepts(),
            tests_later: self.board.note::<bool>(&untested_note(&is.id))?.unwrap_or(false),
            accept_later: how.tests_later(&self.target),
            sealed: self.sealed(&is.id)?,
            git: None,
            person: None,
            times: how.checks.into(),
            flow: how.flow,
            gate,
            by_person: None,
        })
    }

    fn hands(&self, is: &Issue, told: bool) -> Hands {
        Hands {
            claude: self.claude.clone(),
            tasks: self.tasks.clone(),
            issue: Some(is.id.clone()),
            name: is.id.clone(),
            news: self.news.0.clone(),
            board: Arc::clone(&self.proofs),
            epic: if is.parent.is_empty() { &is.id } else { &is.parent }.clone(),
            into: self.work.as_ref().map(|w| w.into.clone()).unwrap_or_default(),
            told,
        }
    }

    /// Запускает сессию задачи в её рабочей копии; начатую копию берёт как есть.
    pub(crate) fn start(
        &mut self,
        is: &Issue,
        level: Option<Level>,
        why: Option<&str>,
        raised: Option<Level>,
    ) -> Result<String> {
        // До выбора модели: он берётся из настроек, а `resume` мог поменять их у идущей очереди.
        self.copy(is)?;
        let (named, level) = self.picks.lifted(self.asked_for(is, raised), level, raised);
        let model = self.picks.model(named, level).map(str::to_owned);
        let known = || self.tasks.list().and_then(|all| self.brief(&is.id, &Forest::new(all)));
        // Без справки сессия прочтёт задачу сама: останавливать её из-за этого незачем.
        let brief = light::own_skill(&self.prompt).map(|_| known()).transpose().unwrap_or_else(|e| {
            self.say(Some(&is.id), &words::no_brief(&format!("{e:#}")));
            None
        });
        // Копия уже есть: файлы для сообщения берутся из неё, а не из папки человека.
        let Opening { prompt, texts, .. } = self.opening(is, brief);
        for (at, text) in texts {
            let written = at.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| fs::write(&at, text));
            written.with_context(|| format!("не записать {}", at.display()))?;
        }
        let prompt = why.map_or(prompt.clone(), |why| format!("{prompt}\n\n{why}"));
        let effort = rate::pinned(is, rate::EFFORT_PIN).or(self.effort.as_deref());
        let effort = self.picks.effort(effort, level).map(str::to_owned);
        self.seal_checks(&is.id)?;
        let mut advisor = self.picks.advisor(self.advisor.as_deref(), level, model.as_deref()).map(str::to_owned);
        if let Some(asked) = advisor.clone() {
            let taken = match self.advisors.get(&asked) {
                Some(taken) => *taken,
                None => {
                    let why = self.claude.refuses_advisor(&asked)?;
                    if let Some(why) = &why {
                        self.say(Some(&is.id), &words::no_advisor(why));
                    }
                    self.advisors.insert(asked, why.is_none());
                    why.is_none()
                }
            };
            if !taken {
                advisor = None;
            }
        }
        self.board.put(&untested_note(&is.id), &self.untested(is))?;
        self.claude.launch(is, &prompt, &self.rule, model.as_deref(), effort.as_deref(), advisor.as_deref())
    }

    pub(crate) fn show_first(&self, forest: &Forest, target: &Target) -> Result<ExitCode> {
        let set = forest.set(target).context("нет такой цели")?;
        for is in set.0.iter().filter_map(|r| forest.get(&r.id)) {
            if let Some(said) = words::sizing(is) {
                println!("{}: {said}", is.id);
            }
        }
        // Задачу без критериев очередь отложит, а начнёт со следующей.
        let bare = |id: &str| forest.get(id).is_some_and(rate::unspecified);
        let Some(is) = set.without(bare).next().and_then(|id| forest.get(id)) else {
            println!("готовых задач нет");
            for line in put_off(forest, target) {
                println!("{line}");
            }
            for row in set.0.iter().filter(|r| !r.closed) {
                let why = forest.hold(&row.id).map(|h| words::hold(&h)).unwrap_or_default();
                println!("⊘ {}  — {why}", row.id);
            }
            return Ok(ExitCode::from(WAITS));
        };
        let mut raised = self.board.raised()?;
        let gone = self.tasks.reclosed(&self.board, raised.keys())?;
        raised.retain(|id, _| !gone.contains(id));
        let raised = |id: &str| raised.get(id).map(|r| r.level);
        let plan = self.picks.planned(self.asked(), Level::of(is), raised(&is.id));
        let [model, effort, advisor] = [plan.model, plan.effort, plan.advisor].map(Option::flatten);
        let brief = light::own_skill(&self.prompt).map(|_| self.brief(&is.id, forest)).transpose();
        let brief = brief.unwrap_or_else(|e| {
            println!("{}", words::no_brief(&format!("{e:#}")));
            None
        });
        let size = brief.as_ref().map(String::len);
        let Opening { prompt, attached, .. } = self.opening(is, brief);
        let cmd = self.claude.launch_cmd(is, &prompt, &self.rule, model, effort, advisor)?;
        println!("{}", cmd.program);
        for a in &cmd.args {
            println!("  {a}");
        }
        for line in words::attached(size, &attached) {
            println!("{line}");
        }
        println!("{}", words::passed(&environ::passed(&cmd.command())));
        for is in set.0.iter().filter(|r| !r.closed).filter_map(|r| forest.get(&r.id)) {
            let (own, raised) = (Level::of(is), raised(&is.id));
            let unrated = !self.picks.rating && own.max(raised).is_none();
            println!("{}", words::planned(&is.id, self.picks.planned(self.asked(), own, raised), unrated));
        }
        Ok(ExitCode::SUCCESS)
    }
}

impl Memory for Real {
    fn start_over(&mut self, issue: &str) -> Result<()> {
        Past { board: &self.board, claude: &self.claude }.start_over(issue)?;
        self.sweep(Some(issue)).map(drop)
    }
}

impl World for Real {
    fn now(&self) -> Timestamp {
        Timestamp::now()
    }

    fn uptime(&self) -> Duration {
        // `Instant` во сне не идёт [замер 23.12.2026: macOS, `CLOCK_UPTIME_RAW`].
        static FROM: LazyLock<Instant> = LazyLock::new(Instant::now);
        FROM.elapsed()
    }

    fn sleep(&mut self, d: Duration) {
        // Тесты гоняют отладочную сборку, а почти всё их время уходило на это ожидание.
        std::thread::sleep(if cfg!(debug_assertions) { d / 10 } else { d });
        self.beat();
    }

    fn brief(&self, d: SignedDuration) -> SignedDuration {
        brief(d)
    }

    fn every(&self, d: SignedDuration) -> SignedDuration {
        if cfg!(debug_assertions) { d / 10 } else { d }
    }

    fn tasks(&mut self) -> Result<Vec<Issue>> {
        let tasks = self.tasks.list()?;
        // Метки оценки теперь в списке, а человек мог их и снять.
        self.rated.clear();
        Ok(tasks)
    }

    fn start_dolt(&mut self) -> Result<()> {
        self.tasks.start_dolt()
    }

    fn agents(&mut self) -> Result<Vec<Agent>> {
        // Прежняя сессия могла закончиться: её аккаунт спрашивать больше незачем.
        self.claude.away = self.board.away(&self.claude.account_dir())?;
        self.claude.agents()
    }

    fn size(&mut self, is: &Issue) {
        if Level::of(is).is_some() || self.unrated || !self.picks.rating || self.rated.contains_key(&is.id) {
            return;
        }
        match self.rate(&is.id) {
            Ok(rated) => {
                self.rated.insert(is.id.clone(), rated);
            }
            Err(e) => {
                self.unrated = true;
                self.say(None, &format!("{e:#}. {}", words::UNRATED));
            }
        }
    }

    fn split(&mut self, id: &str) -> Result<Parted> {
        let note = split_note(id);
        let was = self.board.note::<Cut>(&note)?;
        if was == Some(Cut::Over) {
            return Ok(Parted::Not);
        }
        let forest = Forest::new(self.tasks.list()?);
        // Метка деления без нашей записи — его ведёт человек.
        if was.is_none() && (forest.get(id).is_some_and(Issue::splitting) || self.worked(id)?) {
            return Ok(Parted::Not);
        }
        let (checks, tree) = (self.accept.clone(), self.claude.project.clone());
        let why = if was == Some(Cut::Undoing) {
            words::SPLIT_BROKEN.to_owned()
        } else {
            self.board.put(&note, &Cut::Going)?;
            let plan = split::plan(&forest, id, &merge::taken(&self.board)?);
            match plan.and_then(|plan| split::apply(&self.tasks, &checks, &tree, &plan)) {
                Ok(ids) => {
                    self.board.put(&note, &Cut::Over)?;
                    return Ok(Parted::Into(ids));
                }
                // Совет повторить команду — человеку, что её набрал, а не здесь.
                Err(e) => {
                    let said = e.chain().map(ToString::to_string).filter(|s| *s != words::split_half(id));
                    said.collect::<Vec<_>>().join(": ")
                }
            }
        };
        self.board.put(&note, &Cut::Undoing)?;
        let now = Forest::new(self.tasks.list().with_context(|| why.clone())?);
        // Отказала уже последняя команда или её запись: деление на деле кончено.
        if let Some(ids) = split::finished(&now, id) {
            self.board.put(&note, &Cut::Over)?;
            return Ok(Parted::Into(ids));
        }
        split::undo(&self.tasks, &checks, &tree, &now, id).with_context(|| why.clone())?;
        self.board.put(&note, &Cut::Over)?;
        Ok(Parted::Whole(why))
    }

    fn launch(&mut self, is: &Issue, raised: Option<Level>) -> Result<String> {
        self.end_trial(Some(&is.id));
        let (mut level, mut risky) = (Level::of(is), rate::risky(is));
        self.size(is);
        if let Some(rated) = self.rated.remove(&is.id) {
            level = level.or(Some(rated.level));
            risky |= rated.risky;
        }
        // Оценить не вышло — считаем обычной, а не отдаём модели аккаунта, которая бывает самой дорогой.
        if self.unrated || !self.picks.rating {
            level = level.or(Some(Level::Medium));
        }
        // Записанное только растёт, даже у открытой заново: метки мог поменять агент.
        self.board.put(&rate::level_note(&is.id), &level.max(self.begun(&is.id)))?;
        if risky {
            self.board.put(&rate::risk_note(&is.id), &"high")?;
        }
        self.start(is, level, None, raised)
    }

    fn renew(
        &mut self,
        is: &Issue,
        old: &str,
        words: &Words,
        flaw: Option<&Flaw>,
        raised: Option<&Raise>,
    ) -> Result<String> {
        self.end_trial(Some(&is.id));
        let tips = self.work.as_ref().map(|w| w.tips(&is.id)).transpose()?;
        let range = tips.as_ref().map(|t| (t.into.as_str(), t.task.as_str()));
        // Журнал мог ещё не читаться; после `retire` его уже не будет.
        self.pulse(old);
        let ready = |r: Report| r.status == report::Status::Ready;
        let handed = self.journals.get(old).is_some_and(|(_, journal)| journal.handed())
            || handed_in(&self.board, &is.id)?.is_some_and(ready);
        let mut why = words::renew(&is.id, range, words, flaw, handed);
        if let Some(raise) = raised.filter(|r| r.from == old) {
            why = format!("{why}\n\n{}", words::tried(&raise.tried));
        }
        // Метку мог снять агент: новая сессия не слабее прежней.
        let level = Level::of(is).max(self.begun(&is.id));
        // Две сессии правили бы одну рабочую копию: новая — только после конца прежней.
        self.retire(old)?;
        // Для неё задача кончилась: дальше считается новая.
        measure(&self.board, &self.claude, old, Some(Timestamp::now()))?;
        self.start(is, level, Some(&why), raised.map(|r| r.level))
    }

    fn landed(&mut self, issue: &str) -> Result<bool> {
        // Проверка ещё идёт: задачу она уже закрыла, а ветку, может, уже убрала. Чем кончилось —
        // скажет сама.
        if self.checking.contains(issue) {
            return Ok(true);
        }
        self.work.as_ref().map_or(Ok(true), |w| w.landed(issue))
    }

    fn merge(&mut self, issue: &str, stirred: bool) {
        if let Some(gate) = self.gates.get(issue) {
            gate.open(stirred);
        }
    }

    fn drop_check(&mut self, issue: &str) {
        if let Some(gate) = self.gates.get(issue) {
            gate.drop_check();
        }
    }

    fn changed(&mut self, issue: &str) -> Result<bool> {
        let Some(seen) = self.gates.get(issue).and_then(|g| g.seen()) else { return Ok(false) };
        let Some(work) = &self.work else { return Ok(false) };
        // Как у самой проверки: иначе фильтры, на которые человек согласился недавно, молчали бы и
        // файлы под ними казались бы изменёнными.
        let agreed = self.board.note::<Prints>(GIT)?.map(Arc::new);
        Work { agreed, ..work.clone() }.moved(issue, &seen)
    }

    fn prepare(&mut self, is: &Issue) -> Result<()> {
        self.copy(is)?;
        self.seal_checks(&is.id)?;
        self.board.put(&untested_note(&is.id), &self.untested(is))?;
        if let Some(work) = &self.work {
            self.say(Some(&is.id), &words::yours(&work.dir(&is.id).display().to_string()));
        }
        Ok(())
    }

    fn saved(&mut self, issue: &str) -> Option<(u64, bool)> {
        // Не прочиталось сейчас — прочтётся через шаг: человек мог как раз коммитить.
        self.work.as_ref()?.saved(issue).ok().flatten()
    }

    fn trial(&mut self, is: &Issue) {
        self.end_trial(None);
        let stop = Arc::new(AtomicBool::new(false));
        let (turn, news, hands, halt) =
            (Arc::clone(&self.turn), self.news.0.clone(), self.hands(is, false), Arc::clone(&stop));
        let (finish, issue) = (self.finish(is, Vec::new(), Arc::default()), is.id.clone());
        let path = config::person(&self.claude.home);
        let thread = thread::spawn(move || {
            let run = || -> Result<Tried> {
                let mut finish = finish?;
                // Не `lock`: пока соседняя проверка держит очередь, этот поток не прервать.
                let _turn = loop {
                    if halt.load(Ordering::SeqCst) {
                        return Ok(None);
                    }
                    match turn.try_lock() {
                        Ok(turn) => break turn,
                        Err(TryLockError::Poisoned(turn)) => break turn.into_inner(),
                        Err(TryLockError::WouldBlock) => thread::sleep(TURN_EVERY),
                    }
                };
                finish.git = hands.prints()?.or_else(|| Some(Prints::new()));
                finish.person = Some(hands.person(&path)?);
                finish.trial(&halt, &hands).map(Some)
            };
            let result = panic::catch_unwind(AssertUnwindSafe(run))
                .unwrap_or_else(|_| Ok(Some((None, "проверка упала сама".into()))))
                .unwrap_or_else(|e| Some((None, format!("{e:#}"))));
            let result = result.filter(|_| !halt.load(Ordering::SeqCst));
            let _ = news.send(News::Tried { issue, result });
        });
        self.trial = Some(Trial { issue: is.id.clone(), stop, thread: Some(thread) });
    }

    fn tried(&mut self) -> Vec<(String, Tried)> {
        std::mem::take(&mut self.tried)
    }

    fn check(&mut self, is: &Issue, agreed: Vec<String>, hold: bool, mine: bool) {
        if !self.checking.insert(is.id.clone()) {
            return;
        }
        // Сданное важнее сохранённого: проверки идут по одной.
        self.end_trial(None);
        let gate = Arc::new(if hold { Gate::shut() } else { Gate::default() });
        self.gates.insert(is.id.clone(), Arc::clone(&gate));
        // Журнал проверок безопасности переписывается по кругу и конца долгой задачи может не дождаться.
        let runs = self.board.runs(Timestamp::UNIX_EPOCH).unwrap_or_default();
        if let Some(run) = runs.iter().rfind(|r| r.issue == is.id && !r.side()) {
            let _ = secured(&self.board, &self.claude, &run.session);
        }
        // Не прочиталось — не вливать: иначе сверять было бы не с чем.
        let mut finish = match self.finish(is, agreed, gate) {
            Ok(finish) => finish,
            Err(e) => {
                let flaw = Flaw::Failed { error: format!("{e:#}") };
                let _ = self.news.0.send(News::Done { issue: is.id.clone(), result: Err(flaw) });
                return;
            }
        };
        let told = mine || self.board.queue().ok().flatten().is_some_and(|q| q.handed.contains(&is.id));
        finish.by_person = mine.then(|| is.title.clone());
        let (turn, news, hands) = (Arc::clone(&self.turn), self.news.0.clone(), self.hands(is, told));
        let path = config::person(&self.claude.home);
        thread::spawn(move || {
            // Поток другой проверки мог упасть: её беда — не наша.
            let wait_turn = || turn.lock().unwrap_or_else(PoisonError::into_inner);
            // Только со своей очередью: пока её ждали, человек мог согласиться на новые в соседней задаче.
            let prints = || hands.prints();
            let person = || hands.person(&path);
            let mut ahead = None;
            if finish.gate.is_shut() && finish.starts_early() {
                let _turn = wait_turn();
                // Не прочитались или их нет — скажет об этом само слияние.
                if let (Ok(Some(git)), Ok(person)) = (prints(), person()) {
                    finish.git = Some(git);
                    finish.person = Some(person);
                    let early = panic::catch_unwind(AssertUnwindSafe(|| finish.ahead(&hands)));
                    ahead = early.unwrap_or_default();
                }
            }
            // Разрешения ждут, не занимая очереди: соседней задаче она нужна сейчас.
            finish.gate.wait();
            let _turn = wait_turn();
            let (git, person) = (prints(), person());
            let run = panic::catch_unwind(AssertUnwindSafe(|| {
                // Запись снимают, начиная задачу. Нет её — сверять не с чем, и решает человек.
                if finish.work.is_some() && git.as_ref().is_ok_and(Option::is_none) {
                    hands.say(words::GIT_UNSEALED);
                }
                finish.git = git?.or_else(|| finish.work.is_some().then(Prints::new));
                finish.person = Some(person?);
                finish.run(ahead, &hands)
            }));
            let result =
                run.unwrap_or_else(|_| Err(Flaw::Failed { error: "проверка упала сама".into() }));
            let _ = news.send(News::Done { issue: finish.issue, result });
        });
    }

    fn checked(&mut self) -> Vec<(String, Result<(), Flaw>)> {
        let mut done = Vec::new();
        while let Ok(news) = self.news.1.try_recv() {
            match news {
                News::Said { issue, text } => self.say(issue.as_deref(), &text),
                News::Call(why) => self.calls.push(why),
                News::Phase { issue, at, phase } => self.phase(&issue, at, phase),
                News::Stage { name, at, stage } => self.stage(&name, at, stage),
                News::Reviewed { name, spend } => {
                    if let Err(e) = self.board.reviewed(&name, spend, Timestamp::now()) {
                        self.say(None, &format!("{e:#}"));
                    }
                }
                News::Planned { issue, spend, result } => {
                    if let Err(e) = self.board.planned(&issue, spend, Timestamp::now()) {
                        self.say(Some(&issue), &format!("цена плана не записана: {e:#}"));
                    }
                    self.planned.push((issue, result));
                }
                News::Tried { issue, result } => self.tried.push((issue, result)),
                News::Whole(result) => {
                    // Прогон отвечает о вершине на свой конец, а она та же, что сейчас.
                    let tip = self.work.as_ref().and_then(|w| w.tip().ok());
                    self.whole = Final::Over(Box::new(result), tip);
                }
                News::Done { issue, result } => {
                    self.checking.remove(&issue);
                    self.gates.remove(&issue);
                    done.push((issue, result));
                }
            }
        }
        done
    }

    fn plan(&mut self, is: &Issue, before: &Plan) {
        let (claude, stop, news) = (self.claude.clone(), self.usage.stop.clone(), self.news.0.clone());
        let (issue, prompt) = (is.id.clone(), plan::prompt(is, before));
        self.usage.others.retain(|t| !t.is_finished());
        self.usage.others.push(thread::spawn(move || {
            let question =
                Question { prompt, schema: plan::SCHEMA, model: plan::MODEL, effort: plan::EFFORT, stranger: None };
            let (spend, answer) = match claude.ask_unless(&question, &stop) {
                Ok(reply) => (reply.spend, reply.answer.map_err(anyhow::Error::msg)),
                Err(e) => (Spend::default(), Err(e)),
            };
            let result = answer.and_then(plan::parse).map_err(|e| format!("{e:#}"));
            let _ = news.send(News::Planned { issue, spend, result });
        }));
    }

    fn planned(&mut self) -> Vec<(String, Result<Vec<String>, String>)> {
        std::mem::take(&mut self.planned)
    }

    fn calls(&mut self) -> Vec<String> {
        std::mem::take(&mut self.calls)
    }

    fn end(&mut self, may_start: bool) -> End {
        // Без общей ветки целое — это папка человека: проверка и ревью в ней за ним.
        let Some(work) = self.work.clone() else { return End::Done };
        if !may_start && self.whole.repeats(|| work.tip().ok()) {
            if let Err(e) = self.hold_landing(Some(words::HELD_ON_PAUSE.to_owned())) {
                self.say(None, &words::landing_unwritten(&format!("{e:#}")));
            }
            return End::Held;
        }
        let first = match &self.whole {
            Final::Over(whole, _) => match whole.as_ref() {
                Ok(Whole::Read { .. }) => true,
                Ok(Whole::Own { handed, .. }) => handed.is_first(),
                _ => false,
            },
            _ => false,
        };
        let next = match std::mem::take(&mut self.whole) {
            Final::Ahead => self.start_whole(work),
            Final::Goes => {
                self.whole = Final::Goes;
                Ok(End::Running)
            }
            Final::Later(at) if Timestamp::now() < at => {
                self.whole = Final::Later(at);
                Ok(End::Running)
            }
            Final::Later(_) => self.start_whole(work),
            // Пока он шёл, влили ещё задачу: его ответ — о прежнем коде.
            over if over.repeats(|| work.tip().ok()) => {
                self.say(None, "после полного прогона общую ветку сдвинули: проверяю заново");
                self.start_whole(work)
            }
            Final::Over(whole, _) => (*whole).and_then(|w| self.finish_whole(w)),
        };
        let first = first && next.is_ok();
        let end = next.unwrap_or_else(|e| End::Stuck(format!("{e:#}")));
        // Готовую запись стирает только точный ответ: не вышло его узнать — окно пусть лучше спросит лишний раз, чем вольёт
        // без спроса.
        let kept = match &end {
            End::Stuck(why) => self.hold_landing((!first).then(|| why.clone())),
            End::Done => digest::set_landing(&self.board, None).and_then(|()| digest::refuse(&self.board, None)),
            End::More => self.drop_landing(),
            End::Running | End::Held => Ok(()),
        };
        if let Err(e) = kept {
            self.say(None, &words::landing_unwritten(&format!("{e:#}")));
        }
        end
    }

    fn chosen(&self, is: &Issue, session: &str) -> Option<String> {
        let level = Level::of(is).max(self.begun(&is.id));
        let real = self.journals.get(session).map_or("", |(_, journal)| journal.model());
        self.picks.chosen(self.asked_for(is, self.begun(&is.id)), level, real).map(str::to_owned)
    }

    fn model(&self, is: &Issue, raised: Option<Level>) -> Option<String> {
        let rated = || self.rated.get(&is.id).map(|r| r.level).or(self.unrated.then_some(Level::Medium));
        let own = self.picks.level(is).or_else(rated);
        let (named, level) = self.picks.lifted(self.asked_for(is, raised), own, raised);
        self.picks.model(named, level).map(str::to_owned)
    }

    fn wake(&mut self, issue: &str, session: &str, words: &Words) -> Result<String> {
        self.end_trial(Some(issue));
        self.claude.wake(session, &words::wake(issue, words))
    }

    fn started(&mut self, issue: &str, session: &str) -> Result<()> {
        // Раньше записи о сессии: без аккаунта следующая очередь искала бы её у себя.
        self.board.lives(session, &self.claude.of(session).account_dir())?;
        self.board.started(session, issue, Timestamp::now())
    }

    fn former(&mut self, since: Timestamp) -> Result<HashMap<String, (String, Timestamp)>> {
        let runs = self.board.runs(Timestamp::UNIX_EPOCH)?;
        let mut last = HashMap::new();
        for r in runs.into_iter().filter(|r| !r.side()) {
            last.insert(r.issue.clone(), r);
        }
        // Рабочую копию убирают после слияния: без неё сдавать нечего.
        let left = |issue: &str| self.work.as_ref().is_none_or(|w| w.dir(issue).exists());
        let open = last.into_values().filter(|r| r.ended.is_none() && r.started < since && left(&r.issue));
        let mut open: HashMap<_, _> = open.map(|r| (r.issue, (r.session, r.started))).collect();
        // Закрытую с тех пор сессия сдавала в прежней жизни: открытую снова начинают заново.
        let ids: Vec<String> = open.keys().cloned().collect();
        for id in self.tasks.reclosed(&self.board, &ids)? {
            open.remove(&id);
        }
        Ok(open)
    }

    fn away(&self) -> HashSet<String> {
        self.claude.away.iter().map(|a| a.session.clone()).collect()
    }

    fn pulse(&mut self, session: &str) -> Option<Pulse> {
        if !self.journals.contains_key(session) {
            let full = self.claude.full_id(session)?;
            self.journals.insert(session.to_owned(), (full, Journal::default()));
        }
        let (full, journal) = self.journals.get_mut(session)?;
        journal.read(&self.claude.of(session).account_dir(), full);
        let pulse = journal.pulse_after(stop::read(self.board.dir(), full).as_ref())?;
        // Пределы расходов считаются по доске, а итог сессии записывается только в её конце.
        // Ключ — обе цены: у модели не из прайса `micros` всегда ноль, а растёт `guessed`.
        let cost = (pulse.micros, pulse.guessed);
        if self.priced.get(session) != Some(&cost)
            && self.board.measured(session, &Total::from(&*journal), None).is_ok()
        {
            self.priced.insert(session.to_owned(), cost);
        }
        Some(pulse)
    }

    fn spent(&mut self, since: Timestamp) -> Result<u64> {
        self.board.spent(since)
    }

    fn costs(&mut self) -> Result<HashMap<String, Vec<(String, Cost)>>> {
        self.board.costs()
    }

    fn delays(&mut self, delays: &[Delay]) -> Result<()> {
        self.board.save_delays(delays)
    }

    fn last_limits(&mut self) -> Option<Limits> {
        let (at, limits) = config::reading(&self.claude.home, &self.claude.account_dir())?;
        // `status` показывает то, по чему очередь решает; не записалось — ей это не мешает.
        let _ = self.board.put(LIMITS, &(at, &limits));
        let _ = digest::week_read(&self.board, at, &self.claude.account_dir().to_string_lossy(), &limits);
        Some(limits)
    }

    fn ask_limits(&mut self) {
        let (claude, stop, turn) = (self.claude.clone(), self.usage.stop.clone(), self.usage.turn.clone());
        self.usage.reading = Some(thread::spawn(move || {
            let _turn = turn.lock().unwrap_or_else(PoisonError::into_inner);
            let now = Timestamp::now();
            (now, claude.limits(now, &stop))
        }));
    }

    fn limits(&mut self) -> Option<Result<Limits>> {
        let reading = self.usage.reading.take_if(|r| r.is_finished())?;
        let Ok((at, answer)) = reading.join() else { return Some(Err(anyhow!("чтение упало само"))) };
        Some(answer.and_then(|limits| {
            self.board.put(LIMITS, &(at, &limits))?;
            digest::week_read(&self.board, at, &self.claude.account_dir().to_string_lossy(), &limits)?;
            // Только для `bdvr config`: не записалось — очереди это не мешает.
            let _ = config::remember_reading(&self.claude.home, &self.claude.account_dir(), at, &limits);
            Ok(limits)
        }))
    }

    fn spare(&mut self, issue: Option<&str>, model: Option<&str>, week_limit: u32) {
        let claude = self.claude.clone();
        let (stop, turn) = (self.usage.stop.clone(), self.usage.turn.clone());
        let (issue, model) = (issue.map(str::to_owned), model.map(str::to_owned));
        let news = self.news.0.clone();
        self.usage.others.retain(|t| !t.is_finished());
        self.usage.others.push(thread::spawn(move || {
            let (layers, _) = config::layers(&claude.home, &claude.project);
            let own = claude.account_dir();
            let others =
                settings::accounts(&layers, &claude.home).into_iter().filter(|a| a.dir != own && a.dir.is_dir());
            let names: Vec<String> = others
                .filter(|a| {
                    let other =
                        Claude { account: claude::account_of(Some(a.dir.clone()), &claude.home), ..claude.clone() };
                    let _turn = turn.lock().unwrap_or_else(PoisonError::into_inner);
                    let now = Timestamp::now();
                    other.limits(now, &stop).is_ok_and(|limits| {
                        let _ = config::remember_reading(&claude.home, &a.dir, now, &limits);
                        limits.verdict(model.as_deref(), week_limit, false, now).block.is_none()
                    })
                })
                .map(|a| a.name)
                .collect();
            if !names.is_empty() {
                let _ = news.send(News::Said { issue, text: words::spare(&names) });
            }
        }));
    }

    fn question(&mut self, issue: &str) -> Result<Option<String>> {
        self.tasks.question(issue)
    }

    fn report(&mut self, issue: &str) -> Option<Report> {
        // Не прочиталось — остаётся слово READY в журнале.
        self.board.note(&report::note(issue)).ok().flatten()
    }

    fn touched(&mut self, is: &Issue) -> Result<kinds::Past> {
        let risk = self.board.note::<String>(&rate::risk_note(&is.id))?;
        let git = self.board.note::<Prints>(GIT)?;
        Ok(kinds::Past {
            begun: self.board.note::<Option<Level>>(&rate::level_note(&is.id))?.flatten(),
            // Метку агент мог снять.
            risky: risk.is_some_and(|risk| risk != "low"),
            touched: Finish { git, ..self.finish(is, Vec::new(), Arc::default())? }.so_far()?,
        })
    }

    fn answer(&mut self, issue: &str, text: &str) -> Result<()> {
        self.tasks.answer(issue, text)
    }

    fn demands(&mut self) -> Result<Vec<(i64, Demand)>> {
        self.board.demands()
    }

    fn settle(&mut self, demand: i64) -> Result<()> {
        self.board.settle(demand)
    }

    fn dropped_before(&mut self) -> Result<BTreeSet<String>> {
        self.board.dropped()
    }

    fn forget_dropped(&mut self, issue: &str) -> Result<()> {
        self.board.take_dropped(&[issue.to_owned()].into())
    }

    fn finished(&mut self, issue: &str, session: Option<&str>) -> Result<()> {
        if let Some(session) = session {
            measure(&self.board, &self.claude, session, Some(Timestamp::now()))?;
        }
        self.done(issue, session)
    }

    fn retire(&mut self, session: &str) -> Result<()> {
        measure(&self.board, &self.claude, session, None)?;
        self.journals.remove(session);
        self.claude.stop(session)
    }

    fn interrupted(&self) -> bool {
        // Без папки проекта вести нечего, а сама она не вернётся: очередь жила бы так сутками.
        self.signal.load(Ordering::SeqCst) || clean::vanished(&self.claude.project)
    }

    fn replaced(&self) -> bool {
        self.board.replaced()
    }

    fn keep_awake(&mut self, on: bool) {
        if on && self.awake.is_none() {
            // -w: закончится вместе с нами, даже если нас убьют. Не запустился — просто уснём.
            let pid = process::id().to_string();
            self.awake = process::Command::new("caffeinate").args(["-i", "-w", &pid]).stdin(Stdio::null()).spawn().ok();
        } else if !on && let Some(mut child) = self.awake.take() {
            // Мог закончиться и сам.
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn guarded(&mut self, agent: &Agent) -> Result<bool> {
        // Без процесса сессии нет и проверки.
        agent.pid.map_or(Ok(false), |pid| proc::under(pid, light::GUARD))
    }

    fn running(&mut self, agent: &Agent) -> Result<bool> {
        let pid = agent.pid.context("у занятой сессии нет процесса")?;
        proc::under(pid, claude::COMMAND_MARK)
    }

    fn overloaded(&mut self) -> Option<Strain> {
        machine::overloaded()
    }

    fn habits(&self) -> Habits {
        // С доски, как и своя команда уведомлений: `resume` меняет их у идущей очереди.
        self.board.note::<How>(how::KEY).ok().flatten().map(|how| how.habits).unwrap_or_default()
    }

    fn on_battery(&mut self) -> Option<bool> {
        machine::on_battery()
    }

    fn asks_to_land(&self) -> bool {
        digest::landing(&self.board).ok().flatten().is_some_and(|held| held.why.is_none())
    }

    fn morning(&mut self) {
        // Настройки лежат в файлах: чаще минуты их читать незачем.
        if self.looked.is_some_and(|at| at.elapsed() < Duration::from_secs(60)) {
            return;
        }
        self.looked = Some(Instant::now());
        if let Err(e) = tell_morning(&self.board, &self.claude.home, &self.claude.project, Timestamp::now()) {
            self.say(None, &words::not_called(&format!("{e:#}")));
        }
    }

    fn free_space(&mut self) -> Option<u64> {
        self.work.as_ref().and_then(|_| machine::free(&self.claude.project))
    }

    fn save(&mut self, queue: &Queue) -> Result<()> {
        summary::track(&self.board, queue, Timestamp::now())?;
        self.tasks.mark_closures(&self.board, &queue.remembered())?;
        self.board.save(queue)
    }

    fn call(&mut self, issue: Option<&str>, why: &str) -> Result<()> {
        if self.quiet {
            return Ok(());
        }
        // С доски: `resume` мог поменять ключ у идущей очереди, а новой сессии до вызова может и не быть.
        let own = self.board.note::<How>(how::KEY).map(|how| how.unwrap_or_default().call_command);
        let home = &self.claude.home;
        let system = (!issue.is_some_and(|issue| self.told_by_window(issue))).then_some(notify::SYSTEM);
        notify::send(system, home, &self.claude.project, own, issue, why)
    }

    fn wrote(&mut self, session: &str) -> Option<Timestamp> {
        self.journals.get(session)?.1.active()
    }

    fn phase(&mut self, issue: &str, at: Timestamp, phase: Phase) {
        let key = spans::note(issue);
        let kept = self.board.note::<Vec<Mark>>(&key).and_then(|marks| {
            let mut marks = marks.unwrap_or_default();
            if spans::push(&mut marks, at, phase) { self.board.put(&key, &marks) } else { Ok(()) }
        });
        // Без отметки пропадёт только разбор времени: работу это не останавливает.
        if let Err(e) = kept {
            eprintln!("{e:#}");
        }
    }

    fn slept(&mut self, from: Timestamp, to: Timestamp) {
        let kept = self.board.note::<Vec<Sleep>>(spans::SLEEPS).and_then(|sleeps| {
            let mut sleeps = sleeps.unwrap_or_default();
            sleeps.push((from, to));
            self.board.put(spans::SLEEPS, &sleeps)
        });
        if let Err(e) = kept {
            eprintln!("{e:#}");
        }
    }

    fn decided(&mut self, one: Decided) {
        // Через ту же связь, что и проверки: две связи разом потеряли бы одну из записей.
        let kept = decided::add(&self.proofs.lock().unwrap_or_else(PoisonError::into_inner), one);
        if let Err(e) = kept {
            self.say(None, &words::not_kept(&format!("{e:#}")));
        }
    }

    fn say(&mut self, issue: Option<&str>, text: &str) {
        let now = Timestamp::now();
        let about = issue.map(|i| format!("{i}: ")).unwrap_or_default();
        println!("{} {about}{}", now.to_zoned_datetime(TimeZone::system()).strftime("%H:%M:%S"), plain(text));
        // Не записалось событие — не повод останавливать работу.
        if let Err(e) = self.board.tell(now, issue, text) {
            eprintln!("{e:#}");
        }
    }
}

impl Real {
    fn stage(&mut self, name: &str, at: Timestamp, stage: Option<Stage>) {
        let key = spans::stages(name);
        let kept = self.board.note::<Vec<(Timestamp, Option<Stage>)>>(&key).and_then(|marks| {
            let mut marks = marks.unwrap_or_default();
            if marks.last().is_some_and(|m| m.1 == stage) {
                return Ok(());
            }
            marks.push((at, stage));
            self.board.put(&key, &marks)
        });
        // Как и с отметками задач: пропадёт только разбор времени.
        if let Err(e) = kept {
            eprintln!("{e:#}");
        }
    }
}

/// Задачи, которые закрывали после того, как очередь о них записала: среди тех, чей расход ещё
/// в счёт, и названных в `more`. Сделанных очередью среди них нет, и bd о них не спрашивают.
fn reclosed<'a>(tasks: &Door, board: &Board, more: impl IntoIterator<Item = &'a String>) -> Result<BTreeSet<String>> {
    let spent = board.costs()?;
    let mut all: BTreeSet<String> = spent.into_keys().collect();
    all.extend(more.into_iter().cloned());
    tasks.reclosed(board, &all)
}

/// То, что [`driver::start_over`] стирает вне очереди.
pub(crate) struct Past<'a> {
    pub(crate) board: &'a Board,
    pub(crate) claude: &'a Claude,
}

impl Past<'_> {
    fn handed(&self, session: &str) -> bool {
        let Some(full) = self.claude.full_id(session) else { return false };
        let mut journal = Journal::default();
        journal.read(&self.claude.of(session).account_dir(), &full);
        driver::handed(journal.pulse_after(stop::read(self.board.dir(), &full).as_ref()))
    }
}

impl Memory for Past<'_> {
    fn start_over(&mut self, issue: &str) -> Result<()> {
        let now = Timestamp::now();
        let mut runs = self.board.runs(Timestamp::UNIX_EPOCH)?;
        runs.retain(|r| r.issue == issue && !r.side());
        if !runs.is_empty() {
            // Законченная, но не остановленная стала бы «чужой», и задачу отложили бы вместо новой сессии.
            let listed = self.claude.all_agents()?;
            let own = runs.iter().map(|r| r.session.as_str()).collect();
            for session in sessions::ended(&listed, &own, |s| self.handed(s)) {
                self.claude.stop(session)?;
            }
        }
        // Прежнее READY открытую снова не закрывает.
        for r in runs.iter().filter(|r| r.ended.is_none()) {
            measure(self.board, self.claude, &r.session, Some(now))?;
        }
        self.board.start_over(issue, now)
    }
}

fn adopt(project: &Path, how: &How, target: &Target) -> Result<Vec<String>> {
    let Some(base) = rules::base_branch(how, target) else { return Ok(Vec::new()) };
    let mut names = vec![base.as_str()];
    names.extend(urgent(Some(&base), &how.flow));
    let work = Work::at(project);
    let mut said = Vec::new();
    for name in names {
        said.extend(remote::adopt(&work, name)?.map(|from| words::branch_made(name, &from)));
    }
    Ok(said)
}

/// Куда ещё нужно срочное исправление: оно вливается прямо в ветку выпусков, а нужно и там, где идёт вся работа.
/// `None` — это обычная работа.
fn urgent<'a>(base: Option<&str>, flow: &'a Flow) -> Option<&'a str> {
    let usual = flow.main();
    (base.is_some() && base == flow.release.as_deref() && base != Some(usual)).then_some(usual)
}

fn also(work: &Work, flow: &Flow) -> Result<Option<String>> {
    let Some(usual) = urgent(work.base.as_deref(), flow) else { return Ok(None) };
    Ok(if work.has(usual)? || remote::offers(work, usual)?.is_some() { Some(usual.to_owned()) } else { None })
}

fn branches(work: &Work, flow: &Flow) -> Result<String> {
    Ok(words::branches(flow, &work.into, work.base.as_deref(), also(work, flow)?.as_deref()))
}

#[expect(clippy::too_many_arguments, reason = "поля команды, как их разобрал clap")]
pub(crate) fn start(
    root: &Path,
    home: &Path,
    project: &Path,
    issues: Vec<String>,
    target: TargetArgs,
    how: Asked,
    budget: Budget,
    dry_run: bool,
    detach: bool,
    woken: Option<Timestamp>,
) -> Result<ExitCode> {
    let tasks = Door::of(home, project)?;
    let mut forest = Forest::new(tasks.list()?);
    let (mut add, mut said, mut held) = (Vec::new(), Vec::new(), Vec::new());
    let target = if issues.is_empty() {
        target.resolve(&forest)?
    } else {
        let run = group::gather(&forest, &issues)?;
        (add, forest) = (run.add, run.forest);
        let target = Target::Group(run.name);
        let rows = forest.set(&target).unwrap_or_default().0;
        let ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
        said.push(words::run_group(target.name(), &ids));
        held = run.held;
        target
    };
    let flagged = how.accept_changes.is_some();
    let named = how.parallel.is_some();
    let (mut how, budget, settings, read) = how.settle(home, project, budget)?;
    // Файл настроек могли поменять, пока читались задачи: очередь пойдёт туда, откуда они прочитаны.
    how.store = tasks.kind();
    if let Target::Epic(top) = &target
        && let Some(said) = deferred_epic(&forest, top)
    {
        bail!(said);
    }
    if !dry_run {
        said.extend(adopt(project, &how, &target)?);
    }
    let mut world = Real::new(project, home, Board::open(root, project)?, &how, &target)?;
    if let Some(work) = &world.work
        && let Some(usual) = urgent(work.base.as_deref(), &how.flow)
        && also(work, &how.flow)?.is_none()
    {
        said.push(words::urgent_alone(work.base.as_deref().unwrap_or_default(), usual));
    }
    let drift = skill_check(&world)?;
    // Сданную прежней очередью работу новая возьмёт, хоть задача и в работе.
    let former = world.former(Timestamp::now())?;
    let handed: HashSet<&str> = forest
        .issues()
        .filter(|x| x.status == Status::InProgress)
        .map(|x| x.id.as_str())
        .filter(|id| former.get(*id).is_some_and(|(s, _)| world.pulse(s).is_some_and(|p| p.ready)))
        .collect();
    let stuck = forest.stuck(&target, &|id| handed.contains(id));
    for (id, why) in &held {
        // Что назовут строки о застрявших, здесь не повторяется.
        let told = stuck
            .iter()
            .any(|s| s.id == *id || matches!(why, Hold::Waits(_) | Hold::ParentWaits(..)) && s.waiting.contains(id));
        if !told && !(matches!(why, Hold::Working) && handed.contains(id.as_str())) {
            said.push(words::run_held(id, why));
        }
    }
    let again: &[String] = if dry_run { &issues } else { &[] };
    said.extend(stuck.iter().map(|s| words::run_stuck(s, &target, again)));
    if how.session.tests_later && !how.tests_later(&target) {
        said.push(words::TESTS_NOW.to_owned());
    }
    if dry_run {
        said.iter().for_each(|line| println!("{}", plain(line)));
        if let Some(line) = &drift {
            println!("{line}");
        }
        let code = world.show_first(&forest, &target)?;
        if (how.parallel > 1 || how.ahead) && !how.no_branch {
            show_clashes(&forest, &target);
        }
        println!("{}", words::limits(how.cap, how.cap_tokens, how.cap_tokens_bug, budget.budget, budget.day_budget));
        println!("{}", words::review_plan(&how.review, how.no_review, how.no_branch));
        if let Some(work) = &world.work {
            println!("{}", branches(work, &how.flow)?);
        }
        settings.iter().for_each(|line| println!("{line}"));
        return Ok(code);
    }
    let lock = world.board.lock()?;
    world.board.remember_program(&std::env::current_exe()?)?;
    ensure!(world.board.queue()?.is_none(), "очередь уже есть: bdvr resume продолжит её, bdvr stop забудет");
    if let Some(line) = &drift {
        world.say(None, line);
    }
    // Метки пишутся, только когда очередь точно начнётся: замок взят, другой очереди нет.
    for id in &add {
        tasks.label(id, &group::label(target.name()))?;
    }
    said.iter().for_each(|line| world.say(None, line));
    // Об отправке на сервер и об остановке перед слиянием человек узнаёт сразу, а не утром.
    if let Some(work) = world.work.clone().filter(|_| how.flow.online() || how.flow.land != Land::Auto) {
        let line = branches(&work, &how.flow)?;
        world.say(None, &line);
    }
    // Назначенное из окна для этой же цели берём сейчас; названное флагом новее.
    let plan = world.board.plan()?.filter(|p| p.target == target);
    if let Some(plan) = &plan {
        how.parallel = if named { how.parallel } else { plan.parallel };
        if !flagged {
            world.board.put(how::CALL, &Some(plan.accept))?;
            world.board.put(how::ALWAYS, &plan.always)?;
        }
    }
    // Флаг — более новое слово, чем выбор в окне.
    if flagged {
        world.board.put(how::CALL, &None::<bool>)?;
        world.board.put(how::ALWAYS, &false)?;
    } else {
        how.called = world.board.note::<Option<bool>>(how::CALL)?.flatten();
        how.always = world.board.note::<bool>(how::ALWAYS)?.unwrap_or_default();
        how.follow(&config::applied(home, project).0);
    }
    how.chosen_rules = world.board.note::<Option<Rules>>(how::RULES)?.flatten();
    how.settle_rules(&config::applied(home, project).0).iter().for_each(|line| world.say(None, line));
    world.board.put(how::KEY, &how)?;
    how::keep_loaded(&world.board, &read, true)?;
    let mut big = oversized(&forest, &target);
    // Остальных очередь поделит сама, а ту, на которую запущена, — нет.
    big.retain(|(id, _)| !how.patience.split || *id == target.name());
    if !big.is_empty() {
        world.say(None, &words::oversized_list(&big));
    }
    // Человек сам назвал цель: убранное когда-то из другой очереди эта берёт. Начатая без него — нет.
    let inside = forest.ids(&target);
    let dropped = if woken.is_some() { world.board.dropped()? } else { BTreeSet::new() };
    let mut queue = Queue::new(target, Timestamp::now());
    queue.dropped = dropped.intersection(&inside).cloned().collect();
    queue.begin = woken;
    let mut raised = world.board.raised()?;
    let gone = reclosed(&world.tasks, &world.board, raised.keys())?;
    // Модель, названная теперь при запуске или в настройке уровня сильнее подъёма, отменяет его:
    // слова о нём называли бы не ту, на которой идёт задача.
    raised.retain(|id, r| {
        let own = forest.get(id).and_then(Level::of);
        world.picks.lifted(world.model.as_deref(), own, Some(r.level)).0 == Some(r.level.model())
    });
    queue.inherit(raised, world.board.unreviewed()?, &forest);
    (queue.always, queue.rules, queue.kept) = (how.always, how.rules.clone(), how.project_rules.clone());
    queue.budget = budget.budget.map(driver::micros);
    queue.day_budget = budget.day_budget.map(driver::micros);
    if let Some(plan) = plan {
        (queue.begin, queue.alone) = (plan.at.or(woken), plan.alone);
        world.board.set_plan(None)?;
        if let Some(at) = plan.at.filter(|at| *at > Timestamp::now()) {
            world.say(None, &words::begins(at));
        }
    }
    let mut engine = Engine::new(queue);
    for id in &gone {
        driver::start_over(&mut engine, &mut Past { board: &world.board, claude: &world.claude }, id)?;
        // Последней: пока метка прежняя, оборванное повторится.
        world.tasks.mark_over(&world.board, id)?;
    }
    // Сначала очередь, потом память: оборвись запуск между ними, об убранном не помнил бы никто.
    world.board.save(engine.queue())?;
    world.board.take_dropped(&inside)?;
    if detach {
        drop(lock);
        return in_background(project, &world.board);
    }
    let ended = drive(engine, world, &how, false)?;
    drop(lock);
    go_on(root, project, ended)
}

/// Присылает утренние итоги, если пора и за ночь что-то было: раз в день, кто бы ни спросил — идущая очередь
/// или окно.
fn tell_morning(board: &Board, home: &Path, project: &Path, now: Timestamp) -> Result<()> {
    let zone = TimeZone::system();
    let layers = config::layers(home, project).0;
    if hours::morning(&layers, None, now, &zone).is_none() {
        return Ok(());
    }
    let Some(_alone) = board.claim("morning")? else { return Ok(()) };
    let Some(today) = hours::morning(&layers, board.note(hours::MORNING)?, now, &zone) else { return Ok(()) };
    let Some(how) = board.note::<How>(how::KEY)? else { return Ok(()) };
    // Раньше отправки: сбой посреди неё не повторяет итоги каждую минуту.
    board.put(hours::MORNING, &today)?;
    if how.quiet {
        return Ok(());
    }
    let from = digest::since(None, &ZonedDateTime::new(now, zone))?;
    let all = digest::collect(board, from, now, board.running())?;
    let parked = board.queue()?.map(|q| q.parked).unwrap_or_default();
    let stuck = parked.iter().filter(|p| p.since >= from && !p.why.returns() && !p.why.writes()).count();
    if !all.eventful(stuck) {
        return Ok(());
    }
    notify::send(Some(notify::SYSTEM), home, project, Ok(how.call_command), None, &words::morning(&all, stuck))
}

/// Настали часы очереди: начинает готовое из «Дальше», если человек просил начинать самой. Зовёт её окно раз в
/// минуту, поэтому всё решается под замком и по отметке на доске: второе окно и повтор ничего не начнут.
pub(crate) fn wake(root: &Path, home: &Path, project: &Path) -> Result<ExitCode> {
    let board = Board::open(root, project)?;
    let Some(_alone) = board.claim("wake")? else { return Ok(ExitCode::SUCCESS) };
    // Доску заводит и просмотр чужого проекта, а сессии в нём впервые запускает только человек.
    if board.note::<How>(how::KEY)?.is_none() {
        return Ok(ExitCode::SUCCESS);
    }
    let (now, zone) = (Timestamp::now(), TimeZone::system());
    // Не вышло сказать итоги — начать очередь это не мешает.
    if let Err(e) = tell_morning(&board, home, project, now) {
        board.tell(now, None, &words::not_called(&format!("{e:#}")))?;
    }
    let Some(since) = hours::turn(&config::layers(home, project).0, board.note(WOKEN)?, now, &zone) else {
        return Ok(ExitCode::SUCCESS);
    };
    // Идущая работает и так, а вставшая ждёт слова человека: в эти часы начинать уже нечего.
    if board.running() || board.queue()?.is_some() {
        board.put(WOKEN, &since)?;
        return Ok(ExitCode::SUCCESS);
    }
    // Не прочитались — отметки нет, и окно спросит ещё раз.
    let forest = Forest::new(Door::of(home, project)?.list()?);
    let target = first_ready(&forest, &board, now)?;
    // Раньше запуска: упавший не повторяется каждую минуту.
    board.put(WOKEN, &since)?;
    let Some(target) = target else {
        board.tell(now, None, words::NOTHING_TO_WAKE)?;
        return Ok(ExitCode::SUCCESS);
    };
    board.tell(now, None, &words::woken(&target))?;
    let begin = zone.to_timestamp(since).unwrap_or(now).min(now);
    let args = TargetArgs {
        epic: matches!(target, Target::Epic(_)).then(|| target.name().to_owned()),
        group: matches!(target, Target::Group(_)).then(|| target.name().to_owned()),
        all: target == Target::Project,
    };
    let none = Budget { budget: None, day_budget: None };
    let begun = start(root, home, project, Vec::new(), args, Asked::default(), none, false, true, Some(begin));
    if let Err(why) = &begun {
        // Терминала здесь нет: о неудаче узнают из ленты.
        board.tell(Timestamp::now(), None, &words::not_woken(&format!("{why:#}")))?;
    }
    begun
}

/// Что начать самой: назначенное человеком, чей час пришёл, иначе первое из «Дальше», где есть что взять сейчас.
fn first_ready(forest: &Forest, board: &Board, now: Timestamp) -> Result<Option<Target>> {
    let dropped = board.dropped()?;
    let ready = |target: &Target| {
        let for_agent = |id: &str| forest.get(id).is_some_and(|is| !is.labels.iter().any(|l| l == HUMAN_LABEL));
        let rows = forest.set(target).map(|set| set.0).unwrap_or_default();
        rows.iter().any(|r| r.ready && !dropped.contains(&r.id) && for_agent(&r.id))
    };
    let plan = board.plan()?.filter(|p| p.at.is_none_or(|at| at <= now)).map(|p| p.target);
    let next = forest.upcoming(None, &dropped).into_iter().map(|(target, ..)| target);
    Ok(plan.into_iter().chain(next).find(|target| ready(target)))
}

/// Следующую очередь ведёт новый процесс: замок этого уже отпущен.
fn go_on(root: &Path, project: &Path, ended: Ended) -> Result<ExitCode> {
    if ended.again {
        let board = Board::open(root, project)?;
        // Просьбы, пришедшие, пока записывали следующую: замок отпущен, и новых на доску уже не кладут.
        if board.demands()?.iter().any(|(_, d)| matches!(d, Demand::Pause | Demand::Stop)) {
            board.clear()?;
            println!("{}", words::CHAIN_HALTED);
        } else {
            return in_background(project, &board);
        }
    }
    Ok(ended.code)
}

/// `resume --rounds`: ещё `more` кругов ревью работе этой очереди, с записью в ленту.
fn give_rounds(board: &Board, more: u32) -> Result<()> {
    let queue = board.queue()?.context("очереди нет: начните её командой bdvr run")?;
    let mut how = board.note::<How>(how::KEY)?.unwrap_or_default();
    let until = ending::give_rounds(&board.checks(queue.target.name()), &how.review, more)?;
    // Просьба о кругах отменяет прежнее `--no-review`: иначе работу влили бы без них.
    if how.no_review {
        how.no_review = false;
        board.put(how::KEY, &how)?;
    }
    let said = words::rounds_given(more, until);
    println!("{said}");
    board.tell(Timestamp::now(), None, &said)
}

#[expect(clippy::too_many_arguments, reason = "поля команды, как их разобрал clap")]
pub(crate) fn resume(
    root: &Path,
    home: &Path,
    project: &Path,
    parallel: Option<u8>,
    budget: Budget,
    no_review: bool,
    mut rounds: Option<u32>,
    detach: bool,
    stay: bool,
) -> Result<ExitCode> {
    let board = Board::open(root, project)?;
    if no_review && let Some(mut how) = board.note::<How>(how::KEY)? {
        how.no_review = true;
        board.put(how::KEY, &how)?;
    }
    if board.running() {
        if let Some(more) = rounds.take() {
            give_rounds(&board, more)?;
        }
        pass_resume(&board, home, project, parallel, budget)?;
        if heard(&board)? {
            println!("передано очереди: она идёт дальше");
            return Ok(ExitCode::SUCCESS);
        }
    }
    // Пауза, которую просили до остановки, уже не нужна. Прочесть её нужно до замка: взявшая его очередь видна как идущая,
    // и просьбы с этой минуты — к ней.
    let mut old = board.demands()?;
    old.retain(|(_, demand)| matches!(demand, Demand::Pause | Demand::Stop));
    let lock = board.lock()?;
    board.remember_program(&std::env::current_exe()?)?;
    let queue = board.queue()?.context("очереди нет: начните её командой bdvr run")?;
    // Раньше первого слова в ленту: без записи о ведущем простой меряют по последнему событию.
    summary::left(&board, &queue)?;
    if let Some(more) = rounds {
        give_rounds(&board, more)?;
    }
    let (how, _) =
        revise(&board, home, project, parallel)?.context("неизвестно, как вести очередь: bdvr stop, затем bdvr run")?;
    // Задачу могли закрыть и открыть снова, пока очередь никто не вёл.
    let tasks = Door::named(how.store, home, project);
    let remembered = queue.remembered();
    let mut gone = reclosed(&tasks, &board, remembered.keys())?;
    if !gone.is_empty() {
        // Всё ещё закрытую из очереди разберёт она сама: там же она проверит, дошёл ли код.
        let forest = Forest::new(tasks.list()?);
        gone.retain(|id| !remembered.contains_key(id) || forest.get(id).is_some_and(|is| !is.closed()));
    }
    let mut engine = Engine::new(queue);
    engine.call_always(how.always);
    engine.call_rules(how.rules.clone());
    engine.keep_rules(how.project_rules.clone());
    let claude = queue_claude(&board, home, project);
    for id in &gone {
        driver::start_over(&mut engine, &mut Past { board: &board, claude: &claude }, id)?;
    }
    // Сразу на доску: фоновый запуск прочтёт пределы оттуда.
    engine.set_budget(budget.budget.map(driver::micros), budget.day_budget.map(driver::micros));
    board.save(engine.queue())?;
    // После записи очереди: упади мы раньше, метки останутся и следующий `resume` всё повторит.
    for id in &gone {
        tasks.mark_over(&board, id)?;
    }
    if detach {
        drop(lock);
        return in_background(project, &board);
    }
    for (id, _) in old {
        board.settle(id)?;
    }
    let adopted = adopt(project, &how, &engine.queue().target)?;
    let mut world = Real::new(project, home, board, &how, &engine.queue().target)?;
    let drift = skill_check(&world)?;
    // Первое слово в ленте: по нему `--detach` видит, что очередь взята. Продолженная очередь
    // с уже идущей задачей иначе молчала бы, и запуск ждал бы весь DETACH_WAIT.
    world.say(None, "очередь продолжена");
    // До `resume`: он вернёт отложенную на проверку, и отдавать сильнее будет уже нечего.
    for (id, demand) in world.demands()? {
        if let Demand::Stronger { issue } = demand {
            driver::stronger(&mut engine, &mut world, &Forest::new(tasks.list()?), &issue);
            world.settle(id)?;
        }
    }
    // Доска прежней версии не знает, начинали ли прогон, а показанное готовое — это его ответ.
    let shown = digest::landing(&world.board)?.is_some_and(|l| l.name == engine.queue().target.name());
    if shown && engine.queue().whole == WholeRun::Never {
        engine.whole(WholeRun::Ran);
    }
    engine.resume();
    if how.accepts() {
        engine.accept_cuts();
    }
    adopted.iter().for_each(|line| world.say(None, line));
    if let Some(line) = &drift {
        world.say(None, line);
    }
    let ended = drive(engine, world, &how, stay)?;
    drop(lock);
    go_on(root, project, ended)
}

pub(crate) fn pause(root: &Path, project: &Path) -> Result<()> {
    let board = Board::open(root, project)?;
    ensure!(board.running(), "очередь и так стоит");
    board.demand(&Demand::Pause)?;
    println!("новых задач очередь не возьмёт, начатые доведёт до конца");

    Ok(())
}

pub(crate) fn answer(root: &Path, project: &Path, tasks: &Door, issue: &str, text: String) -> Result<()> {
    let board = Board::open(root, project)?;
    let issue = find(tasks, issue)?;
    let text = chosen(&board, &issue, text)?;
    pass(&board, &Demand::Answer { issue, text })?;

    Ok(())
}

/// Номер вместо ответа на вопрос с вариантами — это вариант; остальное уходит как есть.
fn chosen(board: &Board, issue: &str, text: String) -> Result<String> {
    let number = text.trim();
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return Ok(text);
    }
    let queue = board.queue()?;
    let Some(Why::Question { text: asked }) = queue.as_ref().and_then(|q| q.parked(issue)).map(|p| &p.why) else {
        return Ok(text);
    };
    let report: Option<Report> = board.note(&report::note(issue))?;
    let options = report.as_ref().map_or(&[][..], |r| r.options_for(asked));
    if options.is_empty() {
        return Ok(text);
    }
    let found = number.parse::<usize>().ok().and_then(|n| options.get(n.checked_sub(1)?));
    let said = || format!("нет варианта {number}: есть от 1 до {}, ответ не передан", options.len());
    found.cloned().with_context(said)
}

pub(crate) fn retry(
    root: &Path,
    project: &Path,
    tasks: &Door,
    issue: &str,
    checks: bool,
    stronger: bool,
) -> Result<()> {
    let board = Board::open(root, project)?;
    let issue = find(tasks, issue)?;
    let demand = match (stronger, checks) {
        (true, _) => Demand::Stronger { issue },
        (_, true) => Demand::Check { issue },
        _ => Demand::Retry { issue },
    };
    pass(&board, &demand)?;

    Ok(())
}

/// «Делаю сам»: взять задачу себе, сдать её или отдать агенту.
pub(crate) fn mine(root: &Path, project: &Path, tasks: &Door, issue: &str, check: bool, agent: bool) -> Result<()> {
    let board = Board::open(root, project)?;
    let forest = Forest::new(tasks.list()?);
    let issue = forest.resolve(issue).with_context(|| format!("нет задачи {issue}"))?.to_owned();
    if check {
        let mine = board.queue()?.is_some_and(|q| q.mine.contains(&issue));
        ensure!(mine, "{issue}: код пишете не вы, сдавать нечего");
        return pass(&board, &Demand::Check { issue });
    }
    if agent {
        // Метка «делаю сам» снимается раньше: иначе очередь тут же вернёт задачу человеку.
        let gives = board.queue()?.is_some_and(|q| Engine::new(q).gives(&issue));
        if gives && forest.get(&issue).is_some_and(rate::mine) {
            tasks.unlabel(&issue, rate::MINE)?;
        }
        return pass(&board, &Demand::Give { issue });
    }
    let how = board.note::<How>(how::KEY)?.unwrap_or_default();
    let engine = Engine::new(board.queue()?.context("очереди нет")?);
    if let Err(why) = engine.takes_over(&issue, &forest, how.no_branch) {
        bail!("{issue}: {}", words::not_taken(&why));
    }
    pass(&board, &Demand::Take { issue: issue.clone() })?;
    println!("  {}", words::hand_over(&issue));
    Ok(())
}

/// Очереди конец: сначала итог для экрана, потом доска её забывает.
fn forget_queue(board: &Board, queue: &Queue) -> Result<bool> {
    let into = rules::into_branch(&board.note::<How>(how::KEY)?.unwrap_or_default(), &queue.target);
    // Без итога экран обойдётся, а незабытая очередь мешала бы следующей.
    if let Err(e) = digest::finished(board, queue, into, Timestamp::now()) {
        eprintln!("итог очереди не записан: {e:#}");
    }
    board.clear()
}

pub(crate) fn stop(root: &Path, project: &Path) -> Result<ExitCode> {
    let board = Board::open(root, project)?;
    if board.running() {
        board.demand(&Demand::Stop)?;
        // Она прочтёт поручение после шага, а запуск сессии бывает долгим.
        for _ in 0..STOP_TRIES {
            if !board.running() {
                break;
            }
            thread::sleep(Duration::from_millis(200));
        }
        if board.running() {
            println!("передано: очередь закончит шаг и остановится");
            return Ok(ExitCode::SUCCESS);
        }
    }
    let _lock = board.lock()?;
    match board.queue()? {
        Some(queue) => {
            summary::left(&board, &queue)?;
            forget_queue(&board, &queue)?;
        }
        None => {
            board.clear()?;
        }
    }
    println!("очередь забыта");

    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// На паузе по этому ответу решают, трогать ли итог прогона.
    #[test]
    fn a_new_run_is_needed_for_moved_code_or_a_failed_review() {
        let tip = |of: &str| Some(of.to_owned());
        let over = || Final::Over(Box::new(Ok(Whole::Passed)), tip("a"));
        for (of, at, repeats) in [
            (Final::Ahead, "a", true),
            (Final::Goes, "b", false),
            // Срок повтора ещё не настал, но сейчас не идёт ничего: ждать на паузе нечего.
            (Final::Later(Timestamp::MAX), "a", true),
            (over(), "a", false),
            (over(), "b", true),
            (Final::Over(Box::new(Ok(Whole::Moved)), tip("a")), "a", true),
        ] {
            assert_eq!(of.repeats(|| tip(at)), repeats, "{at}");
        }
    }
}
