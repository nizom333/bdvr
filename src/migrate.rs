//! Перенос задач из beads в своё хранилище (`bdvr task import`) со сверкой каждой задачи. Beads только
//! читается.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use jiff::Timestamp;
use serde_json::Value;

use crate::store::{HISTORY, PREFIX, Record, Store};
use crate::{bd, words};

/// Что перенесено, или было бы перенесено.
#[derive(Debug, Default)]
pub struct Moved {
    pub tasks: usize,
    pub labels: usize,
    pub links: usize,
    pub comments: usize,
    /// Поля без своего места в хранилище: сохранены как есть.
    pub kept: Vec<String>,
    /// Где лежит хранилище; `None` — проверка без записи.
    pub path: Option<PathBuf>,
}

/// Одно чтение beads.
struct Source {
    records: Vec<Record>,
    /// Что не сошлось внутри самого beads: `ID: поле`.
    odd: Vec<String>,
}

pub fn run(root: &Path, project: &Path, force: bool, dry_run: bool) -> Result<Moved> {
    // До чтения beads: отказ не должен стоить минуты. Решает всё равно проверка при самой замене.
    if !dry_run && !force && Store::changed(root, project)? {
        let path = Store::place(root, project)?.context("номер проекта пропал")?;
        bail!(words::import_changed(&path));
    }
    let prefix = bd::prefix(project)?;
    let first = read(project)?;
    let check = |stored: &[Record]| {
        let again = read(project)?;
        let mut wrong = again.odd;
        wrong.extend(differences(&again.records, stored));
        ensure!(wrong.is_empty(), words::import_differs(&wrong));
        Ok(())
    };
    let mut moved = count(&first.records);
    if dry_run {
        Store::rehearse(&prefix, &first.records, check)?;
    } else {
        moved.path = Some(Store::import(root, project, &prefix, &first.records, force, check)?);
    }
    Ok(moved)
}

/// Читает обратно файл `bdvr task export` и сверяет каждую задачу с ним.
pub fn load(root: &Path, project: &Path, file: &Path, force: bool, dry_run: bool) -> Result<Moved> {
    let text = fs::read_to_string(file).with_context(|| format!("не прочитать {}", file.display()))?;
    let mut records = Vec::new();
    let mut prefix = None;
    for (n, line) in text.lines().enumerate().filter(|(_, line)| !line.trim().is_empty()) {
        let mut record: Record =
            serde_json::from_str(line).with_context(|| format!("{}, строка {}", file.display(), n + 1))?;
        if let Some(Value::String(named)) = record.remove(PREFIX) {
            prefix = Some(named);
        }
        records.push(record);
    }
    // Пустой файл с `--force` стёр бы все задачи.
    ensure!(!records.is_empty(), words::import_empty(file));
    let prefix = match prefix {
        Some(prefix) => prefix,
        None => Store::open(root, project, "bdvr").and_then(|s| s.id_prefix()).context(words::IMPORT_NO_PREFIX)?,
    };
    let check = |stored: &[Record]| {
        let wrong = differences(&records, stored);
        ensure!(wrong.is_empty(), words::import_differs(&wrong));
        Ok(())
    };
    let mut moved = count(&records);
    if dry_run {
        Store::rehearse(&prefix, &records, check)?;
    } else {
        moved.path = Some(Store::import(root, project, &prefix, &records, force, check)?);
    }
    Ok(moved)
}

fn read(project: &Path) -> Result<Source> {
    let mut records = Vec::new();
    for (n, line) in bd::export(project)?.lines().enumerate().filter(|(_, line)| !line.trim().is_empty()) {
        let record: Record = serde_json::from_str(line).with_context(|| format!("bd export, строка {}", n + 1))?;
        ensure!(record.get("id").is_some_and(Value::is_string), "bd export, строка {}: задача без id", n + 1);
        records.push(record);
    }
    let mut comments: HashMap<String, Vec<Value>> = HashMap::new();
    for mut row in bd::select(project, "select * from comments order by created_at, id")? {
        let Some(Value::String(issue)) = row.remove("issue_id") else {
            bail!("bd sql: комментарий без issue_id")
        };
        // Номер строки в базе beads: здесь комментарии нумеруются заново.
        row.remove("id");
        comments.entry(issue).or_default().push(row.into());
    }
    let mut odd = Vec::new();
    for record in &mut records {
        let id = text(record, "id").to_owned();
        let said = comments.remove(&id).unwrap_or_default();
        let counted = record.get("comment_count").and_then(Value::as_u64);
        if counted.is_some_and(|n| n != said.len() as u64) {
            odd.push(format!("{id}: comments (в выгрузке {}, в базе {})", counted.unwrap_or_default(), said.len()));
        }
        record.insert("comments".into(), said.into());
    }
    odd.extend(comments.keys().map(|id| format!("{id}: comments (такой задачи нет в выгрузке)")));
    let exported: BTreeSet<&str> = records.iter().map(|x| text(x, "id")).collect();
    for row in bd::select(project, "select id from issues")? {
        let id = text(&row, "id");
        if !exported.contains(id) {
            odd.push(format!("{id}: нет в выгрузке bd export"));
        }
    }
    records.sort_by_cached_key(|x| (time(text(x, "created_at")), text(x, "id").to_owned()));
    Ok(Source { records, odd })
}

