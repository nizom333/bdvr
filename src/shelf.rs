//! Переписка законченной сессии уходит из `projects` аккаунта в папку доски: Claude Desktop показывает
//! в боковом списке всё, что там лежит.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

/// `full` — полный id сессии, начинающийся с `session`, или сам он.
pub(crate) fn names(session: &str, full: &str) -> bool {
    full.strip_prefix(session).is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
}

/// Всё, что лежит в папках `projects` аккаунта `account`.
pub fn entries(account: &Path) -> Vec<PathBuf> {
    let projects = fs::read_dir(account.join("projects")).into_iter().flatten().flatten();
    projects.filter_map(|p| fs::read_dir(p.path()).ok()).flatten().flatten().map(|e| e.path()).collect()
}

/// Переписка сессии `session` среди `entries`: `<id>.jsonl` и папка `<id>/`, по папкам `projects`.
pub fn of<'a>(entries: &'a [PathBuf], session: &str) -> Vec<&'a PathBuf> {
    let own = |path: &&PathBuf| {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        let id = name.strip_suffix(".jsonl").or_else(|| path.is_dir().then_some(name));
        id.is_some_and(|id| names(session, id))
    };
    entries.iter().filter(own).collect()
}

/// Переносит переписку `files` в `to`: всю или ничего. Сессия, ушедшая в другую папку, оставляет там
/// файл с тем же именем: последний по времени записи ложится в `to`, прежние — в `to/<папка projects>`.
pub fn shelve(files: &[&PathBuf], to: &Path) -> Result<()> {
    let mut folders: BTreeMap<&Path, Vec<&Path>> = BTreeMap::new();
    for file in files {
        folders.entry(file.parent().unwrap_or(file)).or_default().push(file);
    }
    let written = |all: &[&Path]| all.iter().filter_map(|f| fs::metadata(f).and_then(|m| m.modified()).ok()).max();
    let mut folders: Vec<_> = folders.into_iter().collect();
    folders.sort_by_key(|(_, all)| std::cmp::Reverse(written(all)));
    let mut taken = HashSet::new();
    let mut plan = Vec::new();
    // Сначала все места: занятое хоть одно — не трогаем ничего.
    for (folder, all) in folders {
        let twin = all.iter().any(|f| f.file_name().is_some_and(|n| taken.contains(n)));
        let into = match folder.file_name().filter(|_| twin) {
            Some(name) => to.join(name),
            None => to.to_owned(),
        };
        for from in all {
            let Some(name) = from.file_name() else { continue };
            let place = into.join(name);
            if fs::symlink_metadata(&place).is_ok() {
                bail!("{} уже есть", place.display());
            }
            taken.insert(name);
            plan.push((from, place));
        }
    }
    for (done, (from, place)) in plan.iter().enumerate() {
        let moved = fs::create_dir_all(place.parent().unwrap_or(to)).and_then(|()| relocate(from, place));
        if let Err(e) = moved {
            for (from, place) in &plan[..done] {
                // Не вернулось — останется в `to`: оттуда его тоже можно прочесть.
                let _ = relocate(place, from);
            }
            return Err(e).with_context(|| format!("не перенести {} в {}", from.display(), place.display()));
        }
    }
    Ok(())
}

/// `rename`, а между дисками — копия и удаление исходного только после неё.
fn relocate(from: &Path, to: &Path) -> io::Result<()> {
    match fs::rename(from, to) {
        Err(e) if e.kind() == ErrorKind::CrossesDevices => {}
        other => return other,
    }
    let whole = copy(from, to);
    let left = if whole.is_ok() { from } else { to };
    let removed = if left.is_dir() { fs::remove_dir_all(left) } else { fs::remove_file(left) };
    whole.and(removed)
}

fn copy(from: &Path, to: &Path) -> io::Result<()> {
    if !from.is_dir() {
        return fs::copy(from, to).map(drop);
    }
    fs::create_dir(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        copy(&entry.path(), &to.join(entry.file_name()))?;
    }
    Ok(())
}
