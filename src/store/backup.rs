//! Копии хранилища на этом же компьютере, в `backups` рядом с `tasks.db`: дневные и месячные, перед
//! восстановлением и перед сменой версии таблиц. Здесь же проверенное восстановление.

use std::fs::{self, File, Permissions};
use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use anyhow::{Context, Error, Result, ensure};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use rusqlite::config::DbConfig;
use rusqlite::{Connection, ErrorCode, OpenFlags, TransactionBehavior};

use super::{STEPS, Store, VERSION, WAIT, beside, plain, whole};
use crate::settings::{self, Layer};
use crate::words;

/// Настройки: сколько дневных и месячных копий хранить.
pub const KEEP_DAYS: &str = "tasks.backup_days";
pub const KEEP_MONTHS: &str = "tasks.backup_months";
pub const DAYS: u32 = 14;
pub const MONTHS: u32 = 6;
/// Сколько дней лежат копии `before-`, `upgrade-` и `broken-`.
const ASIDE_DAYS: i64 = 90;

const FOLDER: &str = "backups";
/// Причина последней неудавшейся копии; удачная его убирает.
const FAILED: &str = "backup-failed";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keep {
    pub days: u32,
    pub months: u32,
}

impl Default for Keep {
    fn default() -> Self {
        Self { days: DAYS, months: MONTHS }
    }
}

impl Keep {
    pub fn of(layers: &[Layer]) -> Self {
        let number = |key, default| {
            let value = settings::find(key).ok().and_then(|entry| settings::resolve(entry, layers).0.int());
            value.unwrap_or(default)
        };
        Self { days: number(KEEP_DAYS, DAYS), months: number(KEEP_MONTHS, MONTHS) }
    }
}

/// Одна копия в списке.
#[derive(Debug, Clone)]
pub struct Backup {
    /// Имя без `.db`: по нему и восстанавливают.
    pub name: String,
    pub made: Timestamp,
    pub size: u64,
    /// `None` — файл не читается.
    pub tasks: Option<u64>,
}

/// Что сделало восстановление.
#[derive(Debug)]
pub struct Restored {
    pub tasks: u64,
    /// Под каким именем среди копий лежит прежняя база; `None` — её не было.
    pub previous: Option<String>,
}

impl Store {
    /// Все копии проекта, новые первыми. Само хранилище не открывает: список нужен и когда оно пропало.
    pub fn backups(root: &Path, project: &Path) -> Result<Vec<Backup>> {
        let path = Self::place(root, project)?.with_context(|| words::no_store(project))?;
        let dir = folder(&path);
        let mut all = Vec::new();
        for name in names(&dir)? {
            let file = dir.join(format!("{name}.db"));
            let meta = fs::metadata(&file).with_context(|| file.display().to_string())?;
            let made = Timestamp::try_from(meta.modified()?)?;
            all.push(Backup { name, made, size: meta.len(), tasks: count(&file).ok() });
        }
        all.sort_by(|a, b| (b.made, &b.name).cmp(&(a.made, &a.name)));
        Ok(all)
    }

    /// Почему не удалась последняя копия; `None` — удалась или ещё не делалась.
    pub fn backup_trouble(root: &Path, project: &Path) -> Option<String> {
        let path = Self::place(root, project).ok()??;
        fs::read_to_string(path.with_file_name(FAILED)).ok()
    }

    /// Возвращает базу из копии `name`. Прежнюю сохраняет среди копий, в том числе повреждённую.
    pub fn restore(root: &Path, project: &Path, name: &str, who: &str) -> Result<Restored> {
        let path = Self::place(root, project)?.with_context(|| words::no_store(project))?;
        let name = name.strip_suffix(".db").unwrap_or(name);
        let copy = folder(&path).join(format!("{name}.db"));
        ensure!(!name.contains('/') && copy.is_file(), words::backup_missing(name));
        // Проверяется и ставится отдельный файл: саму копию восстановление не меняет.
        let new = beside(&path)?;
        let done = (|| {
            fs::copy(&copy, &new).with_context(|| format!("не скопировать {}", copy.display()))?;
            let tasks = checked(&new).with_context(|| words::backup_bad(name))?;
            let previous = if sound(&path)? {
                Some(Self::at(&path, who)?.replace(&new, true)?)
            } else {
                let aside = set_aside(&path)?;
                fs::hard_link(&new, &path).with_context(|| format!("не создать {}", path.display()))?;
                aside
            };
            Ok(Restored { tasks, previous })
        })();
        for tail in ["", "-wal", "-shm"] {
            let _ = fs::remove_file(suffixed(&new, tail));
        }
        done
    }

