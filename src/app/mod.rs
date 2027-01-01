//! Программа `bdvr`: код команд. Здесь — общее для коротких команд и очереди.

pub(crate) mod branches;
pub(crate) mod commands;
pub(crate) mod queue;
pub(crate) mod write;

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result, anyhow};
use bdvr::accept::Prints;
use bdvr::board::{Board, Demand, Run, Total};
use bdvr::claude::{Claude, Question, Reply};
use bdvr::clean::Clean;
use bdvr::config;
use bdvr::dolt;
use bdvr::engine::{Needs, Pause, Queue};
use bdvr::forest::{Forest, GROUP_PREFIX, Hold, Target};
use bdvr::journal::Journal;
use bdvr::report::{self, Report};
use bdvr::retro;
use bdvr::security::{self, Reviews};
use bdvr::settings::{self, Checks, Layer};
use bdvr::setup;
use bdvr::tasks::{self, Door};
use bdvr::tidy;
pub(crate) use bdvr::watch::{LIMITS, plain, queue_claude};
use bdvr::words;
use bdvr::work::{self, Work};
use jiff::Timestamp;

/// Код выхода очереди, которая ждёт человека.
pub(crate) const WAITS: u8 = 3;

/// Слово команды для оболочки в одинарных кавычках.
pub(crate) fn quoted(word: &str) -> String {
    format!("'{}'", word.replace('\'', "'\\''"))
}

/// Чего очередь ждёт от человека с учётом поручений, которые она ещё не прочитала.
pub(crate) fn needs<'a>(queue: &'a Queue, led: bool, demands: &[Demand]) -> Needs<'a> {
    let told: HashSet<&str> = demands
        .iter()
        .filter_map(|d| match d {
            Demand::Retry { issue }
            | Demand::Check { issue }
            | Demand::Stronger { issue }
            | Demand::Drop { issue }
            | Demand::Take { issue }
            | Demand::Give { issue } => Some(issue.as_str()),
            Demand::Answer { issue, .. } => Some(issue.as_str()),
            Demand::Pause
            | Demand::Begin { .. }
            | Demand::Resume { .. }
            | Demand::Stop
            | Demand::Call { .. }
            | Demand::Rules { .. }
            | Demand::Auto { .. }
            | Demand::Order { .. } => None,
        })
        .collect();
    let mut needs = queue.needs(led, &told);
    // Эти поручения очередь вот-вот прочтёт и пойдёт дальше или забудется.
    if led && demands.iter().any(|d| matches!(d, Demand::Resume { .. } | Demand::Stop)) {
        (needs.stands, needs.tasks) = (false, Vec::new());
    }
    needs
}

pub(crate) use bdvr::accept::sealed_note;

/// Запись доски: отпечатки приёмочных проверок задачи, отложенных до конца эпика. `sealed_note`
/// стирается с закрытием задачи, а эта живёт, пока эпик не пройдёт целиком.
pub(crate) fn later_note(issue: &str) -> String {
    format!("later {issue}")
}

/// Запись доски: запрещено ли последней сессии задачи запускать тесты. Настройку могли сменить, пока
/// сессия шла, а правило у неё прежнее.
pub(crate) fn untested_note(issue: &str) -> String {
    format!("untested {issue}")
}

/// Запись доски: хуки и настройки git, с которыми согласился человек (`work::git_prints`). Одна на
/// проект и живёт между запусками: своя у каждой задачи приняла бы за норму то, что подложила
/// предыдущая.
pub(crate) const GIT: &str = "git";

/// Сколько событий показывает `bdvr log`.
pub(crate) const LOG: u32 = 50;

/// Сроки проверок по настройкам, какие они сейчас: для команд мимо очереди.
pub(crate) fn checks_of(home: &Path, project: &Path) -> Checks {
    let (files, skipped) = config::layers(home, project);
    skipped.iter().for_each(|why| eprintln!("bdvr: {why}"));
    Checks::of(&files)
}

/// Задача по её номеру, можно коротко.
pub(crate) fn find(tasks: &Door, issue: &str) -> Result<String> {
    let forest = Forest::new(tasks.list()?);
    Ok(forest.resolve(issue).with_context(|| format!("нет задачи {issue}"))?.to_owned())
}

