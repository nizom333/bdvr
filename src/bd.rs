//! Задачи через `bd`. Код и комментарии пишут сами сессии; очередь — ответы человека, метки
//! сложности и закрытие задачи, чья работа влита.

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use jiff::Timestamp;
use serde::Deserialize;

use crate::dolt::{self, Down};
use crate::forest::{GROUP_PREFIX, Target};
use crate::model::{Issue, Status, URGENT_LABEL};
use crate::proc::{self, Cmd};
use crate::split;
use crate::store::{Comment, Edit, Id, New};

/// Метки комментариев: решение сессии, её вопрос и ответ на него.
const DECISION: &str = "DECISION:";
pub(crate) const QUESTION: &str = "QUESTION:";
pub(crate) const ANSWER: &str = "ANSWER:";

/// Все задачи проекта, закрытые тоже. Без `--flat` bd не слушает `--json`.
pub fn list(project: &Path) -> Result<Vec<Issue>> {
    let out = bd(project, &["--readonly", "list", "--flat", "--json", "--all", "-n", "0"])?;
    serde_json::from_str(&out).context("bd list: непонятный ответ")
}

/// Все поля всех задач, по строке JSON на задачу: со связями и метками, без комментариев.
pub fn export(project: &Path) -> Result<String> {
    bd(project, &["--readonly", "export", "--all"])
}

/// Строки запроса к базе: комментарии всех задач разом, а не по запуску на задачу.
pub fn select(project: &Path, query: &str) -> Result<Vec<serde_json::Map<String, serde_json::Value>>> {
    let out = bd(project, &["--readonly", "sql", "--json", query])?;
    let rows: Option<Vec<_>> = serde_json::from_str(&out).context("bd sql: непонятный ответ")?;
    Ok(rows.unwrap_or_default())
}

/// Начало ID задач проекта.
pub fn prefix(project: &Path) -> Result<String> {
    let prefix = bd(project, &["--readonly", "config", "get", "issue_prefix"])?.trim().to_owned();
    ensure!(!prefix.is_empty(), "у проекта нет issue_prefix: bd config set issue_prefix <имя>");
    Ok(prefix)
}

/// Последний вопрос задачи, если на него ещё не ответили.
pub fn question(project: &Path, issue: &str) -> Result<Option<String>> {
    Ok(unanswered(comments(project, issue)?.iter().map(String::as_str)))
}

/// Комментарии задачи от старых к новым.
pub fn comments(project: &Path, issue: &str) -> Result<Vec<String>> {
    Ok(thread(project, issue)?.into_iter().map(|c| c.text).collect())
}

/// Они же с автором и временем.
pub fn thread(project: &Path, issue: &str) -> Result<Vec<Comment>> {
    #[derive(Deserialize)]
    struct Said {
        text: String,
        #[serde(default)]
        author: String,
        #[serde(default)]
        created_at: Timestamp,
    }
    let out = bd(project, &["--readonly", "comments", issue, "--json"])?;
    let all: Option<Vec<Said>> = serde_json::from_str(&out).context("bd comments: непонятный ответ")?;
    Ok(all.into_iter().flatten().map(|c| Comment { at: c.created_at, who: c.author, text: c.text }).collect())
}

/// Комментарии всех задач разом — для поиска по ним: имя и время поиску не нужны.
pub fn all_comments(project: &Path) -> Result<HashMap<String, Vec<Comment>>> {
    let mut all: HashMap<String, Vec<Comment>> = HashMap::new();
    for row in select(project, "select issue_id, text from comments order by created_at, id")? {
        let field = |name: &str| row.get(name).and_then(|v| v.as_str()).unwrap_or_default().to_owned();
        let comment = Comment { at: Timestamp::UNIX_EPOCH, who: String::new(), text: field("text") };
        all.entry(field("issue_id")).or_default().push(comment);
    }
    Ok(all)
}