    /// Копия перед первым изменением дня. Неудача работу не останавливает: о ней говорят экран и `status`.
    pub(super) fn daily(&self) {
        let mark = self.path.with_file_name(FAILED);
        let _ = match self.day_copy() {
            Ok(()) => fs::remove_file(mark),
            Err(why) => fs::write(mark, format!("{why:#}")),
        };
    }

    fn day_copy(&self) -> Result<()> {
        let today = now().date();
        let dir = folder(&self.path);
        let day = dir.join(format!("day-{today}.db"));
        let month = dir.join(format!("month-{:04}-{:02}.db", today.year(), today.month()));
        if day.is_file() && month.is_file() {
            return Ok(());
        }
        made(&dir)?;
        // `false` — копию только что положил другой процесс.
        copy_to(&self.db, &day)?;
        match fs::hard_link(&day, &month) {
            Err(e) if e.kind() != ErrorKind::AlreadyExists => return Err(e).context("месячная копия"),
            _ => {}
        }
        prune(&dir, "day-", self.keep.days)?;
        prune(&dir, "month-", self.keep.months)?;
        expire(&dir)
    }

    /// Копия того, что сейчас в базе, перед заменой. Зовётся внутри пишущей транзакции: второе соединение
    /// читает последнее записанное, а новые записи ждут, и ни одна не пропадёт между копией и заменой.
    pub(super) fn keep_current(&self) -> Result<String> {
        let db = Connection::open_with_flags(&self.path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        db.busy_timeout(WAIT)?;
        keep(&db, &folder(&self.path), &format!("before-{}", stamp()))
    }

    /// Доводит таблицы файла до новой версии: `steps[n]` — SQL перехода с версии `n + 1`. Сначала всегда
    /// копия; без неё файл не меняется.
    pub fn upgrade(file: &Path, steps: &[&str]) -> Result<()> {
        if steps.is_empty() {
            return Ok(());
        }
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let db = Connection::open_with_flags(file, flags)?;
        db.busy_timeout(WAIT)?;
        db.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
        let found = version(&db)?;
        if found < 1 || found > steps.len() as i64 {
            return Ok(());
        }
        keep(&db, &folder(file), &format!("upgrade-{}-v{found}", stamp()))?;
        step(&db, steps)
    }
}

/// Версию читает уже под замком записи: переход мог сделать другой процесс.
fn step(db: &Connection, steps: &[&str]) -> Result<()> {
    let tx = rusqlite::Transaction::new_unchecked(db, TransactionBehavior::Immediate)?;
    let found = usize::try_from(version(&tx)?)?;
    for sql in steps.iter().skip(found.saturating_sub(1)) {
        tx.execute_batch(sql)?;
    }
    tx.pragma_update(None, "user_version", i64::try_from(found.max(steps.len() + 1))?)?;
    Ok(tx.commit()?)
}

fn version(db: &Connection) -> rusqlite::Result<i64> {
    db.pragma_query_value(None, "user_version", |r| r.get(0))
}

/// Целая ли копия; старую доводит до нынешней версии. Отдаёт число задач.
fn checked(file: &Path) -> Result<u64> {
    let db = Connection::open(file)?;
    let found = version(&db)?;
    ensure!(found >= 1, "таблиц bdvr в ней нет");
    ensure!(found <= VERSION, words::store_version(found, VERSION));
    if found < VERSION {
        step(&db, STEPS)?;
    }
    let health: String = db.query_row("PRAGMA integrity_check(1)", [], |r| r.get(0))?;
    ensure!(health == "ok", health);
    let tasks = tasks_in(&db)?;
    db.close().map_err(|(_, e)| e)?;
    Ok(tasks)
}

/// Можно ли заменить содержимое на месте. `false` — файла нет или он повреждён; занятый и непонятный
/// отказ — ошибка: такой файл в сторону не убирают.
fn sound(path: &Path) -> Result<bool> {
    if !path.exists() {
        return Ok(false);
    }
    let look = || -> Result<bool> {
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        db.busy_timeout(WAIT)?;
        db.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
        if version(&db)? == 0 {
            return Ok(false);
        }
        Ok(db.query_row("PRAGMA quick_check(1)", [], |r| r.get::<_, String>(0))? == "ok")
    };
    look().or_else(|e| match e.downcast_ref::<rusqlite::Error>().and_then(rusqlite::Error::sqlite_error_code) {
        Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase) => Ok(false),
        _ => Err(plain(path, e)),
    })
}

