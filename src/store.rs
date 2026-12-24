//! Своё хранилище задач: один файл SQLite на проект, отдельно от доски — её можно потерять, задачи нельзя.
//!
//! Каждое действие — одна транзакция: в ней и изменение, и запись о нём в журнале. Отдаёт тот же
//! [`Issue`], что и `bd.rs`. Команд здесь нет.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File, Permissions};
use std::io::{ErrorKind, Read, Write as _};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Error, Result, bail, ensure};
use jiff::Timestamp;
use rusqlite::config::DbConfig;
use rusqlite::{Connection, ErrorCode, OpenFlags, OptionalExtension, Transaction, TransactionBehavior, params};

use crate::board::{at, use_wal};
use crate::model::{Dep, Issue, Status};
use crate::proc::{self, Cmd};
use crate::{bd, words};

mod backup;
mod records;

pub use backup::{Backup, DAYS, KEEP_DAYS, KEEP_MONTHS, Keep, MONTHS, Restored};
pub use records::{HISTORY, PREFIX, Record};

/// Версия таблиц. Другую не открываем: старая программа испортила бы то, чего не знает.
const VERSION: i64 = 1 + STEPS.len() as i64;
/// SQL перехода на следующую версию, по порядку. `TABLES` — версия 1: новая база проходит те же шаги.
const STEPS: &[&str] = &[];

const TABLES: &str = "
    CREATE TABLE setting (key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;
    CREATE TABLE issue (n INTEGER PRIMARY KEY, id TEXT NOT NULL UNIQUE, title TEXT NOT NULL DEFAULT '',
                        description TEXT NOT NULL DEFAULT '', design TEXT NOT NULL DEFAULT '',
                        acceptance TEXT NOT NULL DEFAULT '', notes TEXT NOT NULL DEFAULT '',
                        status TEXT NOT NULL DEFAULT 'open', priority INTEGER NOT NULL DEFAULT 2,
                        type TEXT NOT NULL DEFAULT '', created INTEGER NOT NULL, closed INTEGER,
                        extra TEXT NOT NULL DEFAULT '{}') STRICT;
    CREATE TABLE label (issue TEXT NOT NULL REFERENCES issue (id), name TEXT NOT NULL,
                        PRIMARY KEY (issue, name)) STRICT, WITHOUT ROWID;
    CREATE TABLE link (n INTEGER PRIMARY KEY, issue TEXT NOT NULL REFERENCES issue (id),
                       target TEXT NOT NULL, kind TEXT NOT NULL, extra TEXT NOT NULL DEFAULT '{}',
                       UNIQUE (issue, target, kind)) STRICT;
    CREATE UNIQUE INDEX link_parent ON link (issue) WHERE kind = 'parent-child';
    CREATE INDEX link_target ON link (target);
    CREATE TABLE comment (n INTEGER PRIMARY KEY, issue TEXT NOT NULL REFERENCES issue (id), at INTEGER NOT NULL,
                          who TEXT NOT NULL, text TEXT NOT NULL, extra TEXT NOT NULL DEFAULT '{}') STRICT;
    CREATE INDEX comment_issue ON comment (issue, n);
    CREATE TABLE log (n INTEGER PRIMARY KEY, issue TEXT NOT NULL, at INTEGER NOT NULL, who TEXT NOT NULL,
                      field TEXT NOT NULL, was TEXT, now TEXT) STRICT;
    CREATE INDEX log_issue ON log (issue, n);";

/// Виды связей, у которых здесь есть смысл; остальные просто хранятся.
const EPIC: &str = "epic";
const BLOCKS: &str = "blocks";
const PARENT: &str = "parent-child";
const DUPLICATES: &str = "duplicates";

/// Номер проекта в общей папке git.
const PROJECT: &str = "bdvr-project";
const FILE: &str = "tasks.db";

/// Сколько ждать чужую запись: на перегруженной машине бывало 6,6 с [замер 24.12.2026].
const WAIT: Duration = Duration::from_secs(60);

/// Какой ID получит новая задача.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Id<'a> {
    /// `<префикс>-<случайные знаки>`.
    #[default]
    Any,
    /// `<префикс>-<слово>`; занятый — отказ.
    Named(&'a str),
    /// Следующий номер в этой задаче: `<её ID>.N`.
    In(&'a str),
}

/// Новая задача.
#[derive(Debug, Clone, Copy)]
pub struct New<'a> {
    pub id: Id<'a>,
    pub title: &'a str,
    pub description: &'a str,
    pub design: &'a str,
    pub acceptance: &'a str,
    pub notes: &'a str,
    pub issue_type: &'a str,
    pub status: Status,
    pub priority: i64,
    pub labels: &'a [String],
    /// Взять и метки той, в которой заводится: `bd create --parent` так и делает.
    pub inherit: bool,
    /// Связи новой задачи: `(вид, с кем)`.
    pub links: &'a [(&'a str, &'a str)],
}

impl Default for New<'_> {
    fn default() -> Self {
        Self {
            id: Id::Any,
            title: "",
            description: "",
            design: "",
            acceptance: "",
            notes: "",
            issue_type: "task",
            status: Status::Open,
            priority: 2,
            labels: &[],
            inherit: false,
            links: &[],
        }
    }
}