/// Заводит задачу командой `bdvr task new` и возвращает её ID.
pub fn new_task(project: &Path, new: &New) -> Result<String> {
    let mut args = vec!["create".to_owned(), format!("--title={}", new.title)];
    args.push(format!("--type={}", new.issue_type));
    args.push(format!("--priority={}", new.priority));
    match new.id {
        Id::In(parent) => args.push(format!("--parent={parent}")),
        Id::Any => {}
        // Не `bd create --id`: занятый ID он молча перезаписывает.
        Id::Named(_) => bail!("с beads слово для ID даёт только bdvr spec"),
    }
    let texts = [
        ("description", new.description),
        ("design", new.design),
        ("acceptance", new.acceptance),
        ("notes", new.notes),
    ];
    args.extend(texts.iter().filter(|(_, text)| !text.is_empty()).map(|(name, text)| format!("--{name}={text}")));
    if !new.labels.is_empty() {
        args.push(format!("--labels={}", new.labels.join(",")));
    }
    if !new.links.is_empty() {
        // Сразу при заведении: идущая очередь не должна застать ждущую задачу свободной.
        let on: Vec<&str> = new.links.iter().map(|(_, on)| *on).collect();
        args.push(format!("--deps={}", on.join(",")));
    }
    args.push("--silent".to_owned());
    let out = bd(project, &args.iter().map(String::as_str).collect::<Vec<_>>())?;
    Ok(proc::first_line(&out).context("bd create не назвал задачу")?.to_owned())
}

/// Меняет поля одной командой.
pub fn edit(project: &Path, issue: &str, edit: &Edit) -> Result<()> {
    let priority = edit.priority.map(|p| p.to_string());
    let fields = [
        ("--title", edit.title),
        ("--type", edit.issue_type),
        ("--description", edit.description),
        ("--design", edit.design),
        ("--acceptance", edit.acceptance),
        ("--notes", edit.notes),
        ("--append-notes", edit.append_notes),
        ("--status", edit.status.map(Status::name)),
        ("--priority", priority.as_deref()),
        ("--parent", edit.parent),
    ];
    let mut args = vec!["update", issue];
    args.extend(fields.iter().filter_map(|(flag, value)| value.map(|v| [*flag, v])).flatten());
    args.extend(edit.add_labels.iter().flat_map(|l| ["--add-label", l]));
    args.extend(edit.remove_labels.iter().flat_map(|l| ["--remove-label", l]));
    bd(project, &args).map(drop)
}

/// Связь вида `kind`: `issue` — от `on`.
pub fn link(project: &Path, issue: &str, kind: &str, on: &str) -> Result<()> {
    bd(project, &["dep", "add", issue, on, "--type", kind]).map(drop)
}

pub(crate) fn unanswered<'a>(texts: impl Iterator<Item = &'a str>) -> Option<String> {
    texts.fold(None, |open, text| match text.trim() {
        t if t.starts_with(QUESTION) => Some(t[QUESTION.len()..].trim().to_owned()),
        t if t.starts_with(ANSWER) => None,
        _ => open,
    })
}

/// Записывает ответ человека к задаче.
pub fn answer(project: &Path, issue: &str, text: &str) -> Result<()> {
    bd(project, &["comments", "add", issue, &format!("{ANSWER} {text}")]).map(drop)
}

pub fn close(project: &Path, issue: &str) -> Result<()> {
    bd(project, &["close", issue]).map(drop)
}

/// Закрывает дело человека. Его могли закрыть в другой сессии: повтор — не ошибка.
pub fn close_own(project: &Path, issue: &str) -> Result<()> {
    unless_closed(close(project, issue), issue, || list(project))
}

fn unless_closed(done: Result<()>, issue: &str, all: impl FnOnce() -> Result<Vec<Issue>>) -> Result<()> {
    done.or_else(|e| {
        let closed = all().is_ok_and(|all| all.iter().any(|x| x.id == issue && x.closed()));
        if closed { Ok(()) } else { Err(e) }
    })
}

pub fn reopen(project: &Path, issue: &str) -> Result<()> {
    bd(project, &["reopen", issue]).map(drop)
}

