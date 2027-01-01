//! Задачи проекта: одна дверь к двум хранилищам. Что за ней, решает `tasks.store`: `bd` или своё (`store`).
//! Идущая очередь помнит, с чем начата, и все команды идут туда же, куда она.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{self, IsTerminal as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::board::Board;
use crate::forest::{GROUP_PREFIX, Target};
use crate::how::{self, How};
use crate::model::{Issue, Status, URGENT_LABEL};
use crate::settings::{self, Layer};
use crate::store::{Comment, Edit, Id, Keep, New, Store};
use crate::{bd, config, places, split, words, work};

/// Задачи своего ли хранилища ведёт этот процесс: от этого зависят команды в подсказках и текстах
/// сессиям. Ставит только программа, когда узнала проект; в тестах библиотеки он всегда beads.
static OWN: AtomicBool = AtomicBool::new(false);

pub fn speak(kind: Kind) {
    OWN.store(kind == Kind::Own, Ordering::Relaxed);
}

pub fn speaking() -> Kind {
    if OWN.load(Ordering::Relaxed) { Kind::Own } else { Kind::Beads }
}

/// Команда или оборот о том хранилище, что сейчас: `beads` или `own`.
pub fn said(beads: &'static str, own: &'static str) -> &'static str {
    if speaking() == Kind::Own { own } else { beads }
}

/// Настройка, которая решает, где задачи.
pub const KEY: &str = "tasks.store";

/// Её значения: beads и своё хранилище.
pub const STORES: &[&str] = &["beads", "own"];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Beads,
    Own,
}

impl Kind {
    pub fn of(layers: &[Layer]) -> Self {
        let own = settings::find(KEY).is_ok_and(|entry| settings::resolve(entry, layers).0.text() == Some("own"));
        if own { Self::Own } else { Self::Beads }
    }
}

/// Запись доски: сессия задачи и сколько раз задача была закрыта к ней.
fn closed_note(issue: &str) -> String {
    format!("closed {issue}")
}

#[derive(Debug, Clone)]
pub struct Door {
    project: PathBuf,
    /// Своё хранилище: папка программы, кто пишет и сколько копий хранить. `None` — beads.
    own: Option<(PathBuf, String, Keep)>,
}

/// Папка программы: в ней доски и хранилища задач.
fn root(home: &Path) -> PathBuf {
    home.join(".config/bdvr")
}

/// С каким хранилищем начата незаконченная очередь проекта. Доску не заводит.
fn started(home: &Path, project: &Path) -> Result<Option<Kind>> {
    let recorded = |folder: &Path| -> Result<Option<Kind>> {
        if !Board::place(&root(home), folder).join("board.db").exists() {
            return Ok(None);
        }
        let board = Board::open(&root(home), folder)?;
        if board.queue()?.is_none() {
            return Ok(None);
        }
        // Очередь старше этого поля вела beads.
        Ok(Some(board.note::<How>(how::KEY)?.unwrap_or_default().store))
    };
    if let Some(kind) = recorded(project)? {
        return Ok(Some(kind));
    }
    // Сессия зовёт команды из рабочей копии задачи, а доска — у основной папки.
    let main = work::main_folder(project);
    if main == project { Ok(None) } else { recorded(&main) }
}

/// Почему `tasks.store` сейчас не сменить: очередь уже начата с одним из хранилищ.
pub fn locked(home: &Path, project: &Path) -> Result<Option<String>> {
    Ok(started(home, project)?.map(|_| words::STORE_LOCKED.to_owned()))
}

impl Door {
    /// Дверь для команд и экрана: хранилище незаконченной очереди, а без неё — по настройке.
    pub fn of(home: &Path, project: &Path) -> Result<Self> {
        let kind = match started(home, project)? {
            Some(kind) => kind,
            None => Kind::of(&config::layers(home, project).0),
        };
        Ok(Self::named(kind, home, project))
    }

    pub fn named(kind: Kind, home: &Path, project: &Path) -> Self {
        let own = (kind == Kind::Own).then(|| {
            let keep = Keep::of(&config::layers(home, project).0);
            (root(home), author(project), keep)
        });
        // beads читают из основной папки: в рабочей копии `bd` без `BEADS_DIR` поднял бы свою пустую базу.
        Self { project: work::main_folder(project), own }
    }

    /// Та же дверь из другой папки проекта.
    pub fn at(&self, project: &Path) -> Self {
        Self { project: project.to_owned(), own: self.own.clone() }
    }

    pub fn kind(&self) -> Kind {
        if self.own.is_some() { Kind::Own } else { Kind::Beads }
    }

