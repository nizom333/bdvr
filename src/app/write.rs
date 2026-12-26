//! Запись задач: `bdvr task new`, `edit`, `note`, `link`, `close`, `reopen`, `defer`,
//! `undefer`. Всё, что можно отклонить, отклоняется до первой записи, а повтор команды ничего не добавляет.

use std::cmp::Reverse;
use std::io::{self, IsTerminal as _};
use std::path::PathBuf;

use anyhow::{Context, Result, bail, ensure};
use bdvr::forest::Forest;
use bdvr::model::{Issue, Status};
use bdvr::store::{Edit, Id, New};
use bdvr::tasks::Door;
use bdvr::{bug, merge, task, words};

use crate::app::{plain, quoted};
use crate::{TaskOp, Texts};

/// С такой доли общих слов это та же задача: среди 302 задач проекта таких пар названий не нашлось,
/// а при 50% — три, и все разные (замер 25.12.2026).
const SAME: usize = 70;

/// Выполняет команду записи и возвращает строку ответа.
pub(crate) fn write(door: &Door, who: &str, forest: &Forest, op: TaskOp) -> Result<String> {
    let id = |id: &str| task::resolve(forest, id).map(str::to_owned);
    let ids = |all: &[String]| all.iter().map(|x| id(x)).collect::<Result<Vec<_>>>();
    let get = |issue: &str| forest.get(issue).context("задача пропала");
    match op {
        TaskOp::New { title, parent, name, issue_type, priority, labels, blocked_by, new: anyway, texts } => {
            let parent = parent.as_deref().map(id).transpose()?;
            let blocked_by = ids(&blocked_by)?;
            let [description, design, acceptance, notes] = read(texts, &mut false)?.map(Option::unwrap_or_default);
            clear(&[("название", &title), ("тип", &issue_type), ("имя", name.as_deref().unwrap_or_default())])?;
            clear(&[("описание", &description), ("решение", &design), ("критерии", &acceptance), ("заметки", &notes)])?;
            for label in &labels {
                clear(&[("метка", label)])?;
            }
            let links: Vec<(&str, &str)> = blocked_by.iter().map(|on| ("blocks", on.as_str())).collect();
            let new = New {
                id: match (&parent, &name) {
                    (Some(parent), _) => Id::In(parent),
                    (None, Some(name)) => Id::Named(name),
                    (None, None) => Id::Any,
                },
                title: &title,
                description: &description,
                design: &design,
                acceptance: &acceptance,
                notes: &notes,
                issue_type: &issue_type,
                priority,
                labels: &labels,
                inherit: true,
                links: &links,
                ..New::default()
            };
            if let Some(same) = forest.issues().find(|x| repeats(x, &new)) {
                return Ok(same.id.clone());
            }
            let near = if anyway { Vec::new() } else { near(forest, &title) };
            // Незакрытая важнее сделанной: дописать можно только в неё.
            let twins = near.iter().filter(|(share, _)| *share >= SAME).map(|(_, x)| *x);
            if let Some(twin) = twins.min_by_key(|x| (x.closed(), Reverse(x.closed_at), Reverse(x.created_at))) {
                let title = plain(&twin.title);
                if twin.closed() {
                    bail!(words::task_done(&twin.id, &title, twin.closed_at, &anew()));
                }
                bail!(words::task_there(&twin.id, &title));
            }
            let id = door.create(&new)?;
            if !near.is_empty() {
                let near: Vec<(&str, String, bool)> =
                    near.iter().take(3).map(|(_, x)| (x.id.as_str(), plain(&x.title), x.closed())).collect();
                eprintln!("{}", words::task_alike(&near));
            }
            Ok(id)
        }
        TaskOp::Edit {
            issue,
            title,
            issue_type,
            priority,
            status,
            add_labels,
            remove_labels,
            parent,
            append_notes,
            append_notes_file,
            texts,
        } => {
            let issue = id(&issue)?;
            let parent = parent.map(|p| if p.is_empty() { Ok(p) } else { id(&p) }).transpose()?;
            let mut stdin = false;
            let [description, design, acceptance, notes] = read(texts, &mut stdin)?;
            let append = text(append_notes, append_notes_file, &mut stdin)?;
            let status = status.map(Status::from);
            for (field, value) in [
                ("название", &title),
                ("тип", &issue_type),
                ("описание", &description),
                ("решение", &design),
                ("критерии", &acceptance),
                ("заметки", &notes),
                ("заметки", &append),
            ] {
                clear(&[(field, value.as_deref().unwrap_or_default())])?;
            }
            for label in &add_labels {
                clear(&[("метка", label)])?;
            }
            let nothing = [&title, &issue_type, &description, &design, &acceptance, &notes, &append, &parent]
                .iter()
                .all(|x| x.is_none());
            ensure!(
                !nothing
                    || priority.is_some()
                    || status.is_some()
                    || !add_labels.is_empty()
                    || !remove_labels.is_empty(),
                words::TASK_NOTHING
            );
            let had = &get(&issue)?.notes;
            let append = append.filter(|more| had != more && !had.ends_with(&format!("\n{more}")));
            let edit = Edit {
                title: title.as_deref(),
                description: description.as_deref(),
                design: design.as_deref(),
                acceptance: acceptance.as_deref(),
                notes: notes.as_deref(),
                append_notes: append.as_deref(),
                issue_type: issue_type.as_deref(),
                status,
                priority,
                add_labels: &add_labels,
                remove_labels: &remove_labels,
                parent: parent.as_deref(),
            };
            door.edit(&issue, &edit)?;
            Ok(words::TASK_OK.to_owned())
        }
        TaskOp::Note { issue, text: said, file } => {
            let issue = id(&issue)?;
            let file = file.or_else(|| said.is_none().then(|| PathBuf::from("-")));
            let said = match text(said, file, &mut false)? {
                Some(said) => said,
                None => bail!(words::TASK_EMPTY_TEXT),
            };
            clear(&[("комментарий", &said)])?;
            let last = door.thread(&issue)?.pop();
            if !last.is_some_and(|c| c.who == who && c.text == said) {
                door.comment(&issue, &said)?;
            }
            Ok(words::TASK_OK.to_owned())
        }
        TaskOp::Link { issue, on, kind, remove } => {
            let issue = id(&issue)?;
            let on = match id(&on) {
                // Перенос из beads сохраняет связи с удалёнными задачами: такую снять можно только здесь.
                Err(unknown) if remove => gone(get(&issue)?, &on).ok_or(unknown)?,
                found => found?,
            };
            if remove {
                door.unlink(&issue, &kind, &on)?
            } else {
                door.link(&issue, &kind, &on)?
            }
            Ok(words::TASK_OK.to_owned())
        }
        TaskOp::Close { issues, duplicate_of } => {
            let issues = ids(&issues)?;
            if let Some(of) = duplicate_of {
                ensure!(issues.len() == 1, words::TASK_ONE_DUPLICATE);
                door.duplicate(&issues[0], &id(&of)?)?;
            } else {
                for issue in issues {
                    door.close(&issue)?;
                }
            }
            Ok(words::TASK_OK.to_owned())
        }
        TaskOp::Reopen { issues } => {
            for issue in ids(&issues)? {
                door.reopen(&issue)?;
            }
            Ok(words::TASK_OK.to_owned())
        }
        TaskOp::Defer { issues } => {
            let issues = ids(&issues)?;
            for issue in &issues {
                ensure!(!get(issue)?.closed(), words::task_closed_defer(issue));
            }
            for issue in issues {
                door.defer(&issue)?;
            }
            Ok(words::TASK_OK.to_owned())
        }
        TaskOp::Undefer { issues } => {
            for issue in ids(&issues)? {
                if get(&issue)?.status == Status::Deferred {
                    door.undefer(&issue)?;
                }
            }
            Ok(words::TASK_OK.to_owned())
        }
        TaskOp::Import { .. }
        | TaskOp::Backup
        | TaskOp::Restore { .. }
        | TaskOp::Export { .. }
        | TaskOp::Show { .. }
        | TaskOp::List { .. }
        | TaskOp::Find { .. } => bail!("это не запись"),
    }
}

