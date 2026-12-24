//! Задачи целиком, в том виде, в каком их отдаёт `bd export`, плюс поле `comments`: так они входят в
//! хранилище при переносе и так же читаются обратно для сверки. Поле без своего столбца лежит в `extra`.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufWriter, ErrorKind, Write as _};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use jiff::Timestamp;
use rusqlite::{Connection, Transaction, TransactionBehavior, params};
use serde_json::{Map, Value};

use super::backup::set_aside;
use super::{Store, beside, good_prefix, known, plain, tables};
use crate::board::at;
use crate::words;

pub type Record = Map<String, Value>;

/// Поле выгрузки с журналом изменений; у beads такого нет.
pub const HISTORY: &str = "bdvr_log";
/// Поле выгрузки с началом ID: по нему файл читается и в пустое место.
pub const PREFIX: &str = "bdvr_prefix";

impl Store {
    /// Есть ли у проекта хранилище с изменениями после заведения или переноса.
    pub fn changed(root: &Path, project: &Path) -> Result<bool> {
        match Self::place(root, project)? {
            Some(path) if path.exists() => Self::at(&path, "bdvr")?.read(logged),
            _ => Ok(false),
        }
    }

    /// Переносит задачи: собирает их в новом файле, отдаёт прочитанное из него в `check` и только потом
    /// ставит на место целиком. Отказ на любом шаге оставляет прежнее как было. Хранилище с изменениями
    /// заменяется только с `force`.
    pub fn import(
        root: &Path,
        project: &Path,
        prefix: &str,
        records: &[Record],
        force: bool,
        check: impl FnOnce(&[Record]) -> Result<()>,
    ) -> Result<PathBuf> {
        good_prefix(prefix)?;
        let path = Self::ready(root, project)?;
        let new = beside(&path)?;
        let done = (|| {
            let mut db = Connection::open(&new)?;
            db.pragma_update(None, "fullfsync", true)?;
            fill(&mut db, prefix, records)?;
            check(&stored(&db)?)?;
            db.close().map_err(|(_, e)| e)?;
            // Журнал WAL, переживший пропавший файл, испортил бы новый.
            if !path.exists() {
                set_aside(&path)?;
            }
            match fs::hard_link(&new, &path) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                    Self::at(&path, "bdvr")?.replace(&new, force).map(drop)
                }
                Err(e) => Err(e).with_context(|| format!("не создать {}", path.display())),
            }
        })();
        let _ = fs::remove_file(&new);
        done.map(|()| path)
    }

    /// То же без записи на диск: собирает в памяти и отдаёт в `check`.
    pub fn rehearse(prefix: &str, records: &[Record], check: impl FnOnce(&[Record]) -> Result<()>) -> Result<()> {
        good_prefix(prefix)?;
        let mut db = Connection::open_in_memory()?;
        fill(&mut db, prefix, records)?;
        check(&stored(&db)?)
    }

    /// Все задачи в файл: по строке JSON на задачу, с комментариями, связями и журналом. Отдаёт их число.
    pub fn export(&self, file: &Path) -> Result<usize> {
        let records = self.read(|tx| {
            let prefix: String = tx.query_row("SELECT value FROM setting WHERE key = 'prefix'", [], |r| r.get(0))?;
            let mut all = stored(tx)?;
            all.iter_mut().for_each(|x| drop(x.insert(PREFIX.into(), prefix.clone().into())));
            Ok(all)
        })?;
        let new = beside(file)?;
        let written = (|| {
            let mut out = BufWriter::new(File::create_new(&new)?);
            for record in &records {
                writeln!(out, "{}", serde_json::to_string(record)?)?;
            }
            out.into_inner()?.sync_all()?;
            Ok::<_, anyhow::Error>(fs::rename(&new, file)?)
        })();
        let _ = fs::remove_file(&new);
        written.with_context(|| format!("не записать {}", file.display()))?;
        Ok(records.len())
    }

    /// Начало ID задач.
    pub fn id_prefix(&self) -> Result<String> {
        self.read(|tx| Ok(tx.query_row("SELECT value FROM setting WHERE key = 'prefix'", [], |r| r.get(0))?))
    }

    /// Не переименование поверх: у старого файла есть журнал WAL и, может быть, читатели. Одна транзакция
    /// меняет содержимое целиком, и чужая запись не проскочит между проверкой и заменой.
    pub(super) fn replace(&self, new: &Path, force: bool) -> Result<String> {
        let new = new.to_str().context("путь хранилища — не UTF-8")?;
        let run = || {
            self.db.execute("ATTACH DATABASE ?1 AS new", [new])?;
            let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
            known(&self.path, &tx)?;
            ensure!(force || !logged(&tx)?, words::import_changed(&self.path));
            let previous = self.keep_current()?;
            for table in ["comment", "link", "label", "log", "issue", "setting"] {
                tx.execute(&format!("DELETE FROM main.{table}"), [])?;
            }
            for table in ["setting", "issue", "label", "link", "comment", "log"] {
                tx.execute(&format!("INSERT INTO main.{table} SELECT * FROM new.{table}"), [])?;
            }
            tx.commit()?;
            self.db.execute("DETACH DATABASE new", [])?;
            Ok(previous)
        };
        run().map_err(|e| plain(&self.path, e))
    }
}

