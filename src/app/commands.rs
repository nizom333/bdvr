//! Короткие команды: спросить или поправить и выйти. Очередь они не ведут.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{self, ExitCode, Stdio};
use std::sync::atomic::AtomicBool;

use std::sync::Arc;

use crate::app::queue::Past;
use crate::app::write;
use crate::app::{
    GIT, LIMITS, LOG, WAITS, checks_of, find, handed_in, later_note, needs, plain, put_off, queue_claude, queue_line,
    quoted, retro_evidence, retro_up, reviews, show_queue, spent, tidy_up, told,
};
use crate::{AcceptOp, ConfigOp, GroupOp, Mode, TargetArgs, TaskOp};
use anyhow::{Context, Result, anyhow, bail, ensure};
use std::collections::BTreeMap;

use bdvr::accept::Prints;
use bdvr::arch;
use bdvr::bench::{self, Bench};
use bdvr::board::{Board, Delay, Demand, Run, Sum};
use bdvr::bug;
use bdvr::claude::{self, Claude, Question, Reply};
use bdvr::clean::Clean;
use bdvr::compose;
use bdvr::config;
use bdvr::digest;
use bdvr::dolt;
use bdvr::driver;
use bdvr::engine::{Engine, Parked, Queue, Why};
use bdvr::environ;
use bdvr::finish;
use bdvr::flow::{Flow, Push};
use bdvr::forest::{self, Forest, Hold, Target};
use bdvr::found;
use bdvr::how::{self, How};
use bdvr::import;
use bdvr::journal::{Journal, Spend};
use bdvr::merge;
use bdvr::migrate;
use bdvr::model::{HUMAN_LABEL, Issue, Status, URGENT_LABEL};
use bdvr::output;
use bdvr::pace::{Limits, STALE};
use bdvr::places;
use bdvr::rate;
use bdvr::remote::{self, Sent};
use bdvr::report::{self};
use bdvr::retro;
use bdvr::revert::{self, Revert, Span, Undo};
use bdvr::security::Reviews;
use bdvr::sessions;
use bdvr::settings::{self, Origin, Section, Session, Value};
use bdvr::setup;
use bdvr::spans::{self, Mark, Sleep};
use bdvr::split;
use bdvr::store::{Keep, Store};
use bdvr::task;
use bdvr::tasks::{self, Door};
use bdvr::tidy;
use bdvr::words;
use bdvr::words::{Project, Standing};
use bdvr::work::{self, Work};
use bdvr::{accept, check, dock, exits};
use bdvr::{group, stop, summary};
use jiff::civil::Time;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, ZonedDateTime};

/// Всегда успех: код выхода 2 заставил бы сессию продолжать.
pub(crate) fn mark_stop(board: &Path) -> ExitCode {
    let written = std::io::read_to_string(std::io::stdin())
        .map_err(anyhow::Error::from)
        .and_then(|input| stop::record(board, &input, Timestamp::now()));
    if let Err(e) = written {
        eprintln!("bdvr: {e:#}");
    }
    ExitCode::SUCCESS
}

/// Хук `PostToolUse`: на любой неудаче молчит, и ответ команды остаётся как есть.
pub(crate) fn shorten(limit: usize) -> ExitCode {
    let input = std::io::read_to_string(std::io::stdin()).unwrap_or_default();
    if let Some(reply) = output::hook(&input, limit) {
        println!("{reply}");
    }
    ExitCode::SUCCESS
}

/// `bdvr config import`: то, чему есть ключ, — из файла bdv в файл человека. Заданное здесь не
/// затирается, поэтому повтор ничего не меняет.
pub(crate) fn import_bdv(home: &Path) -> Result<()> {
    let from = config::bdv(home);
    let text = match std::fs::read_to_string(&from) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            println!("{}", words::no_bdv(&from));
            return Ok(());
        }
        Err(e) => return Err(e).with_context(|| format!("не прочитать {}", from.display())),
    };
    let found = import::bdv(&text).map_err(|why| anyhow!("{}: {why}", from.display()))?;
    let path = config::person(home);
    let own = std::fs::read_to_string(&path).ok().map(|text| settings::layer(Origin::Person, &text).0);
    for (name, why) in &found.skipped {
        println!("{}", words::not_imported(name, why));
    }
    for import::Taken { from, entry, value } in found.taken {
        let set =
            own.as_ref().is_some_and(|own| settings::resolve(entry, std::slice::from_ref(own)).1 == Origin::Person);
        if set {
            println!("{}", words::not_imported(&from, &words::already_set(entry.key)));
        } else {
            let line = words::imported(entry.key, &value, &from);
            config::save(&path, entry, Some(value), true)?;
            println!("{line}");
        }
    }
    Ok(())
}

/// Запись на доске о замерах старта.
const MEASURED: &str = "measure";

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Measured {
    default: Option<u64>,
    /// Ключ → значение, с которым мерили, и токены.
    changed: BTreeMap<String, (String, u64)>,
}