fn text<'a>(x: &'a Record, field: &str) -> &'a str {
    x.get(field).and_then(Value::as_str).unwrap_or_default()
}

/// Одно и то же время beads и хранилище пишут по-разному.
fn time(text: &str) -> String {
    text.parse::<Timestamp>()
        .ok()
        .and_then(|at| Timestamp::from_millisecond(at.as_millisecond()).ok())
        .map_or_else(|| text.to_owned(), |at| at.to_string())
}

/// Приводит задачу к виду, в котором обе стороны можно сравнить: пустое и отсутствующее — одно и то же,
/// порядок меток и связей не важен.
fn canon(record: &Record) -> Record {
    let mut x = record.clone();
    // Счётчики bd выводит из связей и комментариев, а те сверяются сами.
    for derived in ["dependency_count", "dependent_count", "comment_count"] {
        x.remove(derived);
    }
    for field in ["created_at", "closed_at"] {
        if let Some(Value::String(at)) = x.get_mut(field) {
            *at = time(at);
        }
    }
    for comment in x.get_mut("comments").and_then(Value::as_array_mut).into_iter().flatten() {
        if let Some(comment) = comment.as_object_mut() {
            if let Some(Value::String(at)) = comment.get_mut("created_at") {
                *at = time(at);
            }
            comment.entry("author").or_insert_with(|| "".into());
            comment.entry("text").or_insert_with(|| "".into());
        }
    }
    for field in ["labels", "dependencies"] {
        if let Some(Value::Array(all)) = x.get_mut(field) {
            all.sort_by_cached_key(Value::to_string);
        }
    }
    for field in ["title", "description", "design", "acceptance_criteria", "notes", "status", "issue_type"]
        .into_iter()
        .chain(["closed_at", "labels", "dependencies", "comments"])
    {
        let empty = x.get(field).is_some_and(|v| match v {
            Value::Null => true,
            Value::String(s) => s.is_empty(),
            Value::Array(all) => all.is_empty(),
            _ => false,
        });
        if empty {
            x.remove(field);
        }
    }
    if x.get("priority").is_none_or(Value::is_null) {
        x.insert("priority".into(), 0.into());
    }
    x
}

/// Расхождения по задачам и полям: `ID: поле`.
fn differences(source: &[Record], stored: &[Record]) -> Vec<String> {
    let by_id = |all: &[Record]| all.iter().map(|x| (text(x, "id").to_owned(), canon(x))).collect::<BTreeMap<_, _>>();
    let (source, mut stored) = (by_id(source), by_id(stored));
    let mut wrong = Vec::new();
    for (id, was) in source {
        let Some(now) = stored.remove(&id) else {
            wrong.push(format!("{id}: нет в хранилище"));
            continue;
        };
        let fields: BTreeSet<&String> = was.keys().chain(now.keys()).collect();
        wrong.extend(fields.into_iter().filter(|f| was.get(*f) != now.get(*f)).map(|f| format!("{id}: {f}")));
    }
    wrong.extend(stored.keys().map(|id| format!("{id}: нет в beads")));
    wrong
}

fn count(records: &[Record]) -> Moved {
    const COLUMNS: [&str; 13] = [
        "id",
        "title",
        "description",
        "design",
        "acceptance_criteria",
        "notes",
        "status",
        "priority",
        "issue_type",
        "created_at",
        "closed_at",
        "labels",
        "comments",
    ];
    let mut moved = Moved { tasks: records.len(), ..Moved::default() };
    let mut kept = BTreeSet::new();
    for record in records {
        let many = |field: &str| record.get(field).and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
        moved.labels += many("labels").len();
        moved.links += many("dependencies").len();
        moved.comments += many("comments").len();
        let derived = ["dependencies", "dependency_count", "dependent_count", "comment_count", HISTORY];
        let unknown = record.keys().filter(|k| !COLUMNS.contains(&k.as_str()) && !derived.contains(&k.as_str()));
        kept.extend(unknown.cloned());
        for (field, columns) in
            [("dependencies", ["issue_id", "depends_on_id", "type"]), ("comments", ["author", "text", "created_at"])]
        {
            for x in many(field).iter().filter_map(Value::as_object) {
                let unknown = x.keys().filter(|k| !columns.contains(&k.as_str()));
                kept.extend(unknown.map(|k| format!("{field}.{k}")));
            }
        }
    }
    moved.kept = kept.into_iter().collect();
    moved
}