/// ID, на который ссылается связь задачи, хотя самой задачи нет; короткий — как у живых.
fn gone(x: &Issue, on: &str) -> Option<String> {
    let tail = format!("-{on}");
    let all: Vec<&str> = x.dependencies.iter().map(|d| d.depends_on_id.as_str()).collect();
    let mut short = all.iter().filter(|id| id.ends_with(&tail));
    let only = match (short.next(), short.next()) {
        (Some(id), None) => Some(id),
        _ => None,
    };
    all.iter().find(|id| **id == on).or(only).map(|id| (*id).to_owned())
}

/// Задачи с похожим названием и доля общих слов, самые похожие первыми. То же название без учёта
/// регистра и пробелов — все 100%, даже из одного слова.
fn near<'a>(forest: &'a Forest, title: &str) -> Vec<(usize, &'a Issue)> {
    let flat = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let ours = flat(title);
    let share = |x: &Issue| if flat(&x.title) == ours { 100 } else { merge::likeness(title, &x.title).0 };
    let tasks = forest.issues().filter(|x| x.issue_type != "event");
    let mut near: Vec<(usize, &Issue)> = tasks.map(|x| (share(x), x)).filter(|(s, _)| *s >= merge::ALIKE).collect();
    near.sort_by_key(|(share, x)| (Reverse(*share), x.closed(), Reverse(x.created_at)));
    near
}