/// Ключи, от которых зависит начало сессии, отдельно от умолчаний: потолок сжатия на него не влияет.
fn on_start(session: &Session) -> [(&'static str, Session); 3] {
    let usual = Session::default();
    [
        ("session.mcp", Session { mcp: session.mcp, ..usual.clone() }),
        ("session.keep_plugins", Session { keep_plugins: session.keep_plugins.clone(), ..usual.clone() }),
        ("session.tests", Session { tests_later: session.tests_later, ..usual }),
    ]
}

fn value_of(key: &str, layers: &[settings::Layer]) -> Result<String> {
    let entry = settings::find(key).map_err(|why| anyhow!(why))?;
    Ok(words::shown(&settings::resolve(entry, layers).0))
}

/// `bdvr config measure`: по одной короткой сессии на умолчания и на каждый изменённый ключ.
fn measure(home: &Path, root: &Path, project: &Path) -> Result<()> {
    let (layers, skipped) = config::layers(home, project);
    skipped.iter().for_each(|why| eprintln!("bdvr: {why}"));
    let model = value_of("models.medium", &layers)?;
    let run = |what: &str, session: Session| -> Result<u64> {
        let account = claude::account_from_env(home);
        let claude = Claude {
            account,
            home: home.to_owned(),
            project: project.to_owned(),
            in_place: false,
            marks: None,
            session,
            away: Vec::new(),
        };
        let (tokens, dollars) = claude.start_size(&model)?;
        println!("{}", words::measured(what, tokens, dollars));
        Ok(tokens)
    };
    let mut measured =
        Measured { default: Some(run("умолчания", Session::default())?), changed: BTreeMap::new() };
    for (key, session) in on_start(&Session::of(&layers)) {
        if session != Session::default() {
            let value = value_of(key, &layers)?;
            let tokens = run(&format!("{key} {value}"), session)?;
            measured.changed.insert(key.to_owned(), (value, tokens));
        }
    }
    Board::open(root, &work::main_folder(project))?.put(MEASURED, &measured)
}

/// Строка о цене ключа `session.*` на старте сессии.
fn start_cost(measured: &Measured, entry: &settings::Entry, value: &Value) -> String {
    let current = if entry.key == "session.compact" || *value == entry.default {
        measured.default
    } else {
        let saved = measured.changed.get(entry.key).filter(|(with, _)| *with == words::shown(value));
        saved.map(|(_, tokens)| *tokens)
    };
    words::start_cost(measured.default, current, entry.key)
}

/// `bdvr config`: показать настройки или поменять одну в файле человека.
pub(crate) fn config_cmd(
    home: &Path,
    root: &Path,
    project: &Path,
    key: Option<&str>,
    op: Option<ConfigOp>,
) -> Result<()> {
    let found = |key: &str| settings::find(key).map_err(|why| anyhow!(why));
    let save = |entry, value: Option<Value>, shared: bool| {
        let (files, _) = config::layers(home, project);
        if let Some(why) = settings::refusal(&files, entry, value.as_ref(), shared) {
            return Err(anyhow!(why));
        }
        if entry.key == tasks::KEY
            && let Some(why) = tasks::locked(home, project)?
        {
            return Err(anyhow!(why));
        }
        let path = if shared { config::project(project)? } else { config::person(home) };
        config::save(&path, entry, value, !shared)
    };
    let changed = match op {
        Some(ConfigOp::Set { key, value, in_project }) => {
            let entry = found(&key)?;
            save(entry, Some(entry.parse(&value).map_err(|why| anyhow!(why))?), in_project)?;
            if key == tasks::KEY {
                reword(home, project)?;
            }
            Some(entry)
        }
        Some(ConfigOp::Unset { key, in_project }) => {
            let entry = found(&key)?;
            save(entry, None, in_project)?;
            if key == tasks::KEY {
                reword(home, project)?;
            }
            Some(entry)
        }
        Some(ConfigOp::Import) => return import_bdv(home),
        Some(ConfigOp::Measure) => return measure(home, root, project),
        None => None,
    };
    let one = match changed {
        Some(entry) => Some(entry),
        None => key.map(found).transpose()?,
    };
    let (layers, skipped) = config::layers(home, project);
    skipped.iter().for_each(|why| eprintln!("bdvr: {why}"));
    // Без доски замера не было, а заводить её ради показа незачем.
    let main = work::main_folder(project);
    let measured: Measured = match Board::place(root, &main).exists() {
        true => Board::open(root, &main)?.note(MEASURED)?.unwrap_or_default(),
        false => Measured::default(),
    };
    let line = |entry: &settings::Entry| {
        let (value, origin) = settings::resolve(entry, &layers);
        let line = words::setting(entry, &value, origin);
        match entry.section {
            // Только те, что мерит `measure`, и потолок сжатия: хуки и сборка на начало разговора не влияют.
            Section::Session
                if entry.key == "session.compact"
                    || on_start(&Session::default()).iter().any(|(key, _)| *key == entry.key) =>
            {
                format!("{line}\n{}", start_cost(&measured, entry, &value))
            }
            _ => line,
        }
    };
    match one {
        Some(entry) => println!("{}", line(entry)),
        None => {
            let mut section = None;
            for entry in settings::TABLE {
                if section.replace(entry.section) != Some(entry.section) {
                    println!("{}", words::section(entry.section));
                }
                println!("  {}", line(entry));
            }
            show_accounts(home, project, &layers);
        }
    }
    Ok(())
}

/// Хранилище сменили: подсказки и наша справка в начале сессии называют его команды.
fn reword(home: &Path, project: &Path) -> Result<()> {
    tasks::speak(Door::of(home, project)?.kind());
    setup::prime(project).context("короткая справка не записана")
}

/// Проект без `.beads`, где хранилище не выбрано или выбрано своё: заводит его и записывает выбор в
/// настройки проекта. `write` — нет: только говорит о своих командах, ничего не трогая.
fn adopt(home: &Path, project: &Path, write: bool) -> Result<()> {
    let main = work::main_folder(project);
    let entry = settings::find(tasks::KEY).map_err(|why| anyhow!(why))?;
    let (layers, _) = config::layers(home, &main);
    let (_, origin) = settings::resolve(entry, &layers);
    let chosen = origin != Origin::Default;
    let beads = chosen && tasks::Kind::of(&layers) == tasks::Kind::Beads;
    // Без git своё хранилище не узнало бы проект.
    if beads || main.join(".beads").is_dir() || places::git(&main, &["rev-parse", "--git-common-dir"]).is_empty() {
        return Ok(());
    }
    tasks::speak(tasks::Kind::Own);
    if !write {
        return Ok(());
    }
    let root = home.join(".config/bdvr");
    // Копии без базы — база пропала: пустая на её месте спрятала бы это.
    let lost = || Store::backups(&root, &main).is_ok_and(|kept| !kept.is_empty());
    if Store::open(&root, &main, &tasks::author(&main)).is_err() && !lost() {
        let prefix = words::id_prefix(&main);
        Store::create(&root, &main, &prefix, &tasks::author(&main))?;
        println!("{}", words::store_made(&prefix));
    }
    if !chosen {
        let value = entry.parse("own").map_err(|why| anyhow!(why))?;
        config::save(&config::project(&main)?, entry, Some(value), false)?;
    }
    Ok(())
}

/// Аккаунты и лимиты каждого. Показание старше получаса снимается заново, а не вышло — остаётся старое.
fn show_accounts(home: &Path, project: &Path, layers: &[settings::Layer]) {
    println!("{}", words::ACCOUNTS);
    for account in settings::accounts(layers, home) {
        println!("{}", words::account(&account.name, &account.dir));
        // Несуществующую папку claude создал бы сам.
        if account.name != settings::MAIN && !account.dir.is_dir() {
            println!("{}", words::NO_ACCOUNT_DIR);
            continue;
        }
        let now = Timestamp::now();
        let mut read = config::reading(home, &account.dir);
        if read.as_ref().is_none_or(|(at, _)| now.duration_since(*at) >= STALE) {
            let claude = Claude {
                account: claude::account_of(Some(account.dir.clone()), home),
                home: home.to_owned(),
                project: project.to_owned(),
                in_place: false,
                marks: None,
                session: Default::default(),
                away: Vec::new(),
            };
            if let Ok(limits) = claude.limits(now, &AtomicBool::new(false)) {
                if let Err(e) = config::remember_reading(home, &account.dir, now, &limits) {
                    eprintln!("bdvr: {e:#}");
                }
                read = Some((now, limits));
            }
        }
        let Some((at, limits)) = read else {
            println!("{}", words::NO_READING);
            continue;
        };
        for w in limits.0.iter().filter(|w| w.resets > now) {
            println!("{}", words::account_limit(&w.name(), w.used, w.resets, now.duration_since(at)));
        }
    }
}

/// `bdvr accept`: отвечает агенту, который пишет или проходит проверки, поэтому по-английски.
pub(crate) fn accept_cmd(op: AcceptOp, home: &Path, project: &Path, tasks: &Door, here: &Path) -> Result<ExitCode> {
    use bdvr::accept::{Added, Answer};
    let root = accept::root(home);
    match op {
        AcceptOp::Add { issue, what, name, file } => {
            let issue = find(tasks, &issue)?;
            let script = match file {
                Some(f) => fs::read_to_string(&f).with_context(|| format!("cannot read {}", f.display()))?,
                None => std::io::read_to_string(std::io::stdin())?,
            };
            let minutes = checks_of(home, project).accept_minutes;
            let limit = finish::minutes(minutes);
            match accept::add(&root, project, &issue, name.as_deref(), &what, &script, here, limit)? {
                Added::Saved { check, tail } => println!("{}", words::accept_saved(&check.name, &tail)),
                Added::Proves => {
                    eprintln!("{}", words::ACCEPT_PROVES);
                    return Ok(ExitCode::FAILURE);
                }
                Added::Broken { code, tail } => {
                    eprintln!("{}", words::accept_broken(code, &tail, minutes));
                    return Ok(ExitCode::FAILURE);
                }
            }
        }
        AcceptOp::List { issue: None } => {
            let tasks = accept::tasks(&root, project);
            println!("{}", if tasks.is_empty() { "no checks".to_owned() } else { tasks.join("\n") });
        }
        AcceptOp::List { issue: Some(issue) } => {
            let checks = accept::list(&root, project, &find(tasks, &issue)?)?;
            if checks.is_empty() {
                println!("no checks");
            }
            for c in checks {
                let mark = if c.changed() { words::ACCEPT_CHANGED_MARK } else { "" };
                println!("{}  {}{mark}\n    {}", c.name, c.what, c.path.display());
            }
        }
        AcceptOp::Drop { issue, why } => {
            let board = Board::open(&home.join(".config/bdvr"), project)?;
            let issue = find(tasks, &issue)?;
            let what = exits::drop_criterion(&root, project, &board, tasks, &issue, why.as_deref())?;
            println!("критерий убран из {issue}: {what}");
            crate::app::queue::pass(&board, &Demand::Retry { issue })?;
        }
        AcceptOp::Rm { issue, name } => {
            let n = accept::remove(&root, project, &find(tasks, &issue)?, name.as_deref())?;
            println!("removed: {n}");
        }
        AcceptOp::Run { issue } => {
            let issue = find(tasks, &issue)?;
            let checks = accept::list(&root, project, &issue)?;
            let env = [("BDV_TASK".to_owned(), bdvr::rules::task_branch(&issue))];
            let limit = finish::minutes(checks_of(home, project).accept_minutes);
            let (mut missing, mut broken, mut changed) = (Vec::new(), Vec::new(), Vec::new());
            for c in &checks {
                // Рядом с самой проверкой: папка своя, а не общая /tmp, где имя можно подложить заранее.
                let log = accept::dir(&root, project, &issue).join(format!(".{}.run.log", c.name));
                let answer = c.run(here, &environ::added(project), &env, &log, limit);
                let out = fs::read_to_string(&log).unwrap_or_default();
                let _ = fs::remove_file(&log);
                let tail: Vec<&str> = out.trim_end().lines().collect();
                let said = format!("- {}\n{}", c.what, tail[tail.len().saturating_sub(15)..].join("\n"));
                match answer? {
                    Answer::Works => {}
                    Answer::Missing => missing.push(said),
                    Answer::Broken(_) if c.changed() => changed.push(words::accept_changed(&c.name)),
                    Answer::Broken(_) => broken.push(said),
                }
            }
            // Совет свой у каждой беды: сломанную чинят настройкой папки, изменённую — только человек.
            if !changed.is_empty() {
                eprintln!("{}\n{}", words::ACCEPT_CHANGED_RUN, changed.join("\n"));
            }
            if !broken.is_empty() {
                eprintln!("{}\n{}", words::ACCEPT_BROKEN_RUN, broken.join("\n"));
            }
            if !changed.is_empty() || !broken.is_empty() {
                return Ok(ExitCode::from(4));
            }
            if !missing.is_empty() {
                eprintln!("{}\n{}", words::accept_missing(missing.len(), checks.len()), missing.join("\n"));
                return Ok(ExitCode::from(3));
            }
            println!("acceptance checks passed: {}", checks.len());
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// Полные ID всех задач; одна неизвестная — отказ до любых изменений.
pub(crate) fn resolve_all(forest: &Forest, issues: &[String]) -> Result<Vec<String>> {
    issues.iter().map(|id| Ok(forest.resolve(id).with_context(|| format!("нет задачи {id}"))?.to_owned())).collect()
}

/// `bdvr group`: список групп, и сбор их по задачам. Метку пишет `bd label`, а имя проверяет `group`.
pub(crate) fn group_cmd(tasks: &Door, json: bool, op: Option<GroupOp>) -> Result<()> {
    let forest = Forest::new(tasks.list()?);
    match op {
        None => {
            let sums = group::summaries(&forest);
            if json {
                println!("{}", serde_json::to_string_pretty(&sums)?);
            } else if sums.is_empty() {
                println!("{}", words::NO_GROUPS);
            } else {
                for s in &sums {
                    println!("{}", plain(&words::group_line(&s.name, s.closed, s.total, s.next.as_deref())));
                }
            }
        }
        Some(GroupOp::Add { name, issues }) => {
            group::check_name(&name)?;
            let ids = resolve_all(&forest, &issues)?;
            if !group::exists(&forest, &name) {
                println!("{}", plain(&words::group_created(&name)));
            }
            group::add(tasks, &name, &ids, |id| println!("{}", plain(&words::group_joined(id, &name))))?;
        }
        Some(GroupOp::Remove { name, issues }) => {
            ensure!(group::exists(&forest, &name), words::group_missing(&name));
            let ids = resolve_all(&forest, &issues)?;
            let label = group::label(&name);
            for id in &ids {
                if forest.get(id).is_some_and(|x| x.labels.contains(&label)) {
                    tasks.unlabel(id, &label)?;
                    println!("{}", plain(&words::group_left(id, &name)));
                } else {
                    println!("{}", plain(&words::group_not_member(id, &name)));
                }
            }
        }
        Some(GroupOp::Delete { name }) => {
            let label = group::label(&name);
            let members: Vec<&str> =
                forest.issues().filter(|x| x.labels.contains(&label)).map(|x| x.id.as_str()).collect();
            ensure!(!members.is_empty(), words::group_missing(&name));
            println!("{}", plain(&words::group_delete(&name, members.len())));
            for id in members {
                tasks.unlabel(id, &label)?;
            }
        }
    }
    Ok(())
}

/// `bdvr merge`: пары или объединение названных задач.
pub(crate) fn merge_cmd(
    project: &Path,
    tasks: &Door,
    checks: &Path,
    board: &Board,
    issues: &[String],
    dry_run: bool,
) -> Result<()> {
    let forest = Forest::new(tasks.list()?);
    let taken = merge::taken(board)?;
    let Some((keep, others)) = issues.split_first() else {
        let pairs = merge::suggest(&forest, &taken);
        if pairs.is_empty() {
            println!("{}", words::NOTHING_TO_MERGE);
        }
        pairs.iter().for_each(|p| println!("{}", plain(&words::pair(p))));
        return Ok(());
    };
    let keep = resolve_all(&forest, std::slice::from_ref(keep))?.remove(0);
    let plan = merge::plan(&forest, &keep, &resolve_all(&forest, others)?, &taken)?;
    let tree = work::main_tree(project);
    // `counts` только читает, а `list` переносит проверки из bdv: для --dry-run это уже запись.
    let counts = accept::counts(checks, &tree);
    let folder = |id: &str| accept::dir(checks, &tree, id).file_name().map(|n| n.to_string_lossy().into_owned());
    let moved = plan.sources.iter().filter_map(|id| counts.get(&folder(id)?)).sum();
    if dry_run {
        if !plan.added.is_empty() {
            println!("{}\n", plain(plan.added.trim_start()));
        }
    } else {
        merge::apply(tasks, checks, &tree, &plan)?;
    }
    let changes = words::merge_changes(&plan, moved);
    if changes.is_empty() {
        println!("{}", words::ALREADY_MERGED);
    }
    changes.iter().for_each(|line| println!("{}", plain(line)));
    Ok(())
}

/// `bdvr split`: деление названной задачи.
pub(crate) fn split(root: &Path, home: &Path, project: &Path, tasks: &Door, issue: &str, dry_run: bool) -> Result<()> {
    let project = work::main_folder(project);
    let board = Board::open(root, &project)?;
    let checks = accept::root(home);
    let forest = Forest::new(tasks.list()?);
    let id = resolve_all(&forest, &[issue.to_owned()])?.remove(0);
    let plan = split::plan(&forest, &id, &merge::taken(&board)?)?;
    let tree = work::main_tree(&project);
    // `counts` только читает, а `list` переносит проверки из bdv: для --dry-run это уже запись.
    let count = |id: &str| {
        let folder = accept::dir(&checks, &tree, id).file_name().map(|n| n.to_string_lossy().into_owned());
        folder.and_then(|f| accept::counts(&checks, &tree).get(&f).copied()).unwrap_or(0)
    };
    let mut moved = count(&id);
    let last = if dry_run {
        for (k, part) in plan.parts.iter().enumerate() {
            let name = part.id.as_deref();
            println!("{}", plain(&words::split_part(k + 1, name, &part.title, (k > 0).then_some(k))));
            println!("{}", plain(part.description.trim_end()));
            if !part.acceptance.trim().is_empty() {
                println!("\n{}", plain(part.acceptance.trim_end()));
            }
            println!();
        }
        plan.parts.last().and_then(|p| p.id.clone())
    } else {
        let ids = split::apply(tasks, &checks, &tree, &plan)?;
        println!("{}", plain(&words::split_done(&id, &ids)));
        ids.last().cloned()
    };
    // Прошлый запуск мог уже перенести проверки.
    if let Some(last) = last.as_deref().filter(|_| moved == 0 || !dry_run) {
        moved = count(last);
    }
    words::split_changes(&plan.waiters, last.as_deref(), moved).iter().for_each(|line| println!("{}", plain(line)));
    Ok(())
}

/// `bdvr report`: отвечает агенту, поэтому по-английски.
pub(crate) fn hand_in(root: &Path, project: &Path, tasks: &Door, issue: &str) -> Result<ExitCode> {
    let text = io::read_to_string(io::stdin()).context("cannot read the report from stdin")?;
    let report = match report::parse(&text, Timestamp::now()) {
        Ok(report) => report,
        Err(e) => {
            eprintln!("the report is not saved: {e}");
            return Ok(ExitCode::FAILURE);
        }
    };
    let id = find(tasks, issue)?;
    let board = Board::open(root, project)?;
    let queue = board.queue()?;
    // Отложенную сессию человек мог продолжить сам: очередь ждёт её и дальше.
    let led = queue.is_some_and(|q| q.job(&id).is_some() || q.parked.iter().any(|p| p.issue == id));
    if !led {
        eprintln!("the report is not saved: no queue is working on {id} now");
        return Ok(ExitCode::FAILURE);
    }
    // Вопрос живёт в комментариях задачи: там его видят человек, экран и ответ на него.
    let asked = report.asked();
    if report.status == report::Status::Question && tasks.question(&id)?.as_ref() != Some(&asked) {
        tasks.ask(&id, &asked)?;
    }
    board.put(&report::note(&id), &report)?;
    println!("the report on {id} is saved: end your turn");
    Ok(ExitCode::SUCCESS)
}

/// `bdvr revert`: сначала ветка, потом доска и `bd`. Очередь может идти: ветку сдвигают, только
/// если её вершина прежняя.
pub(crate) fn undo(
    root: &Path,
    home: &Path,
    project: &Path,
    tasks: &Door,
    issue: &str,
    base: Option<&str>,
) -> Result<ExitCode> {
    let forest = Forest::new(tasks.list()?);
    let id = forest.resolve(issue).with_context(|| format!("нет задачи {issue}"))?;
    let title = forest.get(id).map(|is| is.title.clone()).unwrap_or_default();
    let board = Board::open(root, project)?;
    // Отпечатка нет — за норму идёт то, что есть сейчас: команду дал сам человек. Подложенное
    // проверкой проекта уже не выполнится.
    let agreed = match board.note::<Prints>(GIT)? {
        Some(prints) => prints,
        None => work::git_prints(project)?,
    };
    let files = config::layers(home, project).0;
    let (build, flow) = (settings::Session::of(&files).build, Flow::of(&files));
    let base = base.unwrap_or(flow.main());
    let agreed = Arc::new(agreed);
    let work =
        Work { project: project.to_owned(), into: base.to_owned(), base: None, agreed: Some(agreed.clone()), build };
    let mut spans: Vec<Span> = board.note(&revert::note(id))?.unwrap_or_default();
    let minutes = checks_of(home, project).task_minutes;
    let revert = Revert { work: &work, branch: base, issue: id, title: &title, logs: board.checks(id), minutes };
    let undock = |at: &Path| dock::clean(at, project).map(drop);
    let commit = match revert.run(&mut spans, &|text| println!("{text}"), &undock)? {
        Undo::Done { commit } => commit,
        Undo::Conflict { files } => {
            println!("{}", plain(&words::revert_conflict(base, &files)));
            return Ok(ExitCode::FAILURE);
        }
        Undo::Failed { code, tail } => {
            println!("{}", plain(&words::revert_failed(base, code, &tail, minutes)));
            return Ok(ExitCode::FAILURE);
        }
    };
    let said = words::reverted(base, &commit);
    println!("{id}: {said}");
    board.put(&revert::note(id), &spans).context("откат сделан, но не записан на доску")?;
    // Кода в ветке больше нет: отложенные проверки в конце эпика упали бы зря.
    board.put(&later_note(id), &None::<Prints>)?;
    board.tell(Timestamp::now(), Some(id), &said)?;
    // Сначала метка: открытую без неё идущая очередь успела бы взять.
    tasks
        .label(id, HUMAN_LABEL)
        .and_then(|()| if forest.get(id).is_some_and(Issue::closed) { tasks.reopen(id) } else { Ok(()) })
        .and_then(|()| tasks.comment(id, &words::revert_comment(base, &commit)))
        .with_context(|| format!("откат сделан, но задача {id} не открыта заново: {}", words::by_hand(id)))?;
    println!("{id}: снова открыта с меткой {HUMAN_LABEL}: очередь сама её не возьмёт");
    // Последним: сервер может молчать минутами, а откат к этому времени уже записан всюду. Своя ветка человека,
    // названная в `--base`, на сервер сама не уходит.
    if flow.push != Push::None && (base == flow.main() || Some(base) == flow.release.as_deref()) {
        // Адрес сервера и команда, что с ним говорит, — тоже настройки git: по несогласованным ничего не уходит.
        let same = finish::compare_git(None, &agreed, &work::git_prints(project)?, &|_| false, &[]);
        if let Err(flaw) = same {
            println!("{}", plain(&words::unsent(base, &words::flaw(&flaw))));
        } else if remote::deliver(&work, &flow, &commit, base, &|text| told(&board, text))? == Sent::Behind {
            println!("{}", words::behind(base));
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// Убирает задачу из очереди или возвращает убранную; отвечает, что вышло.
pub(crate) fn drop_task(board: &Board, claude: &Claude, tasks: &Door, id: &str) -> Result<&'static str> {
    if board.running() {
        board.demand(&Demand::Drop { issue: id.to_owned() })?;
        return Ok("передано очереди");
    }
    let _lock = board.lock()?;
    // Убранное из кончившейся очереди помнит доска: вернуть его можно и без очереди.
    let before = board.dropped()?.contains(id);
    let one = [id.to_owned()].into();
    let Some(queue) = board.queue()? else {
        ensure!(before, "очереди нет");
        board.take_dropped(&one)?;
        return Ok("снова в очереди");
    };
    let mut engine = Engine::new(queue);
    // Задачи читаем, только когда доске есть что помнить: без этого ответ от них не зависит.
    let forest = Forest::new(if before { tasks.list()? } else { Vec::new() });
    ensure!(engine.drop_or_return(id, before, &forest), "{id} сейчас делает агент");
    let dropped = engine.queue().dropped.contains(id);
    if dropped {
        driver::start_over(&mut engine, &mut Past { board, claude }, id)?;
    }
    board.save(engine.queue())?;
    if dropped {
        return Ok("убрана из очереди");
    }
    board.take_dropped(&one)?;
    Ok("снова в очереди")
}

/// `led` — задачи, которые уже у очереди: beads о них не знает, и там они свободны.
pub(crate) fn show_next(forest: &Forest, target: &Target, led: &HashSet<String>) -> Result<()> {
    let set = forest.set(target).context("нет такой цели")?;
    let clashes = forest.clashes(&set);
    for row in set.0.iter().filter(|r| !r.closed) {
        let title = plain(forest.get(&row.id).map(|x| x.title.as_str()).unwrap_or_default());
        if led.contains(&row.id) {
            println!("⊘ {}  {title}  — {}", row.id, words::LED);
            continue;
        }
        let why = forest.hold(&row.id).map(|h| format!("  — {}", words::hold(&h))).unwrap_or_default();
        let size = forest.get(&row.id).and_then(words::sizing);
        let size = size.map(|said| format!("  — {said}")).unwrap_or_default();
        let shared = clashes.get(&row.id).map(|h| format!("  — {} (при --parallel от 2)", words::hold(h)));
        let shared = shared.unwrap_or_default();
        println!("{} {}  {title}{why}{shared}{size}", if row.ready { "▶" } else { "⊘" }, row.id);
    }
    for line in put_off(forest, target) {
        println!("{line}");
    }
    println!("закрыто {} из {}", set.closed(), set.0.len());
    Ok(())
}

pub(crate) fn check_cmd(
    root: &Path,
    project: &Path,
    tasks: &Door,
    target: &TargetArgs,
    json: bool,
) -> Result<ExitCode> {
    let forest = Forest::new(tasks.list()?);
    // Доска одна на проект, из какой бы рабочей копии ни звали.
    let taken = merge::taken(&Board::open(root, &work::main_folder(project))?)?;
    let tracked = places::tracked(project);
    let spread = |name: &str| places::mentioning(project, name);
    let problems = check::check(&forest, &target.resolve(&forest)?, &taken, &tracked, &spread, Timestamp::now())
        .context("нет такой цели")?;
    let ok = !problems.iter().any(|p| p.kind.error());
    if json {
        let listed: Vec<_> = problems
            .iter()
            .map(|p| {
                let level = if p.kind.error() { "error" } else { "warning" };
                let message = words::lack(p.kind).0;
                let mut listed = serde_json::json!({"kind": p.kind, "level": level, "ids": p.ids, "message": message});
                if let Some(path) = &p.path {
                    listed["path"] = path.as_str().into();
                }
                if let Some((name, files)) = &p.rename {
                    listed["name"] = name.as_str().into();
                    listed["files"] = (*files).into();
                }
                if let (Some(reason), [keep, other]) = (&p.reason, &p.ids[..]) {
                    listed["reason"] = words::pair_reason(keep, other, reason).into();
                    listed["command"] = words::merge_preview(keep, other).into();
                }
                listed
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&serde_json::json!({"ok": ok, "problems": listed}))?);
    } else {
        for p in &problems {
            println!("{}", plain(&words::problem(p)));
        }
        println!("{}", words::verdict(ok));
    }
    Ok(if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

pub(crate) fn show_log(board: &Board, issue: Option<&str>) -> Result<()> {
    for e in board.events(issue, LOG)? {
        let at = e.at.to_zoned_datetime(TimeZone::system()).strftime("%d.%m %H:%M").to_string();
        let about = e.issue.filter(|_| issue.is_none()).map(|i| format!("{i}: ")).unwrap_or_default();
        println!("{at}  {about}{}", plain(&e.text));
    }
    if let Some(report) = issue.map(|id| handed_in(board, id)).transpose()?.flatten() {
        println!("\nАгент в конце: {}", plain(&report.text()));
    } else if let Some(run) =
        board.runs(Timestamp::UNIX_EPOCH)?.iter().rfind(|r| Some(r.issue.as_str()) == issue && !r.side())
        && !run.total.report.is_empty()
    {
        println!("\nАгент в конце: {}", plain(&run.total.report));
    }
    Ok(())
}

pub(crate) fn show_flaky(board: &Board) -> Result<()> {
    let all = board.flaky()?;
    if all.is_empty() {
        println!("нестабильных проверок не было");
    }
    for f in all {
        println!("{}  {}", f.at.to_zoned_datetime(TimeZone::system()).strftime("%d.%m %H:%M"), f.issue);
        f.tail.lines().for_each(|l| println!("    {}", plain(l)));
    }
    Ok(())
}

/// На что ушли запросы каждой сессии задачи.
pub(crate) fn show_study(board: &Board, claude: &Claude, issue: &str) -> Result<()> {
    let runs = spent(board, claude, Some(issue))?;
    ensure!(!runs.is_empty(), "{issue}: сессий из очереди не было");
    let going = going(board.queue()?.as_ref(), &runs, issue);
    let sum: Sum = runs.iter().collect();
    println!("{}", words::summary(issue, took(&sum, going), &sum));
    for r in runs.iter().filter(|r| !r.side()) {
        println!("сессия {} · {} · {}", r.session, plain(&r.total.model), words::amount(&r.total.spend));
        for line in words::study(&r.total) {
            println!("  {}", plain(&line));
        }
    }
    for (model, sum) in by_own_model(runs.iter()) {
        println!("на {}: {}", plain(&model), words::amount(&sum.spend));
    }
    let looks: Vec<_> = runs.iter().filter(|r| r.review()).collect();
    if !looks.is_empty() {
        let all: Sum = looks.iter().copied().collect();
        println!("ревью: {}, {}", looks.len(), words::amount(&all.spend));
    }
    let plans: Vec<_> = runs.iter().filter(|r| r.planning()).collect();
    if !plans.is_empty() {
        let all: Sum = plans.iter().copied().collect();
        println!("планы: {}, {}", plans.len(), words::amount(&all.spend));
    }
    if let Some(line) = words::security(&reviews(board, &runs)?, sum.spend.micros, None) {
        println!("{line}");
    }
    for e in board.events(Some(issue), u32::MAX)? {
        if let Some(why) = e.text.strip_prefix(words::RETURNED) {
            println!("возврат от очереди: {}", plain(why.lines().next().unwrap_or_default()));
        }
    }
    Ok(())
}

/// Расход задачи по моделям, когда её делали разными: после подъёма у каждой своя цена.
fn by_own_model<'a>(runs: impl Iterator<Item = &'a Run> + Clone) -> Vec<(String, Sum)> {
    let working: HashSet<&str> =
        runs.clone().filter(|r| !r.side() && !r.total.model.is_empty()).map(|r| r.total.model.as_str()).collect();
    if working.len() < 2 {
        return Vec::new();
    }
    let mut models: Vec<&str> = Vec::new();
    for r in runs.clone() {
        if !r.total.model.is_empty() && !models.contains(&r.total.model.as_str()) {
            models.push(&r.total.model);
        }
    }
    models.into_iter().map(|m| (m.to_owned(), runs.clone().filter(|r| r.total.model == m).collect())).collect()
}

/// Задачу ещё делают. Сессию забытой очереди никто не закрыл, но и ждать её нечего.
pub(crate) fn going(queue: Option<&Queue>, runs: &[Run], issue: &str) -> bool {
    queue.is_some_and(|q| q.job(issue).is_some() || q.parked(issue).is_some())
        && runs.iter().any(|r| r.issue == issue && !r.side() && r.ended.is_none())
}

/// Время задачи: у идущей — до этой минуты; `None` — конец неизвестен.
pub(crate) fn took(sum: &Sum, going: bool) -> Option<SignedDuration> {
    let to = if going { Some(Timestamp::now()) } else { sum.to };
    Some(to?.duration_since(sum.from?))
}

/// Расход задач: строка на задачу и итог.
pub(crate) fn show_spend(
    board: &Board,
    claude: &Claude,
    since: Option<(&str, &(summary::Period, summary::Period))>,
) -> Result<()> {
    let runs = spent(board, claude, None)?;
    let queue = board.queue()?;
    let mut issues: Vec<&str> = Vec::new();
    for r in &runs {
        if !issues.contains(&r.issue.as_str()) {
            issues.push(&r.issue);
        }
    }
    let mut rows = Vec::new();
    let mut time = SignedDuration::ZERO;
    for issue in issues {
        let own = || runs.iter().filter(|r| r.issue == issue);
        let sum: Sum = own().collect();
        let going = going(queue.as_ref(), &runs, issue);
        let took = took(&sum, going);
        time += took.unwrap_or_default();
        let mut models: Vec<String> = Vec::new();
        for r in own().filter(|r| !r.side() && !r.total.model.is_empty()) {
            let model = plain(&r.total.model);
            if !models.contains(&model) {
                models.push(model);
            }
        }
        // У оценки задачи своей нет: одна сессия на все.
        let rating = own().all(Run::rating);
        let name = if rating { "оценка задач" } else { issue };
        let model = match models.join(", ") {
            none if none.is_empty() && own().any(|r| !r.side()) => "журнала нет".into(),
            all => all,
        };
        rows.push(words::row(name, took, going, &sum, &model));
        for (model, part) in by_own_model(own()) {
            rows.push(words::row("  из них", crate::app::commands::took(&part, false), false, &part, &plain(&model)));
        }
    }
    let all: Sum = runs.iter().collect();
    println!("{}", words::table_head());
    for row in rows {
        println!("{row}");
    }
    println!("{}", words::row("всего", Some(time), false, &all, &format!("сессий {}", runs.len())));
    let (checks, price, tasks) = checked_tasks(board, &runs)?;
    if let Some(line) = words::security(&checks, price, Some(tasks)) {
        println!("{line}");
    }
    println!();
    for line in words::levels(&summary::by_level(board)?) {
        println!("{line}");
    }
    if let Some((day, (before, after))) = since {
        println!();
        for line in words::since(day, before, after) {
            println!("{line}");
        }
    }
    let parts = [
        words::returns(&summary::returns(board)?),
        words::models(&summary::by_model(board)?),
        words::purposes(&summary::by_purpose(board)?),
    ];
    for part in parts.iter().filter(|p| !p.is_empty()) {
        println!();
        part.iter().for_each(|line| println!("{}", plain(line)));
    }
    Ok(())
}

/// Проверки безопасности всех задач, цена и число тех, о чьих проверках известно: журнал плагина
/// короткий, и доля от всего расхода была бы занижена.
fn checked_tasks(board: &Board, runs: &[Run]) -> Result<(Reviews, u64, usize)> {
    let (mut all, mut price, mut tasks) = (Reviews::default(), 0, 0);
    let issues: HashSet<&str> = runs.iter().map(|r| r.issue.as_str()).collect();
    for issue in issues {
        let own = || runs.iter().filter(|r| r.issue == issue);
        let one = reviews(board, own())?;
        if one.count > 0 {
            all += &one;
            price += own().collect::<Sum>().spend.micros;
            tasks += 1;
        }
    }
    Ok((all, price, tasks))
}

pub(crate) fn show_sessions(board: &Board, home: &Path, project: PathBuf, tasks: &Door, json: bool) -> Result<()> {
    let issues = tasks.list()?;
    let queue = board.queue()?;
    let runs = board.runs(Timestamp::UNIX_EPOCH)?;
    let started = runs.into_iter().filter(|r| !r.side()).map(|r| (r.session, r.issue)).collect();
    let claude = queue_claude(board, home, &project);
    let known = sessions::Known { issues: &issues, queue: queue.as_ref(), started, marks: board.dir() };
    // Не прочитались комментарии — о вопросе не знаем: сессия остаётся «закончила».
    let asked = |id: &str| matches!(tasks.question(id), Ok(Some(_)));
    let all = sessions::overview(&claude, &known, Timestamp::now(), asked);
    println!("{}", if json { serde_json::to_string_pretty(&all)? } else { plain(&words::sessions(&all)) });
    Ok(())
}

/// `status --json`: очередь с доски и то, чего на доске нет.
#[derive(serde::Serialize)]
pub(crate) struct Said<'a> {
    #[serde(flatten)]
    pub(crate) queue: &'a Queue,
    pub(crate) outdated: bool,
    pub(crate) delayed: Vec<Delay>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) backup_failed: Option<String>,
}

/// Команда, разрешения на которую ждёт каждая отложенная из-за диалога задача.
fn asks(claude: &Claude, q: &Queue) -> HashMap<String, String> {
    let asked = |p: &Parked| {
        let session = p.session.as_deref().filter(|_| p.why == Why::Dialog)?;
        let mut journal = Journal::default();
        journal.read(&claude.of(session).account_dir(), &claude.full_id(session)?);
        Some((p.issue.clone(), words::asking(journal.asking()?)))
    };
    q.parked.iter().filter_map(asked).collect()
}

/// Строка о каждой задаче в работе: сколько идёт, что делается и когда агент писал в журнал.
pub(crate) fn live(board: &Board, claude: &Claude, q: &Queue) -> Result<HashMap<String, String>> {
    let now = Timestamp::now();
    let runs = board.runs(Timestamp::UNIX_EPOCH)?;
    let sleeps: Vec<Sleep> = board.note(spans::SLEEPS)?.unwrap_or_default();
    let running = board.running();
    // Занята ли сессия, важно только когда за неё сдал человек: тогда и спрашиваем Claude Code.
    let ask = running && q.jobs.iter().any(|j| q.handed.contains(&j.issue));
    let agents = if ask { claude.agents().unwrap_or_default() } else { Vec::new() };
    let mut out = HashMap::new();
    for job in &q.jobs {
        let mut journal = Journal::default();
        let known = job.session.as_deref().and_then(|s| Some((s, claude.full_id(s)?)));
        let pulse = known.and_then(|(session, full)| {
            journal.read(&claude.of(session).account_dir(), &full);
            journal.pulse_after(stop::read(board.dir(), &full).as_ref())
        });
        let own = runs.iter().filter(|r| r.issue == job.issue && !r.side());
        let from = own.map(|r| r.started).min().unwrap_or(job.since);
        let mut marks: Vec<Mark> = board.note(&spans::note(&job.issue))?.unwrap_or_default();
        if let Some(seen) = board.seen()?.filter(|_| !running) {
            spans::left(&mut marks, seen);
        }
        let asleep = spans::asleep(&sleeps, from, now);
        let quiet = journal.active().map(|at| now.duration_since(at) - spans::asleep(&sleeps, at, now));
        let agent = agents.iter().find(|a| job.session.as_ref() == Some(&a.id));
        let stand = bdvr::list::Signs {
            running,
            reviewing: q.reviewing.contains(&job.issue),
            by_person: q.handed.contains(&job.issue),
            ready: pulse.as_ref().is_some_and(|p| p.ready),
            ended: pulse.as_ref().is_some_and(|p| p.ended),
            busy: matches!(
                agent.map(bdvr::claude::Agent::state),
                Some(bdvr::engine::State::Working | bdvr::engine::State::Waiting)
            ),
            phase: marks.last().map(|m| m.phase),
        }
        .stand();
        let said = words::live(&words::Live {
            time: now.duration_since(from) - asleep - spans::split(&marks, &sleeps, from, now).closed,
            asleep,
            phase: marks.last().filter(|_| running).map(|m| m.phase),
            quiet,
            stand,
            doing: &plain(journal.doing()),
        });
        out.insert(job.issue.clone(), said);
    }
    Ok(out)
}

/// Сколько лимита потрачено и сколько его прошло по времени.
pub(crate) fn show_limits(board: &Board) -> Result<()> {
    let Some((at, limits)) = board.note::<(Timestamp, Limits)>(LIMITS)? else { return Ok(()) };
    let now = Timestamp::now();
    let age = now.duration_since(at);
    let old = if age >= STALE { format!(", {}", words::stale(age)) } else { String::new() };
    let week_limit = board.note::<How>(how::KEY)?.map_or(bdvr::settings::WEEK_LIMIT, |how| how.week_limit);
    for w in limits.0.iter().filter(|w| w.resets > now) {
        let limit =
            if w.span == bdvr::pace::Span::Week { format!(", предел {week_limit}%") } else { String::new() };
        println!(
            "лимит «{}»: {:.0}% потрачено{limit}, {:.0}% времени прошло, сброс {} (на {}){old}",
            w.name(),
            w.used,
            w.line(now),
            words::clock(w.resets),
            words::clock(at)
        );
    }
    Ok(())
}

/// Кладёт закрытые задачи в набор для сравнения. Исходный коммит — с которого их влила очередь.
pub(crate) fn bench_add(bench: &Bench, tasks: &Door, board: &Board, checks: &Path, ids: &[String]) -> Result<ExitCode> {
    let forest = Forest::new(tasks.list()?);
    let mut code = ExitCode::SUCCESS;
    for id in ids {
        let id = forest.resolve(id).with_context(|| format!("нет задачи {id}"))?;
        let is = forest.get(id).with_context(|| format!("нет задачи {id}"))?;
        let added = (|| {
            ensure!(is.closed(), "{id}: ещё не сделана");
            let spans: Vec<Span> = board.note(&revert::note(id))?.unwrap_or_default();
            let first = spans.first().with_context(|| format!("{id}: на доске нет границ её работы"))?;
            bench.add(is, &first.from, checks)
        })();
        match added {
            Ok(n) => println!("{id}: в наборе, проверок {n}"),
            Err(e) => {
                println!("{}", plain(&format!("{e:#}")));
                code = ExitCode::FAILURE;
            }
        }
    }
    Ok(code)
}

pub(crate) fn show_setup(report: &setup::Report) {
    for l in &report.loaded {
        println!("{:>5} строк {:>6} знаков  {}", l.lines, l.chars, l.path);
    }
    if !report.loaded.is_empty() {
        println!("{:>5} строк {:>6} знаков  всего в начале каждой сессии\n", report.lines, report.chars);
    }
    for f in &report.findings {
        let mark = match f.level {
            setup::Level::Stop => "стоп",
            setup::Level::Fix => "исправить",
            setup::Level::Note => "к сведению",
        };
        println!("{mark}: {}\n    {}", f.what, f.how);
    }
    if report.ready() {
        println!("\nочередь начинать можно");
    } else {
        println!("\nочередь начинать нельзя: сначала уберите «стоп»");
    }
}

/// Одна сессия изучает проект и правит его инструкции. Ей хватает чтения и правки файлов:
/// команд она не запускает, поэтому потолок цены и разрешение на правки — весь её доступ.
pub(crate) fn apply_setup(
    home: &Path,
    project: &Path,
    account: &Path,
    main_account: bool,
    report: &setup::Report,
    model: &str,
    budget: f64,
) -> Result<ExitCode> {
    let mut claude = process::Command::new("claude");
    environ::limit(&mut claude, &environ::added(project));
    if main_account {
        // Основному аккаунту переменная мешает: с ней Claude Code ищет настройки не там.
        claude.env_remove("CLAUDE_CONFIG_DIR");
    }
    for var in bdvr::claude::SWAPS {
        claude.env_remove(var);
    }
    claude.env(bdvr::claude::NO_MEMORY.0, bdvr::claude::NO_MEMORY.1);
    let status = claude
        .current_dir(project)
        .args(["-p", &setup::prompt(report, budget), "--model", model])
        .args(["--tools", "Read,Grep,Glob,Edit,Write", "--permission-mode", "acceptEdits"])
        .args(["--strict-mcp-config", "--no-session-persistence", "--max-budget-usd", &budget.to_string()])
        // Настройки проекта могут запускать команды (хуки, apiKeyHelper): сессия настройки берёт
        // только настройки человека и идёт без хуков.
        .args(["--setting-sources", "user", "--settings", r#"{"disableAllHooks":true}"#])
        .stdin(Stdio::null())
        .status()
        .context("не запустился claude")?;
    ensure!(status.success(), "сессия настройки закончилась ошибкой");
    setup::runnable(project);
    setup::prime(project).context("короткая справка не записана")?;
    println!();
    let after = setup_report(home, project, account);
    show_setup(&after);
    println!(
        "\nправки не закоммичены: посмотрите git status и git diff и закоммитьте: сессии задач видят только коммит"
    );
    Ok(if after.ready() { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

/// Проверка проекта и компьютера одним отчётом.
pub(crate) fn setup_report(home: &Path, project: &Path, account: &Path) -> setup::Report {
    let mut report = setup::check(project);
    report.findings.extend(setup::main_branch(project, Flow::of(&config::layers(home, project).0).main()));
    report.findings.extend(setup::environment());
    report.findings.extend(setup::flow_skills(project, account));
    report.findings.sort_by_key(|f| f.level);
    report
}

pub(crate) fn spec(tasks: &Door, title: &str, name: Option<&str>, flags: &[String]) -> Result<()> {
    let id = tasks.spec(title, name, flags)?;
    println!("{id}");

    Ok(())
}

/// Что сказано в `bdvr bug`.
pub(crate) struct BugAsk {
    pub text: String,
    pub log: Option<PathBuf>,
    pub shot: Option<PathBuf>,
    pub dry_run: bool,
    pub new: bool,
    pub to: Option<String>,
    pub urgent: bool,
}

/// `main` — чья доска, `project` — где находка замечена: это может быть рабочая копия.
pub(crate) fn found(
    root: &Path,
    main: &Path,
    project: &Path,
    text: Option<&str>,
    files: &[PathBuf],
    drop: Option<u64>,
) -> Result<()> {
    let board = Board::open(root, main)?;
    if let Some(id) = drop {
        ensure!(board.drop_found(id)?, words::no_found(id));
        println!("{}", words::found_dropped(id));
    } else if text.is_some() || !files.is_empty() {
        // Негодный файл не теряет набранное: находка пишется без него.
        let (mut shots, mut refused) = (Vec::new(), Vec::new());
        for file in files {
            match found::open(file) {
                Ok(image) => shots.push(image),
                Err(e) => refused.push(format!("{e:#}")),
            }
        }
        let text = text.unwrap_or_default();
        let id = found::add(&board, project, text, &shots, Path::new("sips"), Timestamp::now())?;
        let Some(id) = id else {
            bail!(if refused.is_empty() { words::FOUND_EMPTY.to_owned() } else { refused.join("; ") });
        };
        println!("{}", words::found_added(id));
        ensure!(refused.is_empty(), words::shots_refused(id, &refused));
    } else {
        let all = board.found()?;
        if all.is_empty() {
            println!("{}", words::NOTHING_FOUND);
        }
        for one in all {
            println!("{}", plain(&words::found_line(&one)));
        }
        let draft = found::draft(&board)?;
        if draft.iter().any(|e| e.taken.is_none()) {
            println!();
            show_draft(&draft);
        }
    }
    Ok(())
}

fn show_draft(draft: &[found::Entry]) {
    for (i, entry) in draft.iter().enumerate() {
        println!("{}", plain(&words::found_entry(i + 1, entry)));
    }
    println!("{}", words::DRAFT_HOW);
}

/// Разбор находок: программа даёт их и открытые задачи, модель только читает, решает человек.
pub(crate) fn found_sort(root: &Path, home: &Path, project: PathBuf, tasks: &Door, dry_run: bool) -> Result<()> {
    let board = Board::open(root, &project)?;
    let findings = board.found()?;
    if findings.is_empty() {
        println!("{}", words::NOTHING_FOUND);
        return Ok(());
    }
    let issues = tasks.list()?;
    let mark = format!("{:x}", Timestamp::now().as_nanosecond());
    let prompt = found::prompt(&findings, &issues, &project, &mark);
    if dry_run {
        println!("{}", plain(&prompt));
        println!("{}", words::found_cost());
        return Ok(());
    }
    let _sorting = found::claim_sort(&board)?;
    println!("{}", words::found_cost());
    let claude = asker(home, project);
    let shots = board.dir().join(found::SHOTS);
    let question = Question {
        prompt,
        schema: found::SCHEMA,
        model: retro::MODEL,
        effort: retro::EFFORT,
        stranger: Some((&claude.project, retro::BUDGET)),
    };
    let pictured = findings.iter().any(|f| !f.shots.is_empty());
    let Reply { answer, spend, .. } = claude.ask_seeing(&question, pictured.then_some(shots.as_path()))?;
    board.reviewed("находки", spend, Timestamp::now())?;
    println!("разбор: {}", words::amount(&spend));
    let answer = answer.map_err(|e| anyhow!("{e}"))?;
    let draft = found::choose(answer, &findings, &tasks.list()?, &places::tracked(&claude.project))?;
    found::keep_draft(&board, &draft)?;
    show_draft(&draft);
    let late = board.found()?.iter().filter(|now| findings.iter().all(|f| f.id != now.id)).count();
    if late > 0 {
        println!("{}", words::found_late(late));
    }
    Ok(())
}

pub(crate) fn found_take(root: &Path, main: &Path, tasks: &Door, which: &str) -> Result<()> {
    let numbers = (which != "all")
        .then(|| which.split(',').map(|n| n.trim().parse()).collect::<Result<Vec<usize>, _>>())
        .transpose()
        .map_err(|_| anyhow!(words::bad_take(which)))?;
    found::take(&Board::open(root, main)?, tasks, numbers.as_deref(), &|line| println!("{}", plain(line)))
}

/// `project` — где баг замечен: это может быть рабочая копия, а задачи — в основной папке.
pub(crate) fn bug(root: &Path, project: &Path, tasks: &Door, ask: &BugAsk) -> Result<ExitCode> {
    let found = compose::gather(project, &ask.text, ask.log.as_deref(), ask.shot.as_deref())?;
    let title = found.text.lines().find(|l| *l != bug::HIDDEN).unwrap_or(&found.text);
    let title = words::title(title);
    let report = words::bug_report(&found);
    let main = work::main_tree(project);
    if let Some(id) = &ask.to {
        let all = tasks.list()?;
        let Some(old) = all.iter().find(|is| is.id == *id && !is.closed()).cloned() else {
            bail!(words::bug_target(id));
        };
        let note = words::bug_again(&report);
        if ask.dry_run {
            println!("{}", plain(&note));
        } else {
            tasks.append_notes(id, &note)?;
            println!("{}", words::bug_appended(id));
            advise(root, tasks, &main, ask.urgent, all, old)?;
        }
        return Ok(ExitCode::SUCCESS);
    }
    let all = tasks.list()?;
    let like = |other: &str| merge::alike(&title, other).is_some() || title.to_lowercase() == other.to_lowercase();
    let alike: Vec<(&str, String)> = all
        .iter()
        .filter(|is| !ask.new && is.issue_type == "bug" && !is.closed() && like(&is.title))
        .map(|is| (is.id.as_str(), plain(&is.title)))
        .collect();
    let alike: Vec<(&str, &str)> = alike.iter().map(|(id, title)| (*id, title.as_str())).collect();
    let mut text = format!("{report}\n\n{}", words::BUG_CRITERIA);
    // Исправленный вернулся: сессии начинать с прошлой правки, а не с нуля.
    let fixed = all.iter().filter(|is| is.issue_type == "bug" && is.closed() && like(&is.title));
    if let Some(fixed) = fixed.max_by_key(|is| (is.closed_at, is.created_at)) {
        text = format!("{}\n\n{text}", words::bug_fixed_before(&fixed.id));
    }
    if ask.dry_run {
        println!("{title}\n\n{text}");
    }
    if let Some((id, _)) = alike.first() {
        println!("{}", words::bug_alike(&alike, &again(id, &found.text, ask)));
        return Ok(if ask.dry_run { ExitCode::SUCCESS } else { ExitCode::FAILURE });
    }
    if !ask.dry_run {
        let id = tasks.bug(&title, &text, ask.urgent)?;
        println!("{}", words::bug_added(&id, &title, found.files.len()));
        let new = Issue {
            id,
            issue_type: "bug".to_owned(),
            description: text,
            labels: ask.urgent.then(|| URGENT_LABEL.to_owned()).into_iter().collect(),
            created_at: Timestamp::now(),
            ..Issue::default()
        };
        advise(root, tasks, &main, false, all, new)?;
    }
    Ok(ExitCode::SUCCESS)
}

/// Что сказать о записанном баге: повторы в его файлах и, если он срочный, попадёт ли в очередь.
/// `mark` — пометить срочным: новый заведён таким сразу.
fn advise(root: &Path, tasks: &Door, project: &Path, mark: bool, mut all: Vec<Issue>, mut bug: Issue) -> Result<()> {
    if mark {
        tasks.urgent(&bug.id)?;
        bug.labels.push(URGENT_LABEL.to_owned());
    }
    let (id, files) = (bug.id.clone(), forest::named(&bug.description));
    let urgent = bug.labels.iter().any(|l| l == URGENT_LABEL);
    let deferred = bug.status == Status::Deferred;
    // Заведённый только что в прочитанном списке ещё не стоит.
    all.retain(|is| is.id != id);
    all.push(bug);
    for (file, ids) in bug::repeated(&all, Timestamp::now()) {
        if files.contains(&file) {
            println!("{}", plain(&words::bug_repeated(&file, &ids)));
        }
    }
    if !urgent {
        return Ok(());
    }
    let board = Board::open(root, &work::main_folder(project))?;
    println!("{}", plain(&urgent_said(&board, &Forest::new(all), &id, deferred)?));
    Ok(())
}

/// Возьмёт ли очередь срочный баг `id`, а нет — что сделать.
pub(crate) fn urgent_said(board: &Board, forest: &Forest, id: &str, deferred: bool) -> Result<String> {
    let queue = board.queue()?;
    let taken = queue.as_ref().map(|q| {
        let inside = forest.set(&q.target).is_some_and(|s| s.0.iter().any(|r| r.id == id));
        (&q.target, inside.then(|| obstacle(q, forest, id)), board.running())
    });
    Ok(words::bug_urgent(id, deferred, taken))
}

/// Почему очередь не возьмёт задачу своей цели; `None` — возьмёт.
fn obstacle(queue: &Queue, forest: &Forest, id: &str) -> Option<String> {
    if queue.dropped.contains(id) {
        return Some(words::bug_dropped(id));
    }
    if let Some(p) = queue.parked(id) {
        return Some(words::bug_parked(p));
    }
    match forest.hold(id)? {
        // Начатое самой очередью она и продолжит, не прерывая.
        Hold::Working if queue.job(id).is_some() => None,
        Hold::Working => Some(words::bug_working(id)),
        hold => Some(words::bug_held(id, &hold)),
    }
}

/// Команда, которая допишет тот же баг в `id`.
fn again(id: &str, text: &str, ask: &BugAsk) -> String {
    let mut out = format!("bdvr bug --to {}", quoted(id));
    if ask.urgent {
        out += " --urgent";
    }
    for (flag, path) in [("--log", &ask.log), ("--shot", &ask.shot)] {
        if let Some(path) = path {
            out += &format!(" {flag} {}", quoted(&path.to_string_lossy()));
        }
    }
    format!("{out} -- {}", quoted(text))
}

/// Незакрытые задачи проекта по разделам экрана: печатает раз и выходит. Очередь не нужна.
pub(crate) fn list(root: &Path, home: &Path, project: &Path, tasks: &Door, deferred: bool) -> Result<()> {
    let project = work::main_folder(project);
    let board = Board::open(root, &project)?;
    let forest = Forest::new(tasks.list()?);
    let queue = board.queue()?;
    let running = board.running();
    let claude = queue_claude(&board, home, &project);
    // Слова задач вне очереди от сессий не зависят: без задач в ней Claude Code не зовём.
    let busy = queue.as_ref().is_some_and(|q| !q.jobs.is_empty() || !q.parked.is_empty());
    let agents = if busy {
        claude.agents().unwrap_or_else(|e| {
            eprintln!("bdvr: сессии не прочитались: {}", plain(&format!("{e:#}")));
            Vec::new()
        })
    } else {
        Vec::new()
    };
    let journals = claude.journals(queue.as_ref(), &mut HashMap::new());
    let delays = if running { board.delays()? } else { Vec::new() };
    let sleeps: Vec<Sleep> = board.note(spans::SLEEPS)?.unwrap_or_default();
    let mut marks = HashMap::new();
    for job in queue.iter().filter(|_| running).flat_map(|q| &q.jobs) {
        let own: Vec<Mark> = board.note(&spans::note(&job.issue))?.unwrap_or_default();
        marks.insert(job.issue.clone(), own);
    }
    let known = bdvr::list::Known {
        queue: queue.as_ref(),
        running,
        agents: &agents,
        journals: &journals,
        delays: &delays,
        marks: &marks,
        sleeps: &sleeps,
        now: Timestamp::now(),
    };
    if let Some(line) = queue.as_ref().and_then(|q| queue_line(q, running)) {
        println!("{line}\n");
    }
    let lines = bdvr::list::flat(&forest, &known);
    // Управляющие знаки и переносы из чужого текста не должны ломать строку задачи.
    let one_line = |text: &str| plain(&text.replace(['\n', '\t'], " "));
    let lines: Vec<_> = lines
        .into_iter()
        .map(|mut l| {
            (l.id, l.title, l.words) = (one_line(&l.id), one_line(&l.title), one_line(&l.words));
            l.waits_for = l.waits_for.iter().map(|b| one_line(b)).collect();
            l
        })
        .collect();
    println!("{}", words::listing(&lines, deferred));
    Ok(())
}

pub(crate) fn task_cmd(home: &Path, root: &Path, project: &Path, op: TaskOp) -> Result<()> {
    // Этим трём целое хранилище не нужно: им восстанавливают и пропавшее.
    match &op {
        TaskOp::Import { force, dry_run, from } => {
            return task_import(root, project, from.as_deref(), *force, *dry_run);
        }
        TaskOp::Backup => {
            let all = Store::backups(root, project)?;
            println!("{}", if all.is_empty() { words::BACKUP_NONE.to_owned() } else { words::backups(&all) });
            return Ok(());
        }
        TaskOp::Restore { copy } => return task_restore(root, project, copy),
        _ => {}
    }
    let who = tasks::author(project);
    let own = || -> Result<Store> {
        Ok(Store::open(root, project, &who)?.keeping(Keep::of(&config::layers(home, project).0)))
    };
    if let TaskOp::Export { file } = &op {
        println!("{}", words::exported(own()?.export(file)?, file));
        return Ok(());
    }
    // Без `.beads` вести задачи в bd негде: команды работают со своим хранилищем и до его выбора.
    let main = work::main_folder(project);
    let beads = Door::of(home, project)?.kind() == tasks::Kind::Beads && main.join(".beads").is_dir();
    let store = if beads { None } else { Some(own()?) };
    let door = Door::named(if beads { tasks::Kind::Beads } else { tasks::Kind::Own }, home, project);
    let forest = Forest::new(door.list()?);
    let (found, limit, json, none) = match &op {
        TaskOp::Show { issues, comments, log, json } => {
            // Сначала все ID: при неверном не печатается ничего.
            let issues = issues.iter().map(|id| task::resolve(&forest, id)).collect::<Result<Vec<_>>>()?;
            let (mut texts, mut values) = (Vec::new(), Vec::new());
            for is in issues.into_iter().filter_map(|id| forest.get(id)) {
                let said = door.thread(&is.id)?;
                ensure!(!*log || store.is_some(), words::TASK_NO_LOG);
                let log = store.as_ref().filter(|_| *log).map(|s| s.log(&is.id)).transpose()?;
                if *json {
                    values.push(task::show_json(&forest, is, &said, log.as_deref()));
                } else {
                    texts.push(task::show(&forest, is, &said, *comments, log.as_deref()));
                }
            }
            let out = if *json { task::printed(&values.into()) } else { texts.join("\n\n---\n\n") };
            println!("{out}");
            return Ok(());
        }
        TaskOp::List { epic, label, status, ready, json } => {
            let status = status.clone().map(Status::from);
            let filter = task::Filter { epic: epic.as_deref(), label: label.as_deref(), status, ready: *ready };
            (task::list(&forest, &filter)?, task::LISTED, *json, words::TASK_NONE)
        }
        TaskOp::Find { words: query, json } => {
            let found = task::find(&forest, &door.all_comments()?, &query.join(" "))?;
            (found, task::FOUND, *json, words::TASK_NOT_FOUND)
        }
        _ => {
            println!("{}", write::write(&door, &who, &forest, op)?);
            return Ok(());
        }
    };
    if json {
        println!("{}", task::printed(&found.into_iter().map(task::row_json).collect()));
    } else if found.is_empty() {
        println!("{none}");
    } else {
        println!("{}", task::lines(&found, limit));
    }
    Ok(())
}

/// Идущая очередь пишет в beads, и перенос рядом с ней потерял бы часть записанного.
fn task_import(root: &Path, project: &Path, from: Option<&Path>, force: bool, dry_run: bool) -> Result<()> {
    let main = work::main_folder(project);
    // Проверке без записи нечего заводить: доски может не быть.
    let has_board = Board::place(root, &main).join("board.db").exists();
    let board = (has_board || !dry_run).then(|| Board::open(root, &main)).transpose()?;
    ensure!(!board.as_ref().is_some_and(Board::running), words::IMPORT_QUEUE_RUNS);
    // Замок держится весь перенос: очередь не начнётся посреди него.
    let _lock = board.filter(|_| !dry_run).map(|board| board.lock()).transpose()?;
    let moved = match from {
        Some(file) => migrate::load(root, &main, file, force, dry_run)?,
        None => migrate::run(root, &main, force, dry_run)?,
    };
    println!("{}", words::tasks_moved(&moved));
    Ok(())
}

/// Идущая очередь пишет в хранилище: замена базы посреди неё потеряла бы сделанное.
fn task_restore(root: &Path, project: &Path, copy: &str) -> Result<()> {
    let main = work::main_folder(project);
    let board = Board::open(root, &main)?;
    ensure!(!board.running(), words::RESTORE_QUEUE_RUNS);
    let _lock = board.lock()?;
    let done = Store::restore(root, &main, copy, &tasks::author(project))?;
    println!("{}", words::restored(copy, &done));
    Ok(())
}

pub(crate) fn next(root: &Path, project: &Path, tasks: &Door, target: TargetArgs) -> Result<()> {
    let forest = Forest::new(tasks.list()?);
    // Доска одна на проект, из какой бы рабочей копии ни звали.
    let led = merge::taken(&Board::open(root, &work::main_folder(project))?)?;
    show_next(&forest, &target.resolve(&forest)?, &led)?;

    Ok(())
}

// 1 занят найденными ошибками, поэтому любой сбой здесь — 2, как у неверных аргументов.
pub(crate) fn check(root: &Path, project: &Path, tasks: Result<Door>, target: &TargetArgs, json: bool) -> ExitCode {
    let done = tasks.and_then(|tasks| check_cmd(root, project, &tasks, target, json));
    done.unwrap_or_else(|e| {
        eprintln!("bdvr: {e:#}");
        ExitCode::from(2)
    })
}

pub(crate) fn sessions(root: &Path, home: &Path, project: &Path, tasks: &Door, json: bool) -> Result<()> {
    let project = work::main_folder(project);
    let board = Board::open(root, &project)?;
    show_sessions(&board, home, project, tasks, json)?;

    Ok(())
}

pub(crate) fn status(root: &Path, home: &Path, project: PathBuf, json: bool) -> Result<()> {
    let board = Board::open(root, &project)?;
    let backup_failed = Store::backup_trouble(root, &project);
    // Записи умершего процесса — уже не решения очереди.
    let delayed = if board.running() { board.delays()? } else { Vec::new() };
    match board.queue()? {
        Some(q) if json => {
            let said = Said { queue: &q, outdated: board.outdated(), delayed, backup_failed };
            println!("{}", serde_json::to_string_pretty(&said)?);
        }
        Some(q) => {
            if let Some(why) = &backup_failed {
                println!("{}", plain(&words::backup_failed(why)));
            }
            if board.outdated() {
                println!("{}", words::OUTDATED);
            }
            let claude = queue_claude(&board, home, &project);
            show_queue(&q, board.running(), &live(&board, &claude, &q)?, &asks(&claude, &q));
            delayed.iter().for_each(|d| println!("{}", words::delay(d)));
            show_limits(&board)?;
        }
        None if json => println!("null"),
        None => {
            if let Some(why) = &backup_failed {
                println!("{}", plain(&words::backup_failed(why)));
            }
            println!("очереди нет");
        }
    }

    Ok(())
}

/// Проекты с очередью по доскам в `root`. Чужие доски только читаются.
pub(crate) fn status_all(root: &Path, json: bool) -> Result<()> {
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries.collect::<io::Result<Vec<_>>>()?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e).with_context(|| format!("не прочитать {}", root.display())),
    };
    let mut all: Vec<Project> =
        entries.iter().map(|e| e.path()).filter(|dir| dir.join("board.db").exists()).filter_map(look).collect();
    all.sort_by(|a, b| (a.state, &a.name, &a.path).cmp(&(b.state, &b.name, &b.path)));
    if json {
        println!("{}", serde_json::to_string_pretty(&all)?);
    } else if all.is_empty() {
        println!("очередей нет");
    } else {
        all.iter().for_each(|p| println!("{}", plain(&words::project(p))));
    }
    Ok(())
}

/// Что сказать о доске в папке `dir`; `None` — очереди на ней нет или проект удалён.
fn look(dir: PathBuf) -> Option<Project> {
    let folder = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let peek = match Board::peek(&dir) {
        Ok(peek) => peek,
        Err(e) => return Some(Project::unreadable(folder, format!("{e:#}"))),
    };
    let queue = peek.queue?;
    // Старое имя папки бывает общим у двух путей: берём тот, что ещё есть.
    let path = peek.projects.iter().rev().find(|p| p.is_dir()).cloned();
    if path.is_none() && !peek.projects.is_empty() {
        return None;
    }
    let needs = needs(&queue, peek.running, &peek.demands);
    let state = if !needs.tasks.is_empty() {
        Standing::Waits
    } else if needs.stands {
        Standing::Stands
    } else {
        Standing::Runs
    };
    let why = (state == Standing::Stands)
        .then(|| queue.pause.as_ref().map_or_else(|| words::NOBODY.to_owned(), words::stands));
    let next = match state {
        Standing::Waits => Some("bdvr status".to_owned()),
        Standing::Stands => Some(queue.pause.as_ref().map_or_else(|| "bdvr resume".to_owned(), words::go_on)),
        Standing::Runs | Standing::Unreadable => None,
    };
    let command = path.as_ref().zip(next).map(|(path, next)| words::at_project(&next, path));
    let name = path.as_deref().and_then(Path::file_name).map_or(folder, |n| n.to_string_lossy().into_owned());
    Some(Project {
        name,
        path,
        state,
        why,
        working: queue.jobs.len(),
        done: queue.done.len(),
        waiting: needs.tasks.iter().map(|p| p.issue.clone()).collect(),
        command,
        error: None,
    })
}

pub(crate) fn log(root: &Path, project: &Path, tasks: &Door, issue: Option<String>) -> Result<()> {
    let id = issue.map(|i| find(tasks, &i)).transpose()?;
    show_log(&Board::open(root, project)?, id.as_deref())?;

    Ok(())
}

pub(crate) fn flaky(root: &Path, project: &Path, clear: bool) -> Result<()> {
    let board = Board::open(root, project)?;
    if clear {
        board.clear_flaky()?;
        println!("список нестабильных проверок пуст");
    } else {
        show_flaky(&board)?;
    }

    Ok(())
}

pub(crate) fn spend(
    root: &Path,
    home: &Path,
    project: PathBuf,
    tasks: &Door,
    issue: Option<String>,
    since: Option<String>,
    json: bool,
) -> Result<ExitCode> {
    let day = match since.as_deref() {
        None => None,
        Some(text) => match digest::date(text) {
            Some(day) => Some((text, day)),
            None => {
                eprintln!("bdvr: {}", words::since_bad(text));
                return Ok(ExitCode::from(2));
            }
        },
    };
    ensure!(day.is_none() || issue.is_none(), "--since сравнивает всю доску: без ID задачи");
    let id = issue.map(|i| find(tasks, &i)).transpose()?;
    let board = Board::open(root, &project)?;
    let claude = queue_claude(&board, home, &project);
    // Дата включительно: начало этого дня по часам этого Mac.
    let compare = match day {
        Some((text, day)) => {
            let from = day.to_datetime(Time::midnight()).to_zoned_datetime(TimeZone::system())?.timestamp();
            Some((text, summary::around(&board, from)?))
        }
        None => None,
    };
    match id {
        _ if json => {
            let runs = spent(&board, &claude, id.as_deref())?;
            let all = match id {
                Some(_) => serde_json::to_value(&runs)?,
                None => {
                    let mut all = serde_json::json!({
                        "runs": runs,
                        "purposes": summary::by_purpose(&board)?,
                        "returns": summary::returns(&board)?,
                        "models": summary::by_model(&board)?,
                    });
                    if let Some((text, (before, after))) = &compare {
                        all["since"] = serde_json::json!({ "day": text, "before": before, "after": after });
                    }
                    all
                }
            };
            println!("{}", serde_json::to_string_pretty(&all)?);
        }
        Some(id) => show_study(&board, &claude, &id)?,
        None => show_spend(&board, &claude, compare.as_ref().map(|(text, pair)| (*text, pair)))?,
    }

    Ok(ExitCode::SUCCESS)
}

pub(crate) fn digest(root: &Path, project: &Path, since: Option<String>, json: bool) -> Result<()> {
    let now = ZonedDateTime::now();
    let from = digest::since(since.as_deref(), &now)?;
    let board = Board::open(root, project)?;
    let mut all = digest::collect(&board, from, now.timestamp(), board.running())?;
    let work = Work { project: project.to_owned(), into: String::new(), base: None, agreed: None, build: vec![] };
    // Отправленного человеком на доске нет. Не вышло посмотреть — лучше напомнить лишний раз.
    all.held.retain(|held| remote::waits(&work, &held.server, &held.branch).unwrap_or(true));
    println!("{}", if json { all.json()? } else { words::digest(&all) });

    Ok(())
}

#[expect(clippy::too_many_arguments, reason = "поля команды, как их разобрал clap")]
pub(crate) fn bench(
    root: &Path,
    home: &Path,
    project: &Path,
    tasks: &Door,
    set: String,
    add: Vec<String>,
    model: Option<String>,
    effort: Option<String>,
    runs: u32,
    cap: u32,
    agree: Option<u32>,
) -> Result<ExitCode> {
    let board = Board::open(root, project)?;
    let account = claude::account_from_env(home);
    let claude = Claude {
        account,
        home: home.to_path_buf(),
        project: project.to_path_buf(),
        in_place: true,
        marks: None,
        session: Session::of(&config::layers(home, project).0),
        away: Vec::new(),
    };
    let bench = Bench::open(&claude, board.dir(), &set)?;
    if !add.is_empty() {
        return bench_add(&bench, tasks, &board, &accept::root(home), &add);
    }
    let rounds = bench.rounds()?;
    let (Some(model), Some(effort)) = (model, effort) else {
        let tasks = bench.tasks()?;
        println!("в наборе {set} задач: {}", tasks.len());
        tasks.iter().for_each(|t| println!("  {} {}", t.id, plain(&t.title)));
        if let Some((new, old)) = rounds.split_last() {
            println!("{}", words::bench_table(new, old.last()));
        }
        return Ok(ExitCode::SUCCESS);
    };
    let tasks = bench.tasks()?.len();
    ensure!(tasks > 0, "набор {set} пуст: bdvr bench {set} --add <закрытая задача>");
    let bound = bench::bound(tasks, runs, cap, &model);
    println!("{}", words::bench_bound(&bound, cap));
    if agree != Some(bound.dollars) {
        println!("{}", words::bench_agree(bound.dollars));
        return Ok(ExitCode::from(WAITS));
    }
    let round = bench.run(&model, &effort, runs, cap, &|task, cell| {
        let spend = Spend { micros: cell.micros, input: cell.tokens, ..Spend::default() };
        // Сделанное дороже записи на доску: не записалось — прогон идёт дальше.
        if let Err(e) = board.reviewed("замер", spend, Timestamp::now()) {
            eprintln!("расход не записан на доску: {e:#}");
        }
        let took = words::lasted(SignedDuration::from_secs(i64::try_from(cell.secs).unwrap_or_default()));
        let end = if cell.accepted { "принята" } else { "не принята" };
        println!("{}: {end}, {}, {took}", task.id, words::amount(&spend));
    })?;
    println!("{}", words::bench_table(&round, rounds.last()));

    Ok(ExitCode::SUCCESS)
}

pub(crate) fn tidy_every(root: &Path, project: &Path, n: u32) -> Result<()> {
    tidy::every(&Board::open(root, project)?, n)?;
    println!("{}", words::tidy_every(n));

    Ok(())
}

pub(crate) fn tidy_dry_run(project: &Path, tasks: &Door) -> Result<()> {
    let spots = tidy::fresh(tidy::scan(project), &tasks.list()?, &[]);
    if spots.is_empty() {
        println!("{}", words::TIDY_NOTHING);
    }
    spots.iter().for_each(|s| println!("{}", plain(&words::spot(s))));

    Ok(())
}

/// `Claude` для короткого вопроса вне очереди.
fn asker(home: &Path, project: PathBuf) -> Claude {
    Claude {
        account: claude::account_from_env(home),
        home: home.to_path_buf(),
        project,
        in_place: false,
        marks: None,
        session: Default::default(),
        away: Vec::new(),
    }
}

pub(crate) fn arch_every(root: &Path, project: &Path, n: u32) -> Result<()> {
    arch::every(&Board::open(root, project)?, n)?;
    println!("{}", words::arch_every(n));

    Ok(())
}

pub(crate) fn arch(root: &Path, home: &Path, project: PathBuf, tasks: &Door) -> Result<()> {
    let board = Board::open(root, &project)?;
    let claude = asker(home, project);
    let issues = tasks.list()?;
    println!("{}", words::arch_cost());
    let mark = format!("{:x}", Timestamp::now().as_nanosecond());
    let Reply { answer, spend, .. } = claude.ask(&Question {
        prompt: arch::prompt(&issues, &arch::hot(&claude.project, &issues), &mark),
        schema: arch::SCHEMA,
        model: arch::MODEL,
        effort: arch::EFFORT,
        stranger: Some((&claude.project, arch::BUDGET)),
    })?;
    board.reviewed("архитектура", spend, Timestamp::now())?;
    println!("архитектура: {}", words::amount(&spend));
    let items = arch::choose(answer.map_err(|e| anyhow!("{e}"))?, &issues)?;
    arch::keep(&board, &items)?;
    for (i, item) in items.iter().enumerate() {
        println!("{}", plain(&words::arch_item(i + 1, item)).trim_end());
    }
    println!("{}", if items.is_empty() { words::ARCH_NONE } else { words::arch_how() });

    Ok(())
}

pub(crate) fn arch_take(root: &Path, project: &Path, tasks: &Door, number: usize) -> Result<()> {
    let items = arch::kept(&Board::open(root, project)?)?;
    let Some(item) = number.checked_sub(1).and_then(|i| items.get(i)) else {
        bail!("пункта {number} нет: пунктов {}. Новая проверка: bdvr arch", items.len());
    };
    if let Some(id) = item.taken(&tasks.list()?) {
        bail!("пункт {number} уже стал эпиком {id}");
    }
    let id = tasks.spec(&item.title, None, &[format!("--description={}", item.description())])?;
    tasks.defer(&id).with_context(|| format!("эпик {id} заведён, но не отложен"))?;
    println!("{}", words::arch_taken(&id));

    Ok(())
}

pub(crate) fn retro(
    root: &Path,
    home: &Path,
    project: PathBuf,
    tasks: &Door,
    epic: Option<String>,
    since: Option<String>,
    dry_run: bool,
) -> Result<()> {
    let board = Board::open(root, &project)?;
    let scope = match epic {
        Some(id) => {
            let issues = tasks.list()?;
            let found = issues.iter().find(|i| i.id == id).with_context(|| format!("нет задачи {id}"))?;
            ensure!(found.closed(), "эпик {id} ещё не закрыт");
            retro::Scope::Epics(vec![id])
        }
        None => retro::Scope::Since(match since {
            Some(text) => digest::since(Some(&text), &ZonedDateTime::now())?,
            None => retro::last(&board)?,
        }),
    };
    if dry_run {
        let evidence = retro_evidence(&board, tasks, &scope)?;
        let listed = if evidence.is_empty() { words::RETRO_EMPTY.to_owned() } else { words::retro_list(&evidence) };
        println!("{}", plain(&listed));
        println!("{}", words::retro_cost());
        return Ok(());
    }
    let claude = asker(home, project);
    retro_up(&board, tasks, &claude, &scope, &|text| println!("{}", plain(text)))
}

pub(crate) fn retro_take(root: &Path, project: &Path, tasks: &Door, number: usize) -> Result<()> {
    let items = retro::kept(&Board::open(root, project)?)?;
    let Some(item) = number.checked_sub(1).and_then(|i| items.get(i)) else {
        bail!("предложения {number} нет: предложений {}. Новый разбор: bdvr retro", items.len());
    };
    if let Some(id) = item.taken(&tasks.list()?) {
        bail!("предложение {number} уже стало задачей {id}");
    }
    let id = tasks.found(None, &item.title, &item.description())?;
    println!("{}", words::retro_taken(&id));

    Ok(())
}

pub(crate) fn tidy(root: &Path, home: &Path, project: PathBuf, tasks: &Door) -> Result<()> {
    let board = Board::open(root, &project)?;
    let claude = asker(home, project);
    tidy_up(&board, tasks, &claude, &|text| println!("{}", plain(text)))?;

    Ok(())
}

/// `bdvr clean`: список мусора, а с `yes` — удаление.
pub(crate) fn clean(root: &Path, home: &Path, project: &Path, tasks: &Door, yes: bool) -> Result<()> {
    let (layers, skipped) = config::layers(home, project);
    skipped.iter().for_each(|why| eprintln!("bdvr: {why}"));
    let value = |key| settings::find(key).ok().map(|e| settings::resolve(e, &layers).0);
    let named = value("queue.base").and_then(|v| v.text().map(str::to_owned));
    let log_days = value("queue.log_days").and_then(|v| v.int()).unwrap_or(settings::LOG_DAYS);
    let keep_days = value("found.keep_days").and_then(|v| v.int()).unwrap_or(settings::KEEP_DAYS);
    // Как в `undo`: фильтры, подложенные после согласия, `git status` не выполнит.
    let dir = Board::place(root, project);
    let agreed = match dir.join("board.db").is_file() {
        true => Board::open(root, project)?.note::<Prints>(GIT)?,
        false => None,
    };
    let agreed = match agreed {
        Some(prints) => prints,
        None => work::git_prints(project)?,
    };
    let agreed = Some(Arc::new(agreed));
    let mut work = Work { project: project.to_owned(), into: String::new(), base: None, agreed, build: vec![] };
    let candidates: &[&str] = &[setup::BASE, "main", "master"];
    let candidates = named.as_deref().map_or_else(|| candidates.to_vec(), |n| vec![n]);
    for name in candidates {
        if work.has(name)? {
            work.base = Some(name.to_owned());
            break;
        }
    }
    let mut servers = dolt::lost();
    // Со своим хранилищем свои серверы проект не ищет; чужие брошенные убирает по-прежнему.
    if tasks.kind() == tasks::Kind::Own {
        servers.retain(|s| !s.project.starts_with(project));
    }
    let clean = Clean { work, root: root.to_owned(), log_days, keep_days, now: Timestamp::now(), servers };
    let found = clean.scan(&tasks.list()?)?;
    if clean.work.base.is_none() {
        println!("{}", plain(&words::clean_no_base(named.as_deref())));
    }
    let kept = if yes {
        let done = clean.remove(&found.items, &tasks.list()?, &|line| println!("{}", plain(line)))?;
        if done.count == 0 {
            println!("{}", words::CLEAN_NOTHING);
        } else {
            println!("{}", words::clean_freed(done.count, done.freed));
        }
        // Причины из списка `--yes` тоже называет.
        let mut kept = found.kept;
        done.kept.into_iter().for_each(|line| {
            if !kept.contains(&line) {
                kept.push(line);
            }
        });
        kept
    } else {
        if found.items.is_empty() {
            println!("{}", words::CLEAN_NOTHING);
        } else {
            println!("{}", words::CLEAN_FOUND);
            found.items.iter().for_each(|i| println!("  {}", plain(&i.line())));
            println!("{}", words::clean_total(found.items.len(), found.items.iter().map(|i| i.size).sum()));
        }
        found.kept
    };
    if !kept.is_empty() {
        println!("{}", words::CLEAN_KEPT);
        kept.iter().for_each(|line| println!("  {}", plain(line)));
    }
    // После удаления: отчёт о том, что в проекте осталось.
    let report = clean.report(&tasks.list()?)?;
    if !report.doubt.is_empty() {
        println!("{}", words::CLEAN_DOUBT);
        report.doubt.iter().for_each(|d| println!("  {}", plain(&words::clean_doubt(&d.what, d.why, d.size))));
    }
    if !report.stale.is_empty() {
        println!("{}", words::CLEAN_STALE);
        report.stale.iter().for_each(|s| println!("  {}", plain(&words::clean_stale(&s.file, s.line, &s.path))));
    }
    Ok(())
}

/// Ставит задачам метку режима. Все проверяются раньше первой правки: команда не остаётся сделанной наполовину.
pub(crate) fn mode(root: &Path, project: &Path, tasks: &Door, mode: Mode, issues: &[String]) -> Result<()> {
    let queue = Board::open(root, project)?.queue()?;
    let forest = Forest::new(tasks.list()?);
    let mut found = Vec::new();
    for issue in issues {
        let id = find(tasks, issue)?;
        let is = forest.get(&id).with_context(|| format!("{id}: задачи нет в списке"))?;
        ensure!(!is.closed(), "{id}: задача уже закрыта");
        ensure!(is.issue_type != "epic", "{id} — эпик: режим ставят его задачам");
        let coded = queue.as_ref().is_some_and(|q| {
            q.job(&id).is_some() || q.parked(&id).is_some_and(|p| p.session.is_some() && !p.why.plans())
        });
        ensure!(mode != Mode::Steps || !coded, "{id}: код уже пишут, план составлять поздно");
        let yours = queue.as_ref().is_some_and(|q| q.mine.contains(&id));
        ensure!(!yours, "{id}: код пишете вы: сначала bdvr mine {id} --agent");
        found.push(is);
    }
    let own = match mode {
        Mode::Steps => Some(rate::STEPS),
        Mode::Stop => Some(rate::STOP),
        Mode::Auto => Some(rate::AUTO),
    };
    for is in found {
        let has = |label: &str| is.labels.iter().any(|l| l == label);
        // Сначала новая метка: упавшая посреди команда не оставит задачу без остановки.
        if let Some(label) = own.filter(|l| !has(l)) {
            tasks.label(&is.id, label)?;
        }
        for label in rate::MODES.into_iter().filter(|l| Some(*l) != own && has(l)) {
            tasks.unlabel(&is.id, label)?;
        }
        println!("{}: {}", is.id, words::mode(own));
    }
    Ok(())
}

pub(crate) fn drop_one(root: &Path, home: &Path, project: &Path, tasks: &Door, issue: &str) -> Result<()> {
    let board = Board::open(root, project)?;
    let id = find(tasks, issue)?;
    println!("{id}: {}", drop_task(&board, &queue_claude(&board, home, project), tasks, &id)?);

    Ok(())
}

pub(crate) fn merge(
    root: &Path,
    home: &Path,
    project: &Path,
    tasks: &Door,
    issues: &[String],
    dry_run: bool,
) -> Result<()> {
    let project = work::main_folder(project);
    let board = Board::open(root, &project)?;
    merge_cmd(&project, tasks, &accept::root(home), &board, issues, dry_run)?;

    Ok(())
}

#[expect(clippy::too_many_arguments, reason = "поля команды, как их разобрал clap")]
pub(crate) fn setup(
    home: &Path,
    project: PathBuf,
    json: bool,
    accept: bool,
    skills: bool,
    force: bool,
    prompt: bool,
    apply: bool,
    model: String,
    budget: f64,
) -> Result<ExitCode> {
    let other = claude::account_from_env(home);
    let account = other.clone().unwrap_or_else(|| home.join(".claude"));
    if accept {
        let done = setup::accept(&project)?;
        done.moved.iter().for_each(|name| println!("перенесён: {name}"));
        done.kept.iter().for_each(|name| println!("черновик не тронут, такой файл уже есть: {name}"));
        if done.moved.is_empty() && done.kept.is_empty() {
            println!("черновиков нет");
        }
        return Ok(ExitCode::SUCCESS);
    }
    if skills {
        let done = setup::install(&project, force)?;
        println!("{}", words::skills_installed(&done.placed, &done.kept));
        let shared = setup::flow_skills(&project, &account).into_iter().filter(|f| f.kind == setup::Kind::SharedSkills);
        shared.for_each(|f| println!("{}\n  {}", f.what, f.how));
        return Ok(ExitCode::SUCCESS);
    }
    adopt(home, &project, !json && !prompt)?;
    let report = setup_report(home, &project, &account);
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else if prompt {
        println!("{}", setup::prompt(&report, budget));
    } else if apply {
        return apply_setup(home, &project, &account, other.is_none(), &report, &model, budget);
    } else {
        show_setup(&report);
        println!("{}", words::withheld(&environ::withheld(&environ::added(&project)), &environ::file(&project)));
    }
    if !report.ready() {
        return Ok(ExitCode::FAILURE);
    }

    Ok(ExitCode::SUCCESS)
}