    /// Своё хранилище; `None` — задачи в beads.
    fn own(&self) -> Result<Option<Store>> {
        let open =
            |(root, who, keep): &(PathBuf, String, Keep)| Ok(Store::open(root, &self.project, who)?.keeping(*keep));
        self.own.as_ref().map(open).transpose()
    }

    /// Все задачи проекта, закрытые тоже.
    pub fn list(&self) -> Result<Vec<Issue>> {
        match self.own()? {
            Some(store) => store.list(),
            None => bd::list(&self.project),
        }
    }

    /// Последний вопрос задачи, если на него ещё не ответили.
    pub fn question(&self, issue: &str) -> Result<Option<String>> {
        match self.own()? {
            Some(store) => store.question(issue),
            None => bd::question(&self.project, issue),
        }
    }

    /// Комментарии с автором и временем.
    pub fn thread(&self, issue: &str) -> Result<Vec<Comment>> {
        match self.own()? {
            Some(store) => store.comments(issue),
            None => bd::thread(&self.project, issue),
        }
    }

    /// Сколько раз задачу закрывали. Число, а не время: `events.created_at` у bd — местное время с
    /// пометкой `Z` [замер 25.12.2026: bd 0.59].
    pub fn closures(&self, issue: &str) -> Result<usize> {
        let closed = Status::Closed.name();
        Ok(match self.own()? {
            Some(store) => {
                store.log(issue)?.iter().filter(|c| c.field == "status" && c.now.as_deref() == Some(closed)).count()
            }
            None => {
                let id = issue.replace('\'', "''");
                let query = format!("select id from events where issue_id = '{id}' and event_type = '{closed}'");
                bd::select(&self.project, &query)?.len()
            }
        })
    }

    /// Запоминает на доске, сколько раз была закрыта каждая задача, о работе которой очередь помнит,
    /// пока это ещё тот счёт, что при её сессии.
    pub fn mark_closures(&self, board: &Board, remembered: &BTreeMap<String, Option<String>>) -> Result<()> {
        for (issue, session) in remembered {
            let key = closed_note(issue);
            let mark = board.note::<(Option<String>, usize)>(&key)?;
            // Без сессии счёт не обновляют: иначе закрытие, что было до этой записи, потерялось бы.
            if mark.is_some_and(|(from, _)| session.is_none() || from == *session) {
                continue;
            }
            // Не прочиталось — очередь не останавливаем: спросим при следующей записи.
            if let Ok(n) = self.closures(issue) {
                board.put(&key, &(session, n))?;
            }
        }
        Ok(())
    }

    /// Прежняя жизнь задачи разобрана: следующее `reclosed` — только о закрытии после этого.
    pub fn mark_over(&self, board: &Board, issue: &str) -> Result<()> {
        board.put(&closed_note(issue), &(None::<String>, self.closures(issue)?))
    }