fn logged(tx: &Transaction) -> Result<bool> {
    Ok(tx.query_row("SELECT EXISTS (SELECT 1 FROM log)", [], |r| r.get(0))?)
}

fn fill(db: &mut Connection, prefix: &str, records: &[Record]) -> Result<()> {
    tables(db, prefix)?;
    let tx = db.transaction()?;
    for record in records {
        let id = record.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
        ensure!(!id.is_empty(), "у задачи нет ID");
        insert(&tx, &id, record.clone()).with_context(|| format!("задача {id}"))?;
    }
    Ok(tx.commit()?)
}

/// Порядок строк — порядок заведения: его же держит `Store::list`.
fn insert(tx: &Transaction, id: &str, mut x: Record) -> Result<()> {
    x.remove("id");
    let title = text(&mut x, "title")?;
    let description = text(&mut x, "description")?;
    let design = text(&mut x, "design")?;
    let acceptance = text(&mut x, "acceptance_criteria")?;
    let notes = text(&mut x, "notes")?;
    let status = text(&mut x, "status")?;
    let kind = text(&mut x, "issue_type")?;
    let priority = match x.remove("priority") {
        None | Some(Value::Null) => 0,
        Some(value) => value.as_i64().context("поле priority: не число")?,
    };
    let created = time(&mut x, "created_at")?.context("поле created_at: пусто")?;
    let closed = time(&mut x, "closed_at")?;
    let [labels, dependencies, comments, history] =
        ["labels", "dependencies", "comments", HISTORY].map(|field| list(&mut x, field));
    let extra = Value::Object(x).to_string();
    let row =
        params![id, title, description, design, acceptance, notes, status, priority, kind, created, closed, extra];
    tx.execute(
        "INSERT INTO issue (id, title, description, design, acceptance, notes, status, priority, type, created,
                            closed, extra) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        row,
    )
    .context("поле id")?;
    for name in labels? {
        let name = name.as_str().context("поле labels: не строка")?;
        tx.execute("INSERT INTO label VALUES (?1, ?2)", [id, name]).context("поле labels")?;
    }
    for dep in dependencies? {
        let Value::Object(mut dep) = dep else { bail!("поле dependencies: не объект") };
        // ID самой задачи хранит столбец; чужой здесь найдёт сверка.
        dep.remove("issue_id");
        let target = text(&mut dep, "depends_on_id")?;
        let kind = text(&mut dep, "type")?;
        let row = params![id, target, kind, Value::Object(dep).to_string()];
        tx.execute("INSERT INTO link (issue, target, kind, extra) VALUES (?1, ?2, ?3, ?4)", row)
            .with_context(|| format!("поле dependencies: {kind} {target}"))?;
    }
    for comment in comments? {
        let Value::Object(mut comment) = comment else { bail!("поле comments: не объект") };
        let who = text(&mut comment, "author")?;
        let said = text(&mut comment, "text")?;
        let at = time(&mut comment, "created_at")?.context("поле comments: нет времени")?;
        let row = params![id, at, who, said, Value::Object(comment).to_string()];
        tx.execute("INSERT INTO comment (issue, at, who, text, extra) VALUES (?1, ?2, ?3, ?4, ?5)", row)?;
    }
    for change in history? {
        let Value::Object(mut change) = change else { bail!("поле {HISTORY}: не объект") };
        let at = time(&mut change, "at")?.with_context(|| format!("поле {HISTORY}: нет времени"))?;
        let who = text(&mut change, "who")?;
        let field = text(&mut change, "field")?;
        let [was, now] = ["was", "now"].map(|key| change.remove(key).and_then(|v| v.as_str().map(str::to_owned)));
        let row = params![id, at, who, field, was, now];
        tx.execute("INSERT INTO log (issue, at, who, field, was, now) VALUES (?1, ?2, ?3, ?4, ?5, ?6)", row)?;
    }
    Ok(())
}