/// Что поменять в задаче одним действием; `None` — оставить.
#[derive(Debug, Clone, Copy, Default)]
pub struct Edit<'a> {
    pub title: Option<&'a str>,
    pub description: Option<&'a str>,
    pub design: Option<&'a str>,
    pub acceptance: Option<&'a str>,
    pub notes: Option<&'a str>,
    /// Дописать к заметкам с новой строки.
    pub append_notes: Option<&'a str>,
    pub issue_type: Option<&'a str>,
    pub status: Option<Status>,
    pub priority: Option<i64>,
    pub add_labels: &'a [String],
    pub remove_labels: &'a [String],
    /// Переложить в другую задачу; пустая строка — вынуть.
    pub parent: Option<&'a str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    pub at: Timestamp,
    pub who: String,
    pub text: String,
}

/// Запись журнала. Поле — столбец задачи, `label`, `comment` или вид связи; у новой задачи прежнего
/// значения нет.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub at: Timestamp,
    pub who: String,
    pub field: String,
    pub was: Option<String>,
    pub now: Option<String>,
}

#[derive(Debug)]
pub struct Store {
    db: Connection,
    path: PathBuf,
    who: String,
    keep: Keep,
}

impl Store {
    /// Файл задач проекта внутри `root`; `None` — номера у проекта ещё нет. Ничего не создаёт.
    pub fn place(root: &Path, project: &Path) -> Result<Option<PathBuf>> {
        let file = number_file(project)?;
        let number = match fs::read_to_string(&file) {
            Ok(text) => text.trim().to_owned(),
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e).with_context(|| format!("не прочитать {}", file.display())),
        };
        // Номер становится именем папки: чужой текст увёл бы за пределы `root`.
        let good = number.len() == 32 && number.chars().all(|c| c.is_ascii_hexdigit());
        ensure!(good, "{}: это не номер проекта", file.display());
        Ok(Some(root.join("tasks").join(number).join(FILE)))
    }

    /// Заводит пустое хранилище; ID его задач начинаются с `prefix`. Уже заведённое не трогает — отказ.
    pub fn create(root: &Path, project: &Path, prefix: &str, who: &str) -> Result<Self> {
        good_prefix(prefix)?;
        let path = Self::ready(root, project)?;
        let new = whole(&path, |new| {
            let mut db = Connection::open(new)?;
            db.pragma_update(None, "fullfsync", true)?;
            tables(&mut db, prefix)?;
            db.close().map_err(|(_, e)| e.into())
        })?;
        ensure!(new, words::store_exists(&path));
        Self::at(&path, who)
    }

    /// Путь файла задач, где уже есть всё, кроме самого файла: номер проекта и папка.
    fn ready(root: &Path, project: &Path) -> Result<PathBuf> {
        let path = match Self::place(root, project)? {
            Some(path) => path,
            None => {
                whole(&number_file(project)?, |new| {
                    let mut file = File::create_new(new)?;
                    file.write_all(random()?.as_bytes())?;
                    Ok(file.sync_all()?)
                })?;
                Self::place(root, project)?.context("номер проекта пропал")?
            }
        };
        let dir = path.parent().context("у хранилища нет папки")?;
        let made = fs::create_dir_all(dir).and_then(|()| fs::set_permissions(dir, Permissions::from_mode(0o700)));
        made.with_context(|| format!("не создать {}", dir.display()))?;
        Ok(path)
    }

    /// Хранилище проекта; незаведённое — отказ: пустое вместо пропавшего скрыло бы потерю.
    pub fn open(root: &Path, project: &Path, who: &str) -> Result<Self> {
        let path = Self::place(root, project)?.with_context(|| words::no_store(project))?;
        ensure!(path.exists(), words::store_lost(&path));
        Self::at(&path, who)
    }

    fn at(path: &Path, who: &str) -> Result<Self> {
        ensure!(!who.trim().is_empty(), "хранилищу не сказано, кто пишет");
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let ready = || -> Result<Connection> {
            let db = Connection::open_with_flags(path, flags)?;
            db.busy_timeout(WAIT)?;
            // Закрываясь, SQLite переносит журнал WAL в сам файл. Пока файл не проверен, менять его нельзя.
            db.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
            Self::upgrade(path, STEPS)?;
            known(path, &db)?;
            let health: String = db.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
            ensure!(health == "ok", words::store_broken(path, &health));
            use_wal(&db)?;
            db.pragma_update(None, "foreign_keys", true)?;
            // Без fullfsync macOS оставляет записанное в памяти диска, и сбой питания его теряет.
            db.pragma_update(None, "synchronous", "FULL")?;
            db.pragma_update(None, "fullfsync", true)?;
            db.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, false)?;
            Ok(db)
        };
        let db = ready().map_err(|e| plain(path, e))?;
        Ok(Self { db, path: path.to_owned(), who: who.to_owned(), keep: Keep::default() })
    }

    /// Сколько копий хранить: из настроек проекта.
    pub fn keeping(mut self, keep: Keep) -> Self {
        self.keep = keep;
        self
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Все задачи, закрытые тоже, в порядке заведения.
    pub fn list(&self) -> Result<Vec<Issue>> {
        self.read(|tx| {
            let mut rows = tx.prepare(
                "SELECT id, title, description, design, acceptance, notes, status, priority, type, created, closed,
                        (SELECT count(*) FROM comment WHERE issue = issue.id),
                        coalesce(json_extract(extra, '$.is_template'), 0) FROM issue ORDER BY n",
            )?;
            let rows = rows.query_map([], |r| {
                Ok(Issue {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    description: r.get(2)?,
                    design: r.get(3)?,
                    acceptance_criteria: r.get(4)?,
                    notes: r.get(5)?,
                    status: r.get::<_, String>(6)?.into(),
                    priority: r.get(7)?,
                    issue_type: r.get(8)?,
                    created_at: at(r, 9)?,
                    closed_at: r.get::<_, Option<i64>>(10)?.map(|_| at(r, 10)).transpose()?,
                    comment_count: r.get::<_, u32>(11)?.into(),
                    is_template: r.get(12)?,
                    ..Issue::default()
                })
            })?;
            let mut all = rows.collect::<rusqlite::Result<Vec<_>>>()?;
            let index: HashMap<String, usize> = all.iter().enumerate().map(|(i, x)| (x.id.clone(), i)).collect();
            let mut labels = tx.prepare("SELECT issue, name FROM label ORDER BY issue, name")?;
            for row in labels.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get(1)?)))? {
                let (id, name) = row?;
                all[index[&id]].labels.push(name);
            }
            for dep in links(tx)? {
                let x = &mut all[index[&dep.issue_id]];
                if dep.kind == PARENT {
                    x.parent.clone_from(&dep.depends_on_id);
                }
                x.dependencies.push(dep);
            }
            Ok(all)
        })
    }

    /// Комментарии задачи от старых к новым.
    pub fn comments(&self, issue: &str) -> Result<Vec<Comment>> {
        self.read(|tx| {
            exists(tx, issue)?;
            let mut rows = tx.prepare("SELECT at, who, text FROM comment WHERE issue = ?1 ORDER BY n")?;
            let rows = rows.query_map([issue], |r| Ok(Comment { at: at(r, 0)?, who: r.get(1)?, text: r.get(2)? }))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
    }

    /// Комментарии всех задач по их ID, у каждой от старых к новым.
    pub fn all_comments(&self) -> Result<HashMap<String, Vec<Comment>>> {
        self.read(|tx| {
            let mut rows = tx.prepare("SELECT issue, at, who, text FROM comment ORDER BY n")?;
            let rows = rows.query_map([], |r| {
                Ok((r.get::<_, String>(0)?, Comment { at: at(r, 1)?, who: r.get(2)?, text: r.get(3)? }))
            })?;
            let mut all: HashMap<String, Vec<Comment>> = HashMap::new();
            for row in rows {
                let (issue, comment) = row?;
                all.entry(issue).or_default().push(comment);
            }
            Ok(all)
        })
    }

    /// Журнал задачи от старых записей к новым.
    pub fn log(&self, issue: &str) -> Result<Vec<Change>> {
        self.read(|tx| {
            exists(tx, issue)?;
            let mut rows = tx.prepare("SELECT at, who, field, was, now FROM log WHERE issue = ?1 ORDER BY n")?;
            let rows = rows.query_map([issue], |r| {
                Ok(Change { at: at(r, 0)?, who: r.get(1)?, field: r.get(2)?, was: r.get(3)?, now: r.get(4)? })
            })?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
    }

    /// Последний вопрос задачи, если на него ещё не ответили.
    pub fn question(&self, issue: &str) -> Result<Option<String>> {
        Ok(bd::unanswered(self.comments(issue)?.iter().map(|c| c.text.as_str())))
    }

    /// Заводит задачу и возвращает её ID.
    pub fn add(&self, new: &New) -> Result<String> {
        if let Id::Named(word) = new.id {
            bd::good_name(word)?;
        }
        good(Some(new.title), Some(new.issue_type), Some(new.status), Some(new.priority))?;
        self.write(|w| {
            let id = match new.id {
                Id::Any => w.free_id()?,
                Id::Named(word) => {
                    let id = format!("{}-{word}", w.prefix()?);
                    ensure!(!found(w.tx, &id)?, "ID {id} уже занят");
                    id
                }
                Id::In(parent) => {
                    exists(w.tx, parent)?;
                    w.next_in(parent)?
                }
            };
            let closed = (new.status == Status::Closed).then(|| w.at.as_millisecond());
            w.tx.execute(
                "INSERT INTO issue (id, title, description, design, acceptance, notes, status, priority, type, created,
                                    closed) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    id,
                    new.title,
                    new.description,
                    new.design,
                    new.acceptance,
                    new.notes,
                    new.status.name(),
                    new.priority,
                    new.issue_type,
                    w.at.as_millisecond(),
                    closed
                ],
            )?;
            let first = [
                ("title", new.title),
                ("description", new.description),
                ("design", new.design),
                ("acceptance", new.acceptance),
                ("notes", new.notes),
                ("status", new.status.name()),
                ("priority", &new.priority.to_string()),
                ("type", new.issue_type),
            ];
            for (field, text) in first.into_iter().filter(|(_, text)| !text.is_empty()) {
                w.log(&id, field, None, Some(text))?;
            }
            for name in new.labels {
                w.label(&id, name)?;
            }
            if let Id::In(parent) = new.id {
                w.link(&id, PARENT, parent)?;
                if new.inherit {
                    let mut labels = w.tx.prepare("SELECT name FROM label WHERE issue = ?1")?;
                    for name in labels.query_map([parent], |r| r.get::<_, String>(0))?.collect::<Vec<_>>() {
                        w.label(&id, &name?)?;
                    }
                }
            }
            for (kind, on) in new.links {
                w.link(&id, kind, on)?;
            }
            Ok(id)
        })
    }

    /// Меняет поля, статус и метки разом: сбой не оставит одно без другого.
    pub fn edit(&self, issue: &str, edit: &Edit) -> Result<()> {
        good(edit.title, edit.issue_type, edit.status, edit.priority)?;
        self.write(|w| {
            exists(w.tx, issue)?;
            w.edit(issue, edit)
        })
    }

    /// Закрывает задачу; закрытую другой сессией — не ошибка.
    pub fn close(&self, issue: &str) -> Result<()> {
        self.edit(issue, &Edit { status: Some(Status::Closed), ..Edit::default() })
    }

    /// Открывает закрытую задачу; незакрытую не трогает.
    pub fn reopen(&self, issue: &str) -> Result<()> {
        self.write(|w| {
            exists(w.tx, issue)?;
            if w.get(issue, "status")? == Status::Closed.name() { w.status(issue, Status::Open) } else { Ok(()) }
        })
    }

    /// Закрывает задачу как дубль `of`.
    pub fn duplicate(&self, issue: &str, of: &str) -> Result<()> {
        self.write(|w| {
            exists(w.tx, issue)?;
            w.link(issue, DUPLICATES, of)?;
            w.status(issue, Status::Closed)
        })
    }

    /// `issue` ждёт `on`. Круг — отказ: ни одну задачу круга нельзя было бы начать.
    pub fn block(&self, issue: &str, on: &str) -> Result<()> {
        self.link(issue, BLOCKS, on)
    }

    pub fn unblock(&self, issue: &str, on: &str) -> Result<()> {
        self.unlink(issue, BLOCKS, on)
    }

    /// Связывает задачи; такая связь уже есть — не ошибка.
    pub fn link(&self, issue: &str, kind: &str, on: &str) -> Result<()> {
        self.write(|w| {
            exists(w.tx, issue)?;
            w.link(issue, kind, on)
        })
    }

    /// Убирает связь; её нет — не ошибка.
    pub fn unlink(&self, issue: &str, kind: &str, on: &str) -> Result<()> {
        self.write(|w| {
            exists(w.tx, issue)?;
            let sql = "DELETE FROM link WHERE issue = ?1 AND kind = ?2 AND target = ?3";
            if w.tx.execute(sql, [issue, kind, on])? > 0 {
                w.log(issue, kind, Some(on), None)?;
            }
            Ok(())
        })
    }

    pub fn comment(&self, issue: &str, text: &str) -> Result<()> {
        ensure!(!text.trim().is_empty(), "пустой комментарий");
        self.write(|w| {
            exists(w.tx, issue)?;
            w.tx.execute(
                "INSERT INTO comment (issue, at, who, text) VALUES (?1, ?2, ?3, ?4)",
                params![issue, w.at.as_millisecond(), w.who, text],
            )?;
            w.log(issue, "comment", None, Some(text))
        })
    }

    /// Записывает вопрос сессии к задаче.
    pub fn ask(&self, issue: &str, text: &str) -> Result<()> {
        ensure!(!text.trim().is_empty(), "пустой вопрос");
        self.comment(issue, &format!("{} {text}", bd::QUESTION))
    }

    /// Записывает ответ человека к задаче.
    pub fn answer(&self, issue: &str, text: &str) -> Result<()> {
        ensure!(!text.trim().is_empty(), "пустой ответ");
        self.comment(issue, &format!("{} {text}", bd::ANSWER))
    }

    /// Чтение одним снимком: задача, её метки и связи — из одного времени.
    fn read<T>(&self, what: impl FnOnce(&Transaction) -> Result<T>) -> Result<T> {
        let run = || {
            let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Deferred)?;
            known(&self.path, &tx)?;
            what(&tx)
        };
        run().map_err(|e| plain(&self.path, e))
    }

    fn write<T>(&self, what: impl FnOnce(&Write) -> Result<T>) -> Result<T> {
        // До транзакции: VACUUM внутри неё не выполняется.
        self.daily();
        let run = || {
            let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
            // Пока эта программа шла, таблицы могла сменить новая.
            known(&self.path, &tx)?;
            // Время — уже после ожидания: иначе записи журнала шли бы не по порядку.
            let done = what(&Write { tx: &tx, who: &self.who, at: Timestamp::now() })?;
            tx.commit()?;
            Ok(done)
        };
        run().map_err(|e| plain(&self.path, e))
    }
}