    /// Задачи, которые с тех пор закрывали, хоть и открыли снова: их начинают заново.
    pub fn reclosed<'a>(
        &self,
        board: &Board,
        issues: impl IntoIterator<Item = &'a String>,
    ) -> Result<BTreeSet<String>> {
        let mut gone = BTreeSet::new();
        for issue in issues {
            let mark = board.note::<(Option<String>, usize)>(&closed_note(issue))?;
            if let Some((_, then)) = mark
                && self.closures(issue)? > then
            {
                gone.insert(issue.clone());
            }
        }
        Ok(gone)
    }

    pub fn all_comments(&self) -> Result<HashMap<String, Vec<Comment>>> {
        match self.own()? {
            Some(store) => store.all_comments(),
            None => bd::all_comments(&self.project),
        }
    }

    /// Заводит задачу с полями `bdvr task new`.
    pub fn create(&self, new: &New) -> Result<String> {
        match self.own()? {
            Some(store) => store.add(new),
            None => bd::new_task(&self.project, new),
        }
    }

    pub fn edit(&self, issue: &str, edit: &Edit) -> Result<()> {
        match self.own()? {
            Some(store) => store.edit(issue, edit),
            None => bd::edit(&self.project, issue, edit),
        }
    }

    pub fn link(&self, issue: &str, kind: &str, on: &str) -> Result<()> {
        match self.own()? {
            Some(store) => store.link(issue, kind, on),
            None => bd::link(&self.project, issue, kind, on),
        }
    }

    pub fn unlink(&self, issue: &str, kind: &str, on: &str) -> Result<()> {
        match self.own()? {
            Some(store) => store.unlink(issue, kind, on),
            // bd снимает связь, какого бы вида она ни была: вид между двумя задачами один.
            None => bd::unblock(&self.project, issue, on),
        }
    }

    /// Комментарии задачи от старых к новым.
    pub fn comments(&self, issue: &str) -> Result<Vec<String>> {
        match self.own()? {
            Some(store) => Ok(store.comments(issue)?.into_iter().map(|c| c.text).collect()),
            None => bd::comments(&self.project, issue),
        }
    }

    /// Записывает ответ человека к задаче.
    pub fn answer(&self, issue: &str, text: &str) -> Result<()> {
        match self.own()? {
            Some(store) => store.answer(issue, text),
            None => bd::answer(&self.project, issue, text),
        }
    }

    /// Записывает вопрос сессии к задаче.
    pub fn ask(&self, issue: &str, text: &str) -> Result<()> {
        match self.own()? {
            Some(store) => store.ask(issue, text),
            None => bd::ask(&self.project, issue, text),
        }
    }

    pub fn comment(&self, issue: &str, text: &str) -> Result<()> {
        match self.own()? {
            Some(store) => store.comment(issue, text),
            None => bd::comment(&self.project, issue, text),
        }
    }

    pub fn close(&self, issue: &str) -> Result<()> {
        match self.own()? {
            Some(store) => store.close(issue),
            None => bd::close(&self.project, issue),
        }
    }

    /// Закрывает дело человека. Его могли закрыть в другой сессии: повтор — не ошибка.
    pub fn close_own(&self, issue: &str) -> Result<()> {
        match self.own()? {
            Some(store) => store.close(issue),
            None => bd::close_own(&self.project, issue),
        }
    }

    pub fn reopen(&self, issue: &str) -> Result<()> {
        match self.own()? {
            Some(store) => store.reopen(issue),
            None => bd::reopen(&self.project, issue),
        }
    }

    /// Заводит задачу о дефекте, который нашли рядом с `from`, и откладывает её: браться ли за неё,
    /// решает человек. Возвращает её ID.
    pub fn found(&self, from: Option<&str>, title: &str, text: &str) -> Result<String> {
        let Some(store) = self.own()? else { return bd::found(&self.project, from, title, text) };
        let links = Vec::from_iter(from.map(|id| ("discovered-from", id)));
        store.add(&New { title, description: text, status: Status::Deferred, links: &links, ..New::default() })
    }

    /// То же, что `found`, но не больше одного раза: `mark` стоит в `text`, и задачу с ней повтор узнаёт.
    pub fn found_once(&self, from: Option<&str>, title: &str, text: &str, mark: &str) -> Result<String> {
        let Some(old) = self.list()?.into_iter().find(|is| is.description.contains(mark)) else {
            return self.found(from, title, text);
        };
        // bd заводит и откладывает двумя командами: между ними могли прервать.
        if self.kind() == Kind::Beads && old.status == Status::Open {
            self.defer(&old.id)?;
        }
        Ok(old.id)
    }

    /// Заводит баг человека.
    pub fn bug(&self, title: &str, text: &str, urgent: bool) -> Result<String> {
        let Some(store) = self.own()? else { return bd::bug(&self.project, title, text, urgent) };
        let labels = if urgent { vec![URGENT_LABEL.to_owned()] } else { Vec::new() };
        let priority = if urgent { 0 } else { New::default().priority };
        let new = New { title, description: text, issue_type: "bug", priority, labels: &labels, ..New::default() };
        store.add(&new)
    }

    /// Делает заведённую задачу срочной.
    pub fn urgent(&self, issue: &str) -> Result<()> {
        let Some(store) = self.own()? else { return bd::urgent(&self.project, issue) };
        let add_labels = &[URGENT_LABEL.to_owned()];
        store.edit(issue, &Edit { priority: Some(0), add_labels, ..Edit::default() })
    }

    /// Заводит задачу под целью очереди и возвращает её ID.
    pub fn add(&self, target: &Target, title: &str, text: &str) -> Result<String> {
        let Some(store) = self.own()? else { return bd::add(&self.project, target, title, text) };
        let (id, labels) = match target {
            Target::Epic(top) => (Id::In(top), Vec::new()),
            Target::Group(name) => (Id::Any, vec![format!("{GROUP_PREFIX}{name}")]),
            Target::Project => (Id::Any, Vec::new()),
        };
        // Метки эпика переходят к задаче, как и у bd create --parent.
        store.add(&New { id, title, description: text, labels: &labels, inherit: true, ..New::default() })
    }

    /// Заводит спеку — эпик верхнего уровня — и возвращает её ID. Флаги те же, что у `bd create`.
    pub fn spec(&self, title: &str, name: Option<&str>, flags: &[String]) -> Result<String> {
        let Some(store) = self.own()? else { return bd::spec(&self.project, title, name, flags) };
        bd::spec_flags(flags)?;
        name.map_or(Ok(()), bd::good_name)?;
        let asked = SpecFields::read(flags)?;
        store.add(&New {
            id: name.map_or(Id::Any, Id::Named),
            title,
            issue_type: "epic",
            description: &asked.description,
            design: &asked.design,
            acceptance: &asked.acceptance,
            notes: &asked.notes,
            priority: asked.priority.unwrap_or(New::default().priority),
            labels: &asked.labels,
            ..New::default()
        })
    }

    /// Заводит часть поделённой задачи, которая сразу ждёт `on`: очередь не застанет её свободной.
    pub fn part(&self, plan: &split::Plan, part: &split::Part, on: &str) -> Result<String> {
        let Some(store) = self.own()? else { return bd::part(&self.project, plan, part, on) };
        let labels: Vec<String> = plan.labels.iter().chain([&part.label]).cloned().collect();
        store.add(&New {
            id: if plan.parent.is_empty() { Id::Any } else { Id::In(&plan.parent) },
            title: &part.title,
            description: &part.description,
            acceptance: &part.acceptance,
            notes: &plan.notes,
            issue_type: &plan.issue_type,
            priority: plan.priority,
            labels: &labels,
            links: &[("blocks", on)],
            ..New::default()
        })
    }

    /// Оставляет поделённой задаче её критерии, снимает метку деления, а спрятанную возвращает.
    pub fn trim(&self, issue: &str, description: &str, acceptance: &str, reopen: bool, mark: &str) -> Result<()> {
        let Some(store) = self.own()? else {
            return bd::trim(&self.project, issue, description, acceptance, reopen, mark);
        };
        store.edit(
            issue,
            &Edit {
                description: Some(description),
                acceptance: Some(acceptance),
                status: reopen.then_some(Status::Open),
                remove_labels: &[mark.to_owned()],
                ..Edit::default()
            },
        )
    }

    /// Новое описание задачи и, если назван, приоритет; метки — какие добавить и какие снять.
    pub fn rewrite(
        &self,
        issue: &str,
        description: &str,
        priority: Option<i64>,
        add_labels: &[String],
        remove_labels: &[String],
    ) -> Result<()> {
        let Some(store) = self.own()? else {
            let priority = priority.map(|p| p.to_string());
            return bd::rewrite(&self.project, issue, description, priority.as_deref(), add_labels, remove_labels);
        };
        let edit = Edit { description: Some(description), priority, add_labels, remove_labels, ..Edit::default() };
        store.edit(issue, &edit)
    }

    /// `issue` ждёт `on`.
    pub fn block(&self, issue: &str, on: &str) -> Result<()> {
        match self.own()? {
            Some(store) => store.block(issue, on),
            None => bd::block(&self.project, issue, on),
        }
    }

    pub fn unblock(&self, issue: &str, on: &str) -> Result<()> {
        match self.own()? {
            Some(store) => store.unblock(issue, on),
            None => bd::unblock(&self.project, issue, on),
        }
    }

    /// Убирает задачу из готовых: отложенную очередь не берёт.
    pub fn defer(&self, issue: &str) -> Result<()> {
        let Some(store) = self.own()? else { return bd::defer(&self.project, issue) };
        // Закрытую, пока человек смотрел на экран, статус вернул бы к незакрытым.
        ensure!(status(&store, issue)? != Status::Closed, words::task_closed_defer(issue));
        store.edit(issue, &Edit { status: Some(Status::Deferred), ..Edit::default() })
    }

    pub fn undefer(&self, issue: &str) -> Result<()> {
        let Some(store) = self.own()? else { return bd::undefer(&self.project, issue) };
        if status(&store, issue)? != Status::Deferred {
            return Ok(());
        }
        store.edit(issue, &Edit { status: Some(Status::Open), ..Edit::default() })
    }

    /// Откладывает задачу и ставит метки одним действием: сбой не оставит одно без другого.
    pub fn hide(&self, issue: &str, add_labels: &[String]) -> Result<()> {
        let Some(store) = self.own()? else {
            return bd::mark(&self.project, issue, "deferred", "--add-label", add_labels);
        };
        store.edit(issue, &Edit { status: Some(Status::Deferred), add_labels, ..Edit::default() })
    }

    /// Возвращает спрятанную через `hide` и снимает метки.
    pub fn unhide(&self, issue: &str, remove_labels: &[String]) -> Result<()> {
        let Some(store) = self.own()? else {
            return bd::mark(&self.project, issue, "open", "--remove-label", remove_labels);
        };
        store.edit(issue, &Edit { status: Some(Status::Open), remove_labels, ..Edit::default() })
    }

    /// Закрывает задачу как дубль `of`.
    pub fn duplicate(&self, issue: &str, of: &str) -> Result<()> {
        match self.own()? {
            Some(store) => store.duplicate(issue, of),
            None => bd::duplicate(&self.project, issue, of),
        }
    }

    /// Дописывает к заметкам задачи.
    pub fn append_notes(&self, issue: &str, text: &str) -> Result<()> {
        match self.own()? {
            Some(store) => store.edit(issue, &Edit { append_notes: Some(text), ..Edit::default() }),
            None => bd::append_notes(&self.project, issue, text),
        }
    }

    pub fn label(&self, issue: &str, label: &str) -> Result<()> {
        match self.own()? {
            Some(store) => store.edit(issue, &Edit { add_labels: &[label.to_owned()], ..Edit::default() }),
            None => bd::label(&self.project, issue, label),
        }
    }

    /// Снимает метку с задачи; сами задачи остаются.
    pub fn unlabel(&self, issue: &str, label: &str) -> Result<()> {
        match self.own()? {
            Some(store) => store.edit(issue, &Edit { remove_labels: &[label.to_owned()], ..Edit::default() }),
            None => bd::unlabel(&self.project, issue, label),
        }
    }

    /// Поднимает остановленный сервер базы Dolt; у своего хранилища сервера нет.
    pub fn start_dolt(&self) -> Result<()> {
        if self.own.is_some() { Ok(()) } else { bd::start_dolt(&self.project) }
    }
}

