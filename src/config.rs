//! Файлы настроек человека и проекта: где лежат, как читаются и пишутся. Что в них значит, решает
//! `settings`.

use std::collections::BTreeMap;
use std::fs::{self, DirBuilder, OpenOptions, Permissions};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, ensure};
use jiff::Timestamp;

use crate::pace::Limits;
use crate::settings::{self, Entry, Layer, Origin, Value};
use crate::{words, work};

/// `$XDG_CONFIG_HOME`, без переменной — `~/.config`.
fn base(home: &Path) -> PathBuf {
    // Относительный путь по правилу XDG не в счёт: файл уехал бы в текущую папку.
    let set = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    set.unwrap_or_else(|| home.join(".config"))
}

pub fn person(home: &Path) -> PathBuf {
    base(home).join("bdvr/config.json")
}

/// Файл прежней программы bdv; его только читают.
pub fn bdv(home: &Path) -> PathBuf {
    base(home).join("bdv/config.json")
}

/// Файл проекта. Из рабочей копии задачи — тот, что в основной папке: свой сессия не подсунет.
/// Ссылка и имя в другом регистре не годятся: сторож слияния сверяет только сам этот путь.
pub fn project(folder: &Path) -> Result<PathBuf> {
    let copy = folder.join(".git").is_file();
    let root = if copy { work::main_tree(folder) } else { folder.to_owned() };
    let path = root.join(settings::PROJECT);
    if let Ok(real) = fs::canonicalize(&path) {
        let plain = fs::canonicalize(&root).is_ok_and(|root| real == root.join(settings::PROJECT));
        ensure!(plain, words::not_plain(&path));
    }
    Ok(path)
}

/// Источники по старшинству и всё, что в них пропущено. Новый источник — ещё один `read`.
pub fn layers(home: &Path, folder: &Path) -> (Vec<Layer>, Vec<String>) {
    let mut skipped = Vec::new();
    let project = project(folder).map_err(|why| skipped.push(why.to_string())).ok();
    let project = project.and_then(|path| read(Origin::Project, &path, &mut skipped));
    let person = read(Origin::Person, &person(home), &mut skipped);
    ([project, person].into_iter().flatten().collect(), skipped)
}

fn read(origin: Origin, path: &Path, skipped: &mut Vec<String>) -> Option<Layer> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) => {
            if e.kind() != ErrorKind::NotFound {
                skipped.push(words::skipped(path, &e.to_string()));
            }
            return None;
        }
    };
    let (layer, why) = settings::layer(origin, &text);
    skipped.extend(why.iter().map(|why| words::skipped(path, why)));
    Some(layer)
}

/// Последние показания лимитов подписки по папкам аккаунтов: доска у каждого проекта своя, а лимит общий.
fn readings(home: &Path) -> BTreeMap<String, (Timestamp, Limits)> {
    let text = fs::read_to_string(person(home).with_file_name(READINGS)).unwrap_or_default();
    serde_json::from_str(&text).unwrap_or_default()
}

pub fn reading(home: &Path, account: &Path) -> Option<(Timestamp, Limits)> {
    readings(home).remove(&account.display().to_string())
}

pub fn remember_reading(home: &Path, account: &Path, at: Timestamp, limits: &Limits) -> Result<()> {
    let mut all = readings(home);
    all.insert(account.display().to_string(), (at, limits.clone()));
    write(&person(home).with_file_name(READINGS), &serde_json::to_string(&all)?, true)
}

const READINGS: &str = "limits.json";

/// Записывает настройку в файл или, без `value`, убирает; `false` — менять было нечего.
/// `private` — файл человека: он и папка только хозяину. Файл проекта лежит в git с обычными правами.
pub fn save(path: &Path, entry: &Entry, value: Option<Value>, private: bool) -> Result<bool> {
    let refused = |why: &str| anyhow!(words::not_saved(path, why));
    let was = match fs::read_to_string(path) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(e) => return Err(refused(&e.to_string())),
    };
    let Some(new) = settings::edit(was.as_deref(), entry, value).map_err(|why| refused(&why))? else {
        return Ok(false);
    };
    write(path, &new, private).with_context(|| format!("не записать {}", path.display()))?;
    Ok(true)
}

fn write(path: &Path, text: &str, private: bool) -> Result<()> {
    let dir = path.parent().context("нет папки настроек")?;
    let (folder, file) = if private { (0o700, 0o600) } else { (0o777, 0o666) };
    DirBuilder::new().recursive(true).mode(folder).create(dir)?;
    // Папку могла раньше создать доска, с обычными правами.
    if private {
        fs::set_permissions(dir, Permissions::from_mode(folder))?;
    }
    // Ссылка, например из dotfiles, остаётся ссылкой: переименование идёт поверх её цели.
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let part = target.with_extension(format!("{}.part", std::process::id()));
    let mut out = OpenOptions::new().write(true).create_new(true).mode(file).open(&part)?;
    let done = out.write_all(text.as_bytes()).and_then(|()| fs::rename(&part, &target));
    if done.is_err() {
        let _ = fs::remove_file(&part);
    }
    Ok(done?)
}