/// Идущая запись. Всё, что меняет задачу, проходит здесь и само пишет в журнал.
struct Write<'a> {
    tx: &'a Transaction<'a>,
    who: &'a str,
    at: Timestamp,
}

impl Write<'_> {
    fn log(&self, issue: &str, field: &str, was: Option<&str>, now: Option<&str>) -> Result<()> {
        self.tx.execute(
            "INSERT INTO log (issue, at, who, field, was, now) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![issue, self.at.as_millisecond(), self.who, field, was, now],
        )?;
        Ok(())
    }

    fn get(&self, issue: &str, field: &'static str) -> Result<String> {
        let sql = format!("SELECT CAST({field} AS TEXT) FROM issue WHERE id = ?1");
        Ok(self.tx.query_row(&sql, [issue], |r| r.get(0))?)
    }

    fn set(&self, issue: &str, field: &'static str, now: &str) -> Result<()> {
        let was = self.get(issue, field)?;
        if was == now {
            return Ok(());
        }
        self.tx.execute(&format!("UPDATE issue SET {field} = ?2 WHERE id = ?1"), [issue, now])?;
        self.log(issue, field, Some(&was), Some(now))
    }

    fn edit(&self, issue: &str, edit: &Edit) -> Result<()> {
        let texts = [
            ("title", edit.title),
            ("description", edit.description),
            ("design", edit.design),
            ("acceptance", edit.acceptance),
            ("notes", edit.notes),
            ("type", edit.issue_type),
        ];
        for (field, text) in texts {
            if let Some(text) = text {
                self.set(issue, field, text)?;
            }
        }
        if let Some(more) = edit.append_notes {
            let notes = self.get(issue, "notes")?;
            let notes = if notes.is_empty() { more.to_owned() } else { format!("{notes}\n{more}") };
            self.set(issue, "notes", &notes)?;
        }
        if let Some(priority) = edit.priority {
            self.set(issue, "priority", &priority.to_string())?;
        }
        for name in edit.remove_labels {
            if self.tx.execute("DELETE FROM label WHERE issue = ?1 AND name = ?2", [issue, name])? > 0 {
                self.log(issue, "label", Some(name), None)?;
            }
        }
        for name in edit.add_labels {
            self.label(issue, name)?;
        }
        if let Some(parent) = edit.parent {
            self.move_into(issue, parent)?;
        }
        edit.status.map_or(Ok(()), |status| self.status(issue, status))
    }

    /// Прежний родитель снимается той же транзакцией: отказ по новому оставит задачу на месте.
    fn move_into(&self, issue: &str, parent: &str) -> Result<()> {
        let sql = "SELECT target FROM link WHERE issue = ?1 AND kind = ?2";
        let was = self.tx.query_row(sql, [issue, PARENT], |r| r.get::<_, String>(0)).optional()?;
        if was.as_deref().unwrap_or_default() == parent {
            return Ok(());
        }
        if let Some(was) = was {
            self.tx.execute("DELETE FROM link WHERE issue = ?1 AND kind = ?2", [issue, PARENT])?;
            self.log(issue, PARENT, Some(&was), None)?;
        }
        if parent.is_empty() { Ok(()) } else { self.link(issue, PARENT, parent) }
    }

    fn label(&self, issue: &str, name: &str) -> Result<()> {
        ensure!(!name.trim().is_empty(), "пустая метка");
        if self.tx.execute("INSERT OR IGNORE INTO label VALUES (?1, ?2)", [issue, name])? > 0 {
            self.log(issue, "label", None, Some(name))?;
        }
        Ok(())
    }

    /// Эпик не закрыть, пока внутри есть незакрытое, а с последним закрытым он закрывается сам, как в
    /// bd: очередь на это рассчитывает. У обычной задачи своя работа, и подзадачи её не держат.
    fn status(&self, issue: &str, now: Status) -> Result<()> {
        if self.get(issue, "status")? == now.name() {
            return Ok(());
        }
        let closed = now == Status::Closed;
        if closed && self.get(issue, "type")? == EPIC {
            let inside = self.open_inside(issue)?;
            ensure!(inside.is_empty(), words::store_open_inside(issue, &inside));
        }
        self.mark(issue, now)?;
        if closed { self.close_done_epics(issue) } else { Ok(()) }
    }

    fn mark(&self, issue: &str, now: Status) -> Result<()> {
        self.set(issue, "status", now.name())?;
        let at = (now == Status::Closed).then(|| self.at.as_millisecond());
        self.tx.execute("UPDATE issue SET closed = ?2 WHERE id = ?1", params![issue, at])?;
        Ok(())
    }

    /// Незакрытое внутри на любой глубине, кроме служебных записей: то же, что `Forest::open_in`.
    fn open_inside(&self, issue: &str) -> Result<Vec<String>> {
        let mut inside = self.tx.prepare(
            "WITH RECURSIVE inside(id) AS (
                 SELECT issue FROM link WHERE target = ?1 AND kind = ?2
                 UNION SELECT link.issue FROM link JOIN inside ON target = inside.id WHERE kind = ?2)
             SELECT issue.id FROM inside JOIN issue USING (id)
             WHERE status <> 'closed' AND type <> 'event' AND issue.id <> ?1 ORDER BY issue.n",
        )?;
        let inside = inside.query_map([issue, PARENT], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(inside)
    }

    /// Эпики над закрытой задачей, в которых не осталось незакрытого: ближний первым, иначе он
    /// держал бы внешний.
    fn close_done_epics(&self, issue: &str) -> Result<()> {
        // Родитель перенесённой задачи мог быть удалён ещё в beads.
        let sql = "SELECT target FROM link JOIN issue ON id = target WHERE link.issue = ?1 AND kind = ?2";
        let (mut at, mut seen) = (issue.to_owned(), HashSet::new());
        while let Some(parent) = self.tx.query_row(sql, [&at, PARENT], |r| r.get::<_, String>(0)).optional()? {
            if !seen.insert(parent.clone()) {
                break;
            }
            if self.get(&parent, "type")? == EPIC && self.open_inside(&parent)?.is_empty() {
                self.mark(&parent, Status::Closed)?;
            }
            at = parent;
        }
        Ok(())
    }

    fn link(&self, issue: &str, kind: &str, on: &str) -> Result<()> {
        ensure!(!kind.trim().is_empty(), "у связи нет вида");
        exists(self.tx, on)?;
        ensure!(issue != on, "{issue} не связать с самой собой");
        let have = "SELECT 1 FROM link WHERE issue = ?1 AND kind = ?2 AND target = ?3";
        if self.tx.query_row(have, [issue, kind, on], |_| Ok(())).optional()?.is_some() {
            return Ok(());
        }
        if kind == PARENT {
            let sql = "SELECT target FROM link WHERE issue = ?1 AND kind = ?2";
            let parent = self.tx.query_row(sql, [issue, PARENT], |r| r.get::<_, String>(0)).optional()?;
            if let Some(parent) = parent {
                bail!("{issue} уже лежит в {parent}");
            }
        }
        self.tx.execute("INSERT INTO link (issue, target, kind) VALUES (?1, ?2, ?3)", [issue, on, kind])?;
        if (kind == BLOCKS || kind == PARENT)
            && let Some(circle) = circle(&links(self.tx)?, issue)
        {
            bail!(words::store_circle(&circle));
        }
        self.log(issue, kind, None, Some(on))
    }

    fn prefix(&self) -> Result<String> {
        Ok(self.tx.query_row("SELECT value FROM setting WHERE key = 'prefix'", [], |r| r.get(0))?)
    }

    /// Три случайных знака, а когда свободных мало — больше.
    fn free_id(&self) -> Result<String> {
        let prefix = self.prefix()?;
        for tries in 0..200 {
            let len = 3 + tries / 20;
            let mut n: i64 = self.tx.query_row("SELECT abs(random() % ?1)", [36_i64.pow(len)], |r| r.get(0))?;
            let mut id = format!("{prefix}-");
            for _ in 0..len {
                id.push(char::from(b"0123456789abcdefghijklmnopqrstuvwxyz"[(n % 36) as usize]));
                n /= 36;
            }
            if !found(self.tx, &id)? {
                return Ok(id);
            }
        }
        bail!("не нашлось свободного ID")
    }

    /// Номера берутся из самих ID, а не из связей: вынутая из эпика задача свой номер сохраняет.
    fn next_in(&self, parent: &str) -> Result<String> {
        let start = format!("{parent}.");
        let mut ids =
            self.tx.prepare("SELECT substr(id, length(?1) + 1) FROM issue WHERE substr(id, 1, length(?1)) = ?1")?;
        let ids = ids.query_map([&start], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
        let last = ids.iter().filter_map(|n| n.parse::<u32>().ok()).max().unwrap_or(0);
        Ok(format!("{start}{}", last + 1))
    }
}