fn status(store: &Store, issue: &str) -> Result<Status> {
    let all = store.list()?;
    Ok(all.iter().find(|x| x.id == issue).with_context(|| format!("нет задачи {issue}"))?.status)
}

/// Кто пишет — по тем же правилам, что у bd: переменная окружения, имя из git, имя пользователя.
pub fn author(project: &Path) -> String {
    let set = |name: &str| std::env::var(name).ok().filter(|v| !v.trim().is_empty());
    set("BEADS_ACTOR")
        .or_else(|| set("BD_ACTOR"))
        .or_else(|| places::git(project, &["config", "user.name"]).into_iter().next())
        .filter(|name| !name.is_empty())
        .or_else(|| set("USER"))
        .unwrap_or_else(|| "bdvr".to_owned())
}

/// Поля спеки из флагов `bd create`: скиллы зовут `bdvr spec` одинаково при любом хранилище.
#[derive(Default)]
struct SpecFields {
    description: String,
    design: String,
    acceptance: String,
    notes: String,
    priority: Option<i64>,
    labels: Vec<String>,
}

impl SpecFields {
    fn read(flags: &[String]) -> Result<Self> {
        let mut out = Self::default();
        let mut flags = flags.iter();
        while let Some(flag) = flags.next() {
            let (name, value) = match flag.split_once('=') {
                Some((name, value)) if name.starts_with("--") => (name, value.to_owned()),
                _ => (flag.as_str(), String::new()),
            };
            let field = match name {
                "--description" | "-d" | "--body-file" => &mut out.description,
                "--design" | "--design-file" => &mut out.design,
                "--acceptance" => &mut out.acceptance,
                "--notes" => &mut out.notes,
                "--priority" | "-p" | "--labels" | "--label" | "-l" => &mut String::new(),
                _ => bail!(words::spec_flag(name)),
            };
            let value = if flag == name {
                flags.next().with_context(|| format!("у {name} нет значения"))?.clone()
            } else {
                value
            };
            match name {
                "--body-file" | "--design-file" => *field = text(&value)?,
                "--priority" | "-p" => {
                    let number = value.strip_prefix(['P', 'p']).unwrap_or(&value).parse();
                    out.priority = Some(number.with_context(|| format!("приоритет «{value}» — не число"))?);
                }
                "--labels" | "--label" | "-l" => {
                    out.labels.extend(value.split(',').map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned));
                }
                _ => *field = value,
            }
        }
        Ok(out)
    }
}

/// Текст из файла; «-» — стандартный ввод.
fn text(file: &str) -> Result<String> {
    let text = if file == "-" {
        ensure!(!io::stdin().is_terminal(), words::TASK_EMPTY_TEXT);
        io::read_to_string(io::stdin()).context("не прочитать стандартный ввод")?
    } else {
        std::fs::read_to_string(file).with_context(|| format!("не прочитать {file}"))?
    };
    Ok(text.trim_end().to_owned())
}