/// Записывает вопрос сессии к задаче.
pub fn ask(project: &Path, issue: &str, text: &str) -> Result<()> {
    comment(project, issue, &format!("{QUESTION} {text}"))
}

pub fn comment(project: &Path, issue: &str, text: &str) -> Result<()> {
    // После `--` bd не примет начало текста за ключ, например `--file`.
    bd(project, &["comments", "add", issue, "--", text]).map(drop)
}

/// Записано ли в комментарии решение, вопрос или ответ.
pub fn decides(comment: &str) -> bool {
    [DECISION, QUESTION, ANSWER].iter().any(|mark| comment.trim_start().starts_with(mark))
}

/// Заводит задачу о дефекте, который нашли рядом с `from`, и откладывает её: браться ли за неё,
/// решает человек. Возвращает её ID.
pub fn found(project: &Path, from: Option<&str>, title: &str, text: &str) -> Result<String> {
    let link = from.map(|id| format!("--deps=discovered-from:{id}"));
    let id = create(project, title, text, "task", &Vec::from_iter(link))?;
    bd(project, &["defer", &id])?;
    Ok(id)
}

/// Заводит баг человека. Свои задачи очередь заводит типом `task`: `bug` — только то, что сломано у людей.
pub fn bug(project: &Path, title: &str, text: &str, urgent: bool) -> Result<String> {
    // Сразу при заведении: идущая очередь не должна увидеть срочный баг обычным.
    let extra = ["--priority=0".to_owned(), format!("--labels={URGENT_LABEL}")];
    create(project, title, text, "bug", if urgent { &extra } else { &[] })
}

/// Делает заведённую задачу срочной.
pub fn urgent(project: &Path, id: &str) -> Result<()> {
    bd(project, &["update", id, "--priority=0", &format!("--add-label={URGENT_LABEL}")])?;
    Ok(())
}

/// Заводит задачу под целью очереди и возвращает её ID.
pub fn add(project: &Path, target: &Target, title: &str, text: &str) -> Result<String> {
    let place = match target {
        Target::Epic(id) => Some(format!("--parent={id}")),
        Target::Group(name) => Some(format!("--labels={GROUP_PREFIX}{name}")),
        Target::Project => None,
    };
    create(project, title, text, "task", &Vec::from_iter(place))
}

fn create(project: &Path, title: &str, text: &str, kind: &str, extra: &[String]) -> Result<String> {
    let (title, text) = (format!("--title={title}"), format!("--description={text}"));
    let mut args = vec!["create", &title, &text];
    args.extend(extra.iter().map(String::as_str));
    let kind = format!("--type={kind}");
    args.extend([&kind, "--silent"]);
    let out = bd(project, &args)?;
    Ok(proc::first_line(&out).context("bd create не назвал задачу")?.to_owned())
}

/// Флаги bd create, которые решает сама спека: ID, тип и вывод.
const SPEC_OWN: [&str; 9] =
    ["--id", "--parent", "--type", "-t", "--title", "--json", "--silent", "--dry-run", "--graph"];

/// Нет ли среди флагов тех, что решает сама спека.
pub(crate) fn spec_flags(flags: &[String]) -> Result<()> {
    match flags.iter().find(|f| SPEC_OWN.contains(&f.split('=').next().unwrap_or_default())) {
        Some(own) => bail!("{own} решает сама спека: уберите его"),
        None => Ok(()),
    }
}

/// Годится ли слово в ID спеки.
pub(crate) fn good_name(name: &str) -> Result<()> {
    let good = name.len() <= 24
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && !name.ends_with('-')
        && !name.contains("--")
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    ensure!(good, "слово «{name}» не годится: строчные латинские буквы, цифры и дефис, до 24 знаков");
    Ok(())
}