/// Отчёт задачи, если он сдан последней её сессией.
pub(crate) fn handed_in(board: &Board, issue: &str) -> Result<Option<Report>> {
    let began = board.runs(Timestamp::UNIX_EPOCH)?.iter().rfind(|r| r.issue == issue && !r.side()).map(|r| r.started);
    let report: Option<Report> = board.note(&report::note(issue))?;
    Ok(report.filter(|r| began.is_none_or(|at| r.at >= at)))
}

/// Отложенное в эпике или группе: в наборе его нет, а без этих строк молчание читалось бы как
/// «всё готово». У всего проекта отложенного бывает много, и оно ему не мешает.
pub(crate) fn put_off(forest: &Forest, target: &Target) -> Vec<String> {
    let mut out: Vec<String> = match target {
        Target::Epic(top) => deferred_epic(forest, top).into_iter().collect(),
        Target::Group(_) => Vec::new(),
        Target::Project => return Vec::new(),
    };
    for id in forest.put_off(target) {
        let why = forest.hold(id).map(|h| words::hold(&h)).unwrap_or_default();
        let title = plain(forest.get(id).map(|x| x.title.as_str()).unwrap_or_default());
        out.push(format!("‖ {id}  {title}  — {why}"));
    }
    out
}

/// Эпик отложен сам или вместе с тем, в чём лежит: очередь не возьмёт ничего из него.
pub(crate) fn deferred_epic(forest: &Forest, top: &str) -> Option<String> {
    let h = forest.hold(top)?;
    let whose = match &h {
        Hold::Deferred(whose) => whose,
        // `bd undefer` вернул бы её без чужой работы: слияние доделывает сама команда.
        Hold::Merging(..) | Hold::Splitting(_) => return Some(format!("{top}: {}", words::hold(&h))),
        _ => return None,
    };
    let back = whose.as_deref().unwrap_or(top);
    let undefer = bdvr::tasks::said("bd undefer", "bdvr task undefer");
    Some(format!("{top}: {} — очередь не возьмёт из него ничего. Вернуть: {undefer} {back}", words::hold(&h)))
}

/// Говорит человеку в терминале. О ветке с похожим на ключ — ещё и в ленту: терминал закроют, а напомнит о ней сводка.
pub(crate) fn told(board: &Board, text: &str) {
    println!("{}", plain(text));
    if words::held_branch(text).is_some()
        && let Err(e) = board.tell(Timestamp::now(), None, text)
    {
        eprintln!("{e:#}");
    }
}

/// Сессии задачи или всех задач. Итог обновляется из журнала, если сессия не закончена или разбора
/// у неё ещё нет.
pub(crate) fn spent(board: &Board, claude: &Claude, issue: Option<&str>) -> Result<Vec<Run>> {
    let runs = || -> Result<Vec<Run>> {
        let mut all = board.runs(Timestamp::UNIX_EPOCH)?;
        all.retain(|r| issue.is_none_or(|i| r.issue == i));
        Ok(all)
    };
    // Разбор без токенов, ходов или назначений записан прежней версией.
    let stale = |r: &&Run| {
        let s = &r.total.study;
        !r.side() && (r.ended.is_none() || s.all.tokens == 0 || s.turns.is_empty() || s.purposes.is_empty())
    };
    for r in runs()?.iter().filter(stale) {
        measure(board, claude, &r.session, None)?;
    }
    runs()
}

/// Читает журнал сессии и записывает её итог; журнала нет или он неполон — прежний итог остаётся.
pub(crate) fn measure(board: &Board, claude: &Claude, session: &str, ended: Option<Timestamp>) -> Result<Total> {
    let mut journal = Journal::default();
    if let Some(full) = claude.full_id(session) {
        journal.read(&claude.of(session).account_dir(), &full);
    }
    let known = board.runs(Timestamp::UNIX_EPOCH)?.into_iter().find(|r| r.session == session).map(|r| r.total);
    // Меньше запросов, чем уже учтено, — от переписки осталась часть: прежний итог вернее.
    let total = match known {
        Some(known) if journal.calls().is_empty() || journal.calls().len() < known.calls => known,
        _ if journal.calls().is_empty() => Total::default(),
        _ => Total::from(&journal),
    };
    board.measured(session, &total, ended)?;
    // Справочные цифры: из-за них ни задача, ни отчёт о расходе не срываются.
    let _ = secured(board, claude, session);
    Ok(total)
}