fn good(title: Option<&str>, kind: Option<&str>, status: Option<Status>, priority: Option<i64>) -> Result<()> {
    ensure!(title.is_none_or(|t| !t.trim().is_empty()), "у задачи нет названия");
    ensure!(kind.is_none_or(|k| !k.trim().is_empty()), "у задачи нет типа");
    ensure!(status != Some(Status::Other), "такого статуса нет");
    ensure!(priority.is_none_or(|p| (0..=4).contains(&p)), "приоритет бывает от 0 до 4");
    Ok(())
}

fn good_prefix(prefix: &str) -> Result<()> {
    let good = prefix.starts_with(|c: char| c.is_ascii_alphanumeric())
        && prefix.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    ensure!(good, "начало ID «{prefix}» не годится: латинские буквы, цифры, дефис, точка и подчёркивание");
    Ok(())
}

/// Таблицы пустого хранилища.
fn tables(db: &mut Connection, prefix: &str) -> Result<()> {
    let tx = db.transaction()?;
    tx.execute_batch(TABLES)?;
    tx.execute("INSERT INTO setting VALUES ('prefix', ?1)", [prefix])?;
    for step in STEPS {
        tx.execute_batch(step)?;
    }
    tx.pragma_update(None, "user_version", VERSION)?;
    Ok(tx.commit()?)
}

