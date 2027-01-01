//! Возврат влитой задачи целиком: ветка, доска, задача и отправка. Зовут `bdvr revert` и окно.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result};
use jiff::Timestamp;

use crate::accept::{Prints, later_note};
use crate::board::Board;
use crate::config;
use crate::dock;
use crate::finish;
use crate::flow::{Flow, Push};
use crate::forest::Forest;
use crate::model::{HUMAN_LABEL, Issue};
use crate::remote::{self, Sent};
use crate::revert::{self, Revert, Span, Undo};
use crate::settings::{self, Checks};
use crate::tasks::Door;
use crate::watch::plain;
use crate::words;
use crate::work::{self, GIT, Work};

/// Убирает работу задачи из `base` (без неё — из основной ветки). Сначала ветка, потом доска и задача. Очередь
/// может идти: ветку сдвигают, только если её вершина прежняя.
///
/// `Some` — отказ словами: в ветке тогда ничего не изменилось. Ход дела идёт в `say`.
pub fn task(
    root: &Path,
    home: &Path,
    project: &Path,
    tasks: &Door,
    issue: &str,
    base: Option<&str>,
    say: &dyn Fn(&str),
) -> Result<Option<String>> {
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
    let (files, skipped) = config::layers(home, project);
    skipped.iter().for_each(|why| eprintln!("bdvr: {why}"));
    let (build, flow, minutes) =
        (settings::Session::of(&files).build, Flow::of(&files), Checks::of(&files).task_minutes);
    let base = base.unwrap_or(flow.main());
    let agreed = Arc::new(agreed);
    let work =
        Work { project: project.to_owned(), into: base.to_owned(), base: None, agreed: Some(agreed.clone()), build };
    let mut spans: Vec<Span> = board.note(&revert::note(id))?.unwrap_or_default();
    let revert = Revert { work: &work, branch: base, issue: id, title: &title, logs: board.checks(id), minutes };
    let undock = |at: &Path| dock::clean(at, project).map(drop);
    let commit = match revert.run(&mut spans, say, &undock)? {
        Undo::Done { commit } => commit,
        Undo::Conflict { files } => return Ok(Some(plain(&words::revert_conflict(base, &files)))),
        Undo::Failed { code, tail } => return Ok(Some(plain(&words::revert_failed(base, code, &tail, minutes)))),
    };
    let said = words::reverted(base, &commit);
    say(&format!("{id}: {said}"));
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
    say(&format!("{id}: снова открыта с меткой {HUMAN_LABEL}: очередь сама её не возьмёт"));
    // Последним: сервер может молчать минутами, а откат к этому времени уже записан всюду. Своя ветка человека,
    // названная в `--base`, на сервер сама не уходит.
    if flow.push != Push::None && (base == flow.main() || Some(base) == flow.release.as_deref()) {
        // Адрес сервера и команда, что с ним говорит, — тоже настройки git: по несогласованным ничего не уходит.
        let same = finish::compare_git(None, &agreed, &work::git_prints(project)?, &|_| false, &[]);
        // О ветке с похожим на ключ — ещё и в ленту: терминал закроют, а напомнит о ней сводка.
        let told = |text: &str| {
            say(&plain(text));
            if words::held_branch(text).is_some()
                && let Err(e) = board.tell(Timestamp::now(), None, text)
            {
                eprintln!("{e:#}");
            }
        };
        if let Err(flaw) = same {
            say(&plain(&words::unsent(base, &words::flaw(&flaw))));
        } else if remote::deliver(&work, &flow, &commit, base, &told)? == Sent::Behind {
            say(&words::behind(base));
        }
    }
    Ok(None)
}
