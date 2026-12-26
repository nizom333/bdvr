//! Выходы из работы, что не прошла проверку: убрать критерий, по которому она не проходит. Отдать её
//! модели сильнее решает `engine`, а этот пишет вне очереди: в проверки, задачу и доску.

use std::path::Path;

use anyhow::{Context, Result, bail};
use jiff::Timestamp;

use crate::accept::{self, Check, Prints};
use crate::board::Board;
use crate::engine::Why;
use crate::finish::Flaw;
use crate::store::Edit;
use crate::tasks::Door;
use crate::words;

/// Проверка, которую не прошла работа; `None` — не прошла не одна, и «этого критерия» нет.
pub fn unmet<'a>(checks: &'a [Check], flaw: &Flaw) -> Option<&'a Check> {
    let Flaw::Accept { what, .. } = flaw else { return None };
    let failed = |c: &&Check| what.lines().any(|line| line.strip_prefix("- ") == Some(c.what.as_str()));
    let mut all = checks.iter().filter(failed);
    all.next().filter(|_| all.next().is_none())
}

/// Убирает из задачи критерий, по которому не проходит её работа, и пишет в ней, кто и почему.
/// Остальные проверит очередь: вызывающий шлёт ей `Demand::Retry`. Отдаёт текст критерия.
pub fn drop_criterion(
    root: &Path,
    project: &Path,
    board: &Board,
    tasks: &Door,
    issue: &str,
    why: Option<&str>,
) -> Result<String> {
    let queue = board.queue()?.context("очереди нет")?;
    let Some(Why::Check { flaw, .. }) = queue.parked(issue).map(|p| &p.why) else {
        bail!("{issue} не стоит на непройденной проверке: убирать нечего")
    };
    let checks = accept::list(root, project, issue)?;
    let Some(check) = unmet(&checks, flaw) else {
        bail!("{issue}: не прошедший критерий не один или это не приёмка: убирать нечего")
    };
    let all = tasks.list()?;
    let is = all.iter().find(|is| is.id == issue).with_context(|| format!("задачи {issue} нет"))?;
    let why = why.map(str::trim).filter(|why| !why.is_empty()).unwrap_or(words::DROPPED_WHY);
    let note = words::criterion_dropped(&check.what, &who(project), why);
    // Строка критерия в тексте задачи: иначе следующая сессия и ревью всё ещё требовали бы его.
    let without = |text: &str| {
        let own = |line: &str| line.trim().strip_prefix("- [ ]").is_some_and(|l| l.trim() == check.what);
        text.lines().any(own).then(|| text.lines().filter(|l| !own(l)).collect::<Vec<_>>().join("\n"))
    };
    let (description, acceptance) = (without(&is.description), without(&is.acceptance_criteria));
    // Запись — первой: оборванное посередине не должно оставить задачу без критерия молча.
    tasks.edit(
        issue,
        &Edit {
            description: description.as_deref(),
            acceptance: acceptance.as_deref(),
            append_notes: Some(&note),
            ..Edit::default()
        },
    )?;
    accept::remove(root, project, issue, Some(&check.name))?;
    // Из запомненного при запуске уходит только эта: чужую правку прочих очередь всё так же заметит.
    let key = accept::sealed_note(issue);
    if let Some(mut sealed) = board.note::<Option<Prints>>(&key)?.flatten() {
        sealed.remove(&check.name);
        board.put(&key, &Some(sealed))?;
    }
    board.tell(Timestamp::now(), Some(issue), &note)?;
    Ok(check.what.clone())
}

/// Имя из настроек git проекта, без него — пользователь системы.
fn who(project: &Path) -> String {
    let git = std::process::Command::new("git").args(["config", "user.name"]).current_dir(project).output();
    let named = git.ok().map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned());
    named.filter(|n| !n.is_empty()).or_else(|| std::env::var("USER").ok()).unwrap_or_else(|| "человек".into())
}