/// Эта же команда с `--new`: после `--` он стал бы названием.
fn anew() -> String {
    let mut args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    let end = args.iter().position(|a| a == "--").unwrap_or(args.len());
    args.insert(end, "--new".to_owned());
    let plain = |a: &str| !a.is_empty() && a.chars().all(|c| c.is_ascii_alphanumeric() || "-_./=,:".contains(c));
    let shown = args.iter().map(|a| if plain(a) { a.clone() } else { quoted(a) });
    format!("bdvr {}", shown.collect::<Vec<_>>().join(" "))
}

/// Незакрытая задача, заведённая такой же командой: повторить команду можно без второй задачи.
fn repeats(x: &Issue, new: &New) -> bool {
    let parent = match new.id {
        Id::In(parent) => parent,
        _ => "",
    };
    let named = match new.id {
        Id::Named(word) => x.id.ends_with(&format!("-{word}")),
        _ => true,
    };
    let fields = [&x.title, &x.description, &x.design, &x.acceptance_criteria, &x.notes, &x.issue_type];
    let asked = [new.title, new.description, new.design, new.acceptance, new.notes, new.issue_type];
    !x.closed()
        && named
        && x.parent == parent
        && x.priority == new.priority
        && fields.iter().zip(asked).all(|(have, ask)| *have == ask)
        && new.labels.iter().all(|l| x.labels.contains(l))
        && new.links.iter().all(|(kind, on)| x.dependencies.iter().any(|d| d.kind == *kind && d.depends_on_id == *on))
}

/// Описание, решение, критерии и заметки, какие названы.
fn read(texts: Texts, stdin: &mut bool) -> Result<[Option<String>; 4]> {
    Ok([
        text(texts.description, texts.description_file, stdin)?,
        text(texts.design, texts.design_file, stdin)?,
        text(texts.acceptance, texts.acceptance_file, stdin)?,
        text(texts.notes, texts.notes_file, stdin)?,
    ])
}

/// Текст поля: строкой, из файла или со стандартного ввода; названный пустым — отказ.
fn text(said: Option<String>, file: Option<PathBuf>, stdin: &mut bool) -> Result<Option<String>> {
    let text = match file {
        Some(file) if file.as_os_str() == "-" => {
            ensure!(!std::mem::replace(stdin, true), words::TASK_ONE_STDIN);
            ensure!(!io::stdin().is_terminal(), words::TASK_EMPTY_TEXT);
            Some(io::read_to_string(io::stdin()).context("не прочитать стандартный ввод")?)
        }
        Some(file) => Some(std::fs::read_to_string(&file).with_context(|| format!("не прочитать {}", file.display()))?),
        None => said,
    };
    text.map(|text| {
        ensure!(!text.trim().is_empty(), words::TASK_EMPTY_TEXT);
        Ok(text.trim_end().to_owned())
    })
    .transpose()
}

/// Ни в одном из названных полей нет строки, похожей на секрет.
fn clear(fields: &[(&str, &str)]) -> Result<()> {
    for (field, text) in fields {
        if let Some((line, kind)) = bug::find_secret(text) {
            bail!(words::task_secret(field, line, kind));
        }
    }
    Ok(())
}