/// Заводит спеку — эпик верхнего уровня — и возвращает её ID: `<префикс>-<name>`, а без
/// `name` — какой даст bd. Не `bd create --id`: занятый ID он молча перезаписывает, и чужая
/// задача пропадает. Поэтому эпик заводится с обычным ID, а `bd rename` на занятый откажет.
/// Остальные флаги идут в `bd create`; ввод — тоже: `--body-file -` читает описание из него.
pub fn spec(project: &Path, title: &str, name: Option<&str>, flags: &[String]) -> Result<String> {
    spec_flags(flags)?;
    let to = match name {
        Some(name) => {
            good_name(name)?;
            let to = format!("{}-{name}", prefix(project)?);
            ensure!(bd(project, &["--readonly", "show", &to, "--json"]).is_err(), "ID {to} уже занят");
            Some(to)
        }
        None => None,
    };
    let out = std::process::Command::new("bd")
        .current_dir(project)
        .args(["create", "--type=epic", &format!("--title={title}"), "--silent"])
        .args(flags)
        .stdin(std::process::Stdio::inherit())
        .stderr(std::process::Stdio::inherit())
        .output()
        .context("bd create не запустился")?;
    ensure!(out.status.success(), "bd create не завёл спеку");
    let id = String::from_utf8_lossy(&out.stdout);
    let id = proc::first_line(&id).context("bd create не назвал спеку")?.to_owned();
    let Some(to) = to else { return Ok(id) };
    if let Err(e) = bd(project, &["rename", &id, &to]) {
        bail!("спека заведена как {id}, но переименовать её в {to} не вышло: {e:#}");
    }
    Ok(to)
}

/// Заводит часть поделённой задачи, которая сразу ждёт `on`: очередь не застанет её свободной.
pub fn part(project: &Path, plan: &split::Plan, part: &split::Part, on: &str) -> Result<String> {
    let labels: Vec<&str> = plan.labels.iter().map(String::as_str).chain([part.label.as_str()]).collect();
    let mut args = vec![
        "create".to_owned(),
        format!("--title={}", part.title),
        format!("--description={}", part.description),
        format!("--type={}", plan.issue_type),
        format!("--priority={}", plan.priority),
        format!("--labels={}", labels.join(",")),
        format!("--deps={on}"),
    ];
    if !plan.parent.is_empty() {
        args.extend([format!("--parent={}", plan.parent), "--no-inherit-labels".to_owned()]);
    }
    if !part.acceptance.is_empty() {
        args.push(format!("--acceptance={}", part.acceptance));
    }
    if !plan.notes.is_empty() {
        args.push(format!("--notes={}", plan.notes));
    }
    args.push("--silent".to_owned());
    let out = bd(project, &args.iter().map(String::as_str).collect::<Vec<_>>())?;
    Ok(proc::first_line(&out).context("bd create не назвал задачу")?.to_owned())
}

/// Оставляет поделённой задаче её критерии и одной командой снимает метку деления, а спрятанную
/// возвращает. `acceptance` пустое — поле очищается: его критерии ушли в другие части.
pub fn trim(project: &Path, issue: &str, description: &str, acceptance: &str, reopen: bool, mark: &str) -> Result<()> {
    let description = format!("--description={description}");
    let field = format!("--acceptance={acceptance}");
    let mut args = vec!["update", issue, &description];
    args.push(&field);
    if reopen {
        args.extend(["--status", "open"]);
    }
    args.extend(["--remove-label", mark]);
    bd(project, &args).map(drop)
}

/// Новое описание задачи и, если названы, приоритет и метки.
pub fn rewrite(
    project: &Path,
    issue: &str,
    description: &str,
    priority: Option<&str>,
    add: &[String],
    remove: &[String],
) -> Result<()> {
    let description = format!("--description={description}");
    let mut args = vec!["update", issue, &description];
    args.extend(priority.iter().flat_map(|p| ["--priority", p]));
    args.extend(add.iter().flat_map(|l| ["--add-label", l]));
    args.extend(remove.iter().flat_map(|l| ["--remove-label", l]));
    bd(project, &args).map(drop)
}

/// `issue` ждёт `on`.
pub fn block(project: &Path, issue: &str, on: &str) -> Result<()> {
    bd(project, &["dep", "add", issue, on]).map(drop)
}