fn found(tx: &Transaction, issue: &str) -> Result<bool> {
    Ok(tx.query_row("SELECT EXISTS (SELECT 1 FROM issue WHERE id = ?1)", [issue], |r| r.get(0))?)
}

fn exists(tx: &Transaction, issue: &str) -> Result<()> {
    ensure!(found(tx, issue)?, "нет задачи {issue}");
    Ok(())
}

fn links(tx: &Transaction) -> Result<Vec<Dep>> {
    let mut rows = tx.prepare("SELECT issue, target, kind FROM link ORDER BY n")?;
    let rows = rows.query_map([], |r| Ok(Dep { issue_id: r.get(0)?, depends_on_id: r.get(1)?, kind: r.get(2)? }))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Круг ожидания через `issue`: `[a, b, a]` — `a` ждёт `b`, а та — `a`. Очередь держит задачу и из-за
/// блокеров того, в чём она лежит, а эпик кончается после своих задач, поэтому у каждой два
/// события — начало и конец.
fn circle(links: &[Dep], issue: &str) -> Option<Vec<String>> {
    let mut after: HashMap<(&str, bool), Vec<(&str, bool)>> = HashMap::new();
    for dep in links {
        let (one, other) = (dep.issue_id.as_str(), dep.depends_on_id.as_str());
        match dep.kind.as_str() {
            BLOCKS => after.entry((one, false)).or_default().push((other, true)),
            PARENT => {
                after.entry((one, false)).or_default().push((other, false));
                after.entry((other, true)).or_default().push((one, true));
            }
            _ => {}
        }
    }
    let begin = (issue, false);
    let mut from = HashMap::new();
    let mut seen = HashSet::from([begin]);
    let mut stack = vec![begin];
    while let Some(event) = stack.pop() {
        // Конец задачи всегда после её начала.
        let own = event.1.then_some((event.0, false));
        for next in after.get(&event).into_iter().flatten().copied().chain(own) {
            if next == begin {
                let mut path = vec![issue.to_owned()];
                let mut step = Some(event);
                while let Some(e) = step {
                    path.push(e.0.to_owned());
                    step = from.get(&e).copied();
                }
                path.reverse();
                path.dedup();
                return Some(path);
            }
            if seen.insert(next) {
                from.insert(next, event);
                stack.push(next);
            }
        }
    }
    None
}

fn known(path: &Path, db: &Connection) -> Result<()> {
    let version = db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))?;
    ensure!(version != 0, words::store_broken(path, "таблиц bdvr в нём нет"));
    ensure!(version == VERSION, words::store_version(version, VERSION));
    Ok(())
}