/// Дописывает на доску проверки безопасности сессии.
pub(crate) fn secured(board: &Board, claude: &Claude, session: &str) -> Result<()> {
    let known: Reviews = board.note(&security::note(session))?.unwrap_or_default();
    let mut now = known.clone();
    now.read(&claude.of(session).account_dir(), session);
    if now != known {
        board.put(&security::note(session), &now)?;
    }
    Ok(())
}

/// Проверки безопасности названных сессий вместе.
pub(crate) fn reviews<'a>(board: &Board, runs: impl IntoIterator<Item = &'a Run>) -> Result<Reviews> {
    let mut all = Reviews::default();
    for r in runs {
        all += &board.note::<Reviews>(&security::note(&r.session))?.unwrap_or_default();
    }
    Ok(all)
}

/// `asks` — чего ждут разрешения отложенные: только для `status`, вывод `run` остаётся в журнале.
pub(crate) fn show_queue(q: &Queue, running: bool, live: &HashMap<String, String>, asks: &HashMap<String, String>) {
    for p in &q.parked {
        println!("{}: {}", p.issue, plain(&words::parked(p)));
        if let Some(level) = q.raised(&p.issue) {
            println!("  {}", words::gave_up(level));
        }
        if let Some(asked) = asks.get(&p.issue) {
            println!("  {asked}");
        }
    }
    for j in &q.jobs {
        let state = if j.stopped { "остановлена" } else { "в работе" };
        let more = live.get(&j.issue).map(|l| format!(" · {l}")).unwrap_or_default();
        let raised = q.raised(&j.issue).map(|l| format!(" · {}", words::gave_up(l))).unwrap_or_default();
        println!("{}: {state}, сессия {}{raised}{more}", j.issue, j.session.as_deref().unwrap_or("—"));
    }
    if !q.done.is_empty() {
        println!("сделано: {}", q.done.join(", "));
    }
    if let Some(line) = queue_line(q, running) {
        println!("{line}");
    }
}

/// Очередь стоит или её никто не ведёт: этими словами говорят `bdvr status` и `bdvr list`.
pub(crate) fn queue_line(q: &Queue, running: bool) -> Option<String> {
    // В причине паузы бывает чужой текст: вывод проверки или bd.
    pause_line(q, running).map(|line| plain(&line))
}

fn pause_line(q: &Queue, running: bool) -> Option<String> {
    let nobody = || format!("{}. Продолжить: bdvr resume", words::NOBODY);
    match &q.pause {
        None if running => None,
        Some(why @ Pause::Budget { .. }) => Some(words::pause(why)),
        _ if !running && q.moving() => Some(nobody()),
        None => Some(nobody()),
        Some(why) if q.moving() => Some(format!("новых задач не берёт, начатые доводит: {}", words::pause(why))),
        Some(why) => Some(format!("очередь стоит: {}", words::pause(why))),
    }
}

/// Свидетельства трудностей за `scope`.
pub(crate) fn retro_evidence(board: &Board, tasks: &Door, scope: &retro::Scope) -> Result<Vec<retro::Evidence>> {
    retro::collect(board, &tasks.list()?, &tasks.all_comments()?, scope)
}

/// Уроки: программа собирает свидетельства, модель предлагает, задачей делает человек.
pub(crate) fn retro_up(
    board: &Board,
    tasks: &Door,
    claude: &Claude,
    scope: &retro::Scope,
    say: &dyn Fn(&str),
) -> Result<()> {
    let evidence = retro_evidence(board, tasks, scope)?;
    let now = Timestamp::now();
    if evidence.is_empty() {
        say(words::RETRO_EMPTY);
        return retro_pending(board, tasks, say);
    }
    say(&words::retro_cost());
    let shown = retro::shown(board)?;
    let mark = format!("{:x}", now.as_nanosecond());
    let Reply { answer, spend, .. } = claude.ask(&Question {
        prompt: retro::prompt(&evidence, &shown, &mark),
        schema: retro::SCHEMA,
        model: retro::MODEL,
        effort: retro::EFFORT,
        stranger: Some((&claude.project, retro::BUDGET)),
    })?;
    board.reviewed("уроки", spend, Timestamp::now())?;
    say(&format!("уроки: {}", words::amount(&spend)));
    let items = retro::choose(answer.map_err(|e| anyhow!("{e}"))?, &evidence, &shown)?;
    retro::keep(board, &items, now)?;
    if items.is_empty() {
        say(words::RETRO_NONE);
    }
    retro_pending(board, tasks, say)
}