pub fn unblock(project: &Path, issue: &str, on: &str) -> Result<()> {
    bd(project, &["dep", "remove", issue, on]).map(drop)
}

/// Убирает задачу из готовых: отложенную очередь не берёт.
pub fn defer(project: &Path, issue: &str) -> Result<()> {
    bd(project, &["defer", issue]).map(drop)
}

pub fn undefer(project: &Path, issue: &str) -> Result<()> {
    bd(project, &["undefer", issue]).map(drop)
}

/// Меняет статус вместе с метками одной командой: сбой не оставит одно без другого.
pub fn mark(project: &Path, issue: &str, status: &str, flag: &str, labels: &[String]) -> Result<()> {
    let mut args = vec!["update", issue, "--status", status];
    args.extend(labels.iter().flat_map(|l| [flag, l]));
    bd(project, &args).map(drop)
}

/// Закрывает задачу как дубль `of`.
pub fn duplicate(project: &Path, issue: &str, of: &str) -> Result<()> {
    bd(project, &["duplicate", issue, "--of", of]).map(drop)
}

/// Дописывает к заметкам задачи.
pub fn append_notes(project: &Path, issue: &str, text: &str) -> Result<()> {
    bd(project, &["update", issue, "--append-notes", text]).map(drop)
}

pub fn label(project: &Path, issue: &str, label: &str) -> Result<()> {
    bd(project, &["label", "add", issue, label]).map(drop)
}

/// Снимает метку с задачи; сами задачи остаются.
pub fn unlabel(project: &Path, issue: &str, label: &str) -> Result<()> {
    bd(project, &["label", "remove", issue, label]).map(drop)
}

/// Поднимает остановленный сервер базы Dolt.
pub fn start_dolt(project: &Path) -> Result<()> {
    bd(project, &["--readonly", "dolt", "start"]).map(drop)
}

/// Отказ из-за остановленного сервера — ошибка [`Down`]: очередь поднимает его сама.
fn bd(project: &Path, args: &[&str]) -> Result<String> {
    let cmd = Cmd {
        program: "bd".into(),
        args: args.iter().map(ToString::to_string).collect(),
        only: None,
        env: Vec::new(),
        dir: project.to_owned(),
        timeout: Duration::from_secs(60),
    };
    let done = proc::output(&cmd)?;
    if done.code == Some(0) {
        return Ok(done.out);
    }
    match dolt::down(&done.err).or_else(|| dolt::down(&done.out)) {
        Some(line) => Err(Down(line.to_owned()).into()),
        None => Err(proc::failed(&cmd, &done)),
    }
}

#[cfg(test)]
mod tests {
    use super::{unanswered, unless_closed};
    use crate::model::Issue;

    #[test]
    fn closing_what_another_session_has_closed_is_not_an_error() {
        let all = |status: &str| -> anyhow::Result<Vec<Issue>> {
            Ok(vec![serde_json::from_value(serde_json::json!({"id": "a", "title": "A", "status": status}))?])
        };
        let failed = || Err(anyhow::anyhow!("bd close: отказ"));
        assert!(unless_closed(failed(), "a", || all("closed")).is_ok());
        for (issue, list) in [("a", all("open")), ("b", all("closed")), ("a", Err(anyhow::anyhow!("bd list: отказ")))]
        {
            let said = unless_closed(failed(), issue, || list).unwrap_err().to_string();
            assert_eq!(said, "bd close: отказ", "ошибка остаётся первой");
        }
    }

    #[test]
    fn last_question_without_an_answer() {
        let open = |texts: &[&str]| unanswered(texts.iter().copied());
        assert_eq!(open(&["DECISION: так"]), None);
        assert_eq!(open(&["QUESTION: синий?", "PROBLEM: нет сети"]).as_deref(), Some("синий?"));
        assert_eq!(open(&["QUESTION: синий?", "ANSWER: да"]), None);
        assert_eq!(open(&["QUESTION: а?", "ANSWER: да", " QUESTION: б?\nподробно"]).as_deref(), Some("б?\nподробно"));
    }
}