fn text(x: &mut Record, field: &str) -> Result<String> {
    match x.remove(field) {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::String(text)) => Ok(text),
        Some(_) => bail!("поле {field}: не строка"),
    }
}

fn list(x: &mut Record, field: &str) -> Result<Vec<Value>> {
    match x.remove(field) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(all)) => Ok(all),
        Some(_) => bail!("поле {field}: не список"),
    }
}

/// Время в миллисекундах.
fn time(x: &mut Record, field: &str) -> Result<Option<i64>> {
    let text = text(x, field)?;
    if text.is_empty() {
        return Ok(None);
    }
    let at: Timestamp = text.parse().with_context(|| format!("поле {field}: «{text}» — не время"))?;
    Ok(Some(at.as_millisecond()))
}

/// Всё, что лежит в хранилище, в порядке заведения задач.
fn stored(db: &Connection) -> Result<Vec<Record>> {
    let mut all = Vec::new();
    let mut index = HashMap::new();
    let mut issues = db.prepare(
        "SELECT id, title, description, design, acceptance, notes, status, priority, type, created, closed, extra
         FROM issue ORDER BY n",
    )?;
    let mut rows = issues.query([])?;
    while let Some(r) = rows.next()? {
        let mut x = object(r.get(11)?)?;
        let fields =
            ["id", "title", "description", "design", "acceptance_criteria", "notes", "status"].into_iter().enumerate();
        for (n, field) in fields {
            x.insert(field.into(), r.get::<_, String>(n)?.into());
        }
        x.insert("priority".into(), r.get::<_, i64>(7)?.into());
        x.insert("issue_type".into(), r.get::<_, String>(8)?.into());
        x.insert("created_at".into(), at(r, 9)?.to_string().into());
        if r.get::<_, Option<i64>>(10)?.is_some() {
            x.insert("closed_at".into(), at(r, 10)?.to_string().into());
        }
        index.insert(r.get::<_, String>(0)?, all.len());
        all.push(x);
    }
    let mut add = |issue: String, field: &str, value: Value| {
        let x: &mut Record = &mut all[index[&issue]];
        if let Value::Array(many) = x.entry(field).or_insert_with(|| Value::Array(Vec::new())) {
            many.push(value);
        }
    };
    let mut labels = db.prepare("SELECT issue, name FROM label ORDER BY issue, name")?;
    let mut rows = labels.query([])?;
    while let Some(r) = rows.next()? {
        add(r.get(0)?, "labels", r.get::<_, String>(1)?.into());
    }
    let mut links = db.prepare("SELECT issue, target, kind, extra FROM link ORDER BY n")?;
    let mut rows = links.query([])?;
    while let Some(r) = rows.next()? {
        let mut x = object(r.get(3)?)?;
        x.insert("issue_id".into(), r.get::<_, String>(0)?.into());
        x.insert("depends_on_id".into(), r.get::<_, String>(1)?.into());
        x.insert("type".into(), r.get::<_, String>(2)?.into());
        add(r.get(0)?, "dependencies", x.into());
    }
    let mut comments = db.prepare("SELECT issue, at, who, text, extra FROM comment ORDER BY n")?;
    let mut rows = comments.query([])?;
    while let Some(r) = rows.next()? {
        let mut x = object(r.get(4)?)?;
        x.insert("created_at".into(), at(r, 1)?.to_string().into());
        x.insert("author".into(), r.get::<_, String>(2)?.into());
        x.insert("text".into(), r.get::<_, String>(3)?.into());
        add(r.get(0)?, "comments", x.into());
    }
    let mut log = db.prepare("SELECT issue, at, who, field, was, now FROM log ORDER BY n")?;
    let mut rows = log.query([])?;
    while let Some(r) = rows.next()? {
        let mut x = Record::new();
        x.insert("at".into(), at(r, 1)?.to_string().into());
        x.insert("who".into(), r.get::<_, String>(2)?.into());
        x.insert("field".into(), r.get::<_, String>(3)?.into());
        for (n, key) in [(4, "was"), (5, "now")] {
            if let Some(text) = r.get::<_, Option<String>>(n)? {
                x.insert(key.into(), text.into());
            }
        }
        add(r.get(0)?, HISTORY, x.into());
    }
    Ok(all)
}

fn object(extra: String) -> Result<Record> {
    serde_json::from_str(&extra).context("поле extra: не объект")
}
