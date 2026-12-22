//! Файл настроек человека: где лежит, как читается и пишется. Что в нём значит, решает `settings`.

use std::fs::{self, DirBuilder, OpenOptions, Permissions};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};

use crate::settings::{self, Entry, Layer, Origin, Value};
use crate::words;

/// `$XDG_CONFIG_HOME/bdvr/config.json`, без переменной — `~/.config/bdvr/config.json`.
pub fn person(home: &Path) -> PathBuf {
    // Относительный путь по правилу XDG не в счёт: файл уехал бы в текущую папку.
    let set = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    set.unwrap_or_else(|| home.join(".config")).join("bdvr/config.json")
}

/// Источники по старшинству и всё, что в них пропущено. Новый источник — ещё один `read`.
pub fn layers(home: &Path) -> (Vec<Layer>, Vec<String>) {
    let mut skipped = Vec::new();
    let layers = [read(Origin::Person, &person(home), &mut skipped)].into_iter().flatten().collect();
    (layers, skipped)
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

/// Записывает настройку в файл или, без `value`, убирает; `false` — менять было нечего.
/// Файл и папка — только хозяину: это права человека, а не проекта.
pub fn save(path: &Path, entry: &Entry, value: Option<Value>) -> Result<bool> {
    let refused = |why: &str| anyhow!(words::not_saved(path, why));
    let was = match fs::read_to_string(path) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(e) => return Err(refused(&e.to_string())),
    };
    let Some(new) = settings::edit(was.as_deref(), entry, value).map_err(|why| refused(&why))? else {
        return Ok(false);
    };
    write(path, &new).with_context(|| format!("не записать {}", path.display()))?;
    Ok(true)
}

fn write(path: &Path, text: &str) -> Result<()> {
    let dir = path.parent().context("нет папки настроек")?;
    DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    // Папку могла раньше создать доска, с обычными правами.
    fs::set_permissions(dir, Permissions::from_mode(0o700))?;
    // Ссылка, например из dotfiles, остаётся ссылкой: переименование идёт поверх её цели.
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let part = target.with_extension(format!("{}.part", std::process::id()));
    let mut out = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&part)?;
    let done = out.write_all(text.as_bytes()).and_then(|()| fs::rename(&part, &target));
    if done.is_err() {
        let _ = fs::remove_file(&part);
    }
    Ok(done?)
}