/// Убирает повреждённый файл и его журнал WAL к копиям, не теряя их: чужой журнал рядом с новым файлом
/// испортил бы и его. Отдаёт имя, под которым файл теперь лежит.
pub(super) fn set_aside(path: &Path) -> Result<Option<String>> {
    let dir = folder(path);
    let name = format!("broken-{}", stamp());
    let mut moved = None;
    for tail in ["", "-wal", "-shm"] {
        let from = suffixed(path, tail);
        if from.exists() {
            made(&dir)?;
            let to = dir.join(format!("{name}.db{tail}"));
            fs::rename(&from, to).with_context(|| format!("не убрать {}", from.display()))?;
            if tail.is_empty() {
                moved = Some(name.clone());
            }
        }
    }
    Ok(moved)
}

fn suffixed(path: &Path, tail: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(tail);
    PathBuf::from(name)
}

fn folder(path: &Path) -> PathBuf {
    path.with_file_name(FOLDER)
}

fn made(dir: &Path) -> Result<()> {
    let made = fs::create_dir_all(dir).and_then(|()| fs::set_permissions(dir, Permissions::from_mode(0o700)));
    made.with_context(|| format!("не создать {}", dir.display()))
}

/// День копии — по часам человека.
fn now() -> jiff::civil::DateTime {
    TimeZone::system().to_datetime(Timestamp::now())
}

fn stamp() -> String {
    now().strftime("%Y-%m-%d-%H%M%S-%3f").to_string()
}

/// Целая база одним снимком: пишущих не останавливает.
fn copy_to(db: &Connection, target: &Path) -> Result<bool> {
    whole(target, |new| {
        db.execute("VACUUM INTO ?1", [new.to_str().context("путь копии — не UTF-8")?])?;
        // VACUUM INTO сам не сбрасывает файл на диск: https://sqlite.org/lang_vacuum.html
        Ok(File::open(new)?.sync_all()?)
    })
}

/// Копия под новым именем: занятое имя — отказ, иначе прежняя база осталась бы без копии.
fn keep(db: &Connection, dir: &Path, name: &str) -> Result<String> {
    made(dir)?;
    ensure!(copy_to(db, &dir.join(format!("{name}.db")))?, "копия {name} уже есть");
    Ok(name.to_owned())
}

/// Имена копий без `.db`; недописанные не в счёт.
fn names(dir: &Path) -> Result<Vec<String>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(Error::new(e).context(format!("не прочитать {}", dir.display()))),
    };
    let mut all = Vec::new();
    for entry in entries {
        if let Some(name) = entry?.file_name().to_str().and_then(|n| n.strip_suffix(".db")) {
            all.push(name.to_owned());
        }
    }
    Ok(all)
}

/// Оставляет `keep` самых новых копий с этим началом имени: дата в имени и есть их порядок.
fn prune(dir: &Path, start: &str, keep: u32) -> Result<()> {
    let mut all: Vec<String> = names(dir)?.into_iter().filter(|n| n.starts_with(start)).collect();
    all.sort_by(|a, b| b.cmp(a));
    all.into_iter().skip(keep as usize).try_for_each(|name| remove(dir, &name))
}

/// Убирает отложенные копии старше `ASIDE_DAYS` по дате в имени; самая новая каждого вида остаётся.
fn expire(dir: &Path) -> Result<()> {
    let oldest = now().date().saturating_sub(jiff::Span::new().days(ASIDE_DAYS));
    let mut all = names(dir)?;
    all.sort_by(|a, b| b.cmp(a));
    for start in ["before-", "upgrade-", "broken-"] {
        for name in all.iter().filter(|n| n.starts_with(start)).skip(1) {
            let day = name.get(start.len()..start.len() + 10).and_then(|d| d.parse::<jiff::civil::Date>().ok());
            if day.is_some_and(|day| day < oldest) {
                remove(dir, name)?;
            }
        }
    }
    Ok(())
}

/// Копию вместе с журналом WAL, если он есть.
fn remove(dir: &Path, name: &str) -> Result<()> {
    for tail in ["", "-wal", "-shm"] {
        // Ту же копию может убирать другой процесс.
        match fs::remove_file(dir.join(format!("{name}.db{tail}"))) {
            Err(e) if e.kind() != ErrorKind::NotFound => {
                return Err(e).with_context(|| format!("не убрать копию {name}"));
            }
            _ => {}
        }
    }
    Ok(())
}

fn count(file: &Path) -> Result<u64> {
    // Как у доски: без `immutable` чтение файла в режиме WAL завело бы рядом `-wal` и `-shm`.
    let name = file.display().to_string().replace('%', "%25").replace('?', "%3f").replace('#', "%23");
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI;
    let db = Connection::open_with_flags(format!("file:{name}?mode=ro&immutable=1"), flags)?;
    tasks_in(&db)
}

fn tasks_in(db: &Connection) -> Result<u64> {
    let n: i64 = db.query_row("SELECT count(*) FROM issue", [], |r| r.get(0))?;
    Ok(u64::try_from(n)?)
}