/// Все ещё не взятые предложения, и этого разбора, и прежних.
fn retro_pending(board: &Board, tasks: &Door, say: &dyn Fn(&str)) -> Result<()> {
    let kept = retro::kept(board)?;
    if kept.is_empty() {
        return Ok(());
    }
    let issues = tasks.list()?;
    let free: Vec<_> = kept.iter().enumerate().filter(|(_, i)| i.taken(&issues).is_none()).collect();
    for (i, item) in &free {
        say(&words::retro_item(i + 1, item));
    }
    if !free.is_empty() {
        say(words::RETRO_HOW);
    }
    Ok(())
}

/// Уборка: скрипт находит места, модель выбирает, задачи ждут человека.
pub(crate) fn tidy_up(board: &Board, tasks: &Door, claude: &Claude, say: &dyn Fn(&str)) -> Result<()> {
    let issues = tasks.list()?;
    let working: Vec<String> = board.queue()?.iter().flat_map(|q| &q.jobs).map(|j| j.issue.clone()).collect();
    let spots = tidy::fresh(tidy::scan(&claude.project), &issues, &working);
    let defects = tidy::defects(board)?;
    if spots.is_empty() && defects.is_empty() {
        say(words::TIDY_NOTHING);
        return Ok(());
    }
    let mark = format!("{:x}", Timestamp::now().as_nanosecond());
    let Reply { answer, spend, .. } = claude.ask(&Question {
        prompt: tidy::prompt(&spots, &defects, &mark),
        schema: tidy::SCHEMA,
        model: tidy::MODEL,
        effort: tidy::EFFORT,
        stranger: Some((&claude.project, tidy::BUDGET)),
    })?;
    board.reviewed("уборка", spend, Timestamp::now())?;
    say(&format!("уборка: {}", words::amount(&spend)));
    let chores = tidy::choose(answer.map_err(|e| anyhow!("{e}"))?, &spots, &defects)?;
    let mut ids = Vec::new();
    for chore in &chores {
        let id = tasks.found(None, &chore.title, &chore.text)?;
        tasks.label(&id, &format!("{GROUP_PREFIX}{}", tidy::GROUP))?;
        let used: Vec<_> = chore.defects.iter().map(|i| &defects[*i]).collect();
        tidy::ruled(board, &used)?;
        say(&format!("заведена {id}: {}", chore.title));
        ids.push(id);
    }
    say(&if ids.is_empty() { words::TIDY_NONE.to_owned() } else { words::tidied(&ids) });
    Ok(())
}

/// Уборка проекта и, если основной ветки нет, слова об этом. `servers` — искать ли осиротевшие серверы
/// базы: ради них опрашиваются все процессы компьютера.
pub(crate) fn sweeper(
    root: &Path,
    project: &Path,
    tasks: &Door,
    layers: &[Layer],
    servers: bool,
) -> Result<(Clean, Option<String>)> {
    let value = |key| settings::find(key).ok().map(|e| settings::resolve(e, layers).0);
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
    let mut servers = if servers { dolt::lost() } else { Vec::new() };
    // Со своим хранилищем свои серверы проект не ищет; чужие брошенные убирает по-прежнему.
    if tasks.kind() == tasks::Kind::Own {
        servers.retain(|s| !s.project.starts_with(project));
    }
    let no_base = work.base.is_none().then(|| words::clean_no_base(named.as_deref()));
    let now = Timestamp::now();
    Ok((Clean { work, root: root.to_owned(), log_days, keep_days, now, servers, held: false }, no_base))
}