/// Отказ SQLite словами: что случилось с файлом и записано ли что-нибудь.
fn plain(path: &Path, e: Error) -> Error {
    match e.downcast_ref::<rusqlite::Error>().and_then(rusqlite::Error::sqlite_error_code) {
        Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase) => {
            Error::msg(words::store_broken(path, &e.to_string()))
        }
        Some(ErrorCode::DatabaseBusy) => Error::msg(words::store_busy(path)),
        Some(_) => e.context(format!("хранилище задач {}", path.display())),
        None => e,
    }
}

fn number_file(project: &Path) -> Result<PathBuf> {
    let common = proc::run(&Cmd {
        program: "git".into(),
        args: ["rev-parse", "--path-format=absolute", "--git-common-dir"].map(Into::into).into(),
        only: None,
        env: Vec::new(),
        dir: project.to_owned(),
        timeout: Duration::from_secs(60),
    })
    .with_context(|| format!("{}: проект узнаётся по папке git", project.display()))?;
    Ok(Path::new(common.trim_end_matches('\n')).join(PROJECT))
}

/// Ставит файл на место уже готовым: рядом его может заводить другой процесс, а сбой не оставит
/// половины. `false` — файл уже есть, и он не тронут.
fn whole(path: &Path, make: impl FnOnce(&Path) -> Result<()>) -> Result<bool> {
    let new = beside(path)?;
    let placed = make(&new).and_then(|()| match fs::hard_link(&new, path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(false),
        Err(e) => Err(e.into()),
    });
    let _ = fs::remove_file(&new);
    placed.with_context(|| format!("не создать {}", path.display()))
}

/// Имя для ещё не готового файла рядом с `path`.
fn beside(path: &Path) -> Result<PathBuf> {
    let mut new = path.as_os_str().to_owned();
    new.push(format!(".new-{}", &random()?[..8]));
    Ok(PathBuf::from(new))
}

/// 32 случайных знака.
fn random() -> Result<String> {
    let mut bytes = [0_u8; 16];
    File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut bytes)).context("нет случайных чисел")?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
