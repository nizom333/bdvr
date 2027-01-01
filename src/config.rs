//! Файлы настроек человека и проекта: где лежат, как читаются и пишутся. Что в них значит, решает
//! `settings`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, DirBuilder, OpenOptions, Permissions};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, ensure};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use crate::pace::Limits;
use crate::settings::{self, Entry, Layer, Origin, Value};
use crate::{accept, dotdir, words, work};

/// `$XDG_CONFIG_HOME`, без переменной — `~/.config`.
fn base(home: &Path) -> PathBuf {
    // Относительный путь по правилу XDG не в счёт: файл уехал бы в текущую папку.
    let set = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    set.unwrap_or_else(|| home.join(".config"))
}

pub fn person(home: &Path) -> PathBuf {
    base(home).join("bdvr/config.json")
}

/// Файл человека, каков он на диске. Хранится целиком: по хешам не назвать, что стало другим.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stamp {
    /// Куда ведёт ссылка на его месте.
    pub link: Option<String>,
    /// `None` — файла нет.
    pub text: Option<String>,
}

/// Файл человека и то его содержимое, с которым он согласился.
#[derive(Debug, Clone)]
pub struct Personal {
    pub path: PathBuf,
    pub sealed: Stamp,
    /// Всё несогласованное, что прочли `run` и `resume`: очередь живёт с этим, даже если файл потом
    /// вернули, а следующий `resume` прежнее не отменяет.
    pub loaded: Vec<Stamp>,
}

impl Stamp {
    pub fn of(path: &Path) -> Result<Self> {
        let fail = || format!("не прочитать {}", path.display());
        let gone = |e: &std::io::Error| e.kind() == ErrorKind::NotFound;
        let link = match path.symlink_metadata() {
            Ok(found) if found.is_symlink() => Some(fs::read_link(path).with_context(fail)?.display().to_string()),
            Ok(_) => None,
            Err(e) if gone(&e) => None,
            Err(e) => return Err(e).with_context(fail),
        };
        // Канал на месте файла повесил бы чтение.
        let text = match fs::metadata(path) {
            Ok(found) => {
                ensure!(found.is_file(), "{}: это не файл", path.display());
                Some(String::from_utf8_lossy(&fs::read(path).with_context(fail)?).into_owned())
            }
            Err(e) if gone(&e) => None,
            Err(e) => return Err(e).with_context(fail),
        };
        Ok(Self { link, text })
    }

    /// Что сверяют и показывают. `ui.view` экран пишет сам на каждую клавишу `v`, и очереди он ничего не
    /// меняет: согласия на него не ждут.
    fn json(&self) -> Option<Json> {
        let mut json: Json = serde_json::from_str(self.text.as_deref()?).ok()?;
        if let Some(all) = json.as_object_mut()
            && let Some(ui) = all.get_mut("ui").and_then(Json::as_object_mut)
            && ui.remove("view").is_some()
            && ui.is_empty()
        {
            all.remove("ui");
        }
        Some(json)
    }

    /// В файле нет ничего, кроме вида: так выглядит и тот, что `v` завёл на пустом месте.
    fn only_view(&self) -> bool {
        let raw: Option<Json> = self.text.as_deref().and_then(|text| serde_json::from_str(text).ok());
        raw.is_some_and(|raw| raw.pointer("/ui/view").is_some())
            && self.json() == Some(Json::Object(Default::default()))
    }

    /// Согласился ли человек на это содержимое. Согласие на удалённый файл держится и после `v`.
    pub fn agreed(&self, agreed: &dyn Fn(&str) -> bool) -> bool {
        let gone = || Self { link: self.link.clone(), text: None };
        agreed(&self.mark()) || self.only_view() && agreed(&gone().mark())
    }

    /// Одни и те же настройки: пробелы и порядок строк не в счёт.
    pub fn same(&self, other: &Self) -> bool {
        let created = |gone: &Self, now: &Self| gone.text.is_none() && now.only_view();
        let text = match (self.json(), other.json()) {
            (Some(a), Some(b)) => a == b,
            _ => self.text == other.text || created(self, other) || created(other, self),
        };
        text && self.link == other.link
    }

    /// Отметка согласия: на это содержимое и никакое другое.
    pub fn mark(&self) -> String {
        let text = self.json().map(|j| j.to_string()).or_else(|| self.text.clone());
        format!("{MARK}{}", accept::fingerprint(format!("{:?}{text:?}", self.link).as_bytes()))
    }

    /// Ключи, что стали другими: имя, было, стало. Не разобранный файл ключей не имеет.
    pub fn changed(&self, now: &Self) -> Vec<(String, Option<String>, Option<String>)> {
        let keys = |stamp: &Self| {
            let mut all = BTreeMap::new();
            if let Some(json) = stamp.json() {
                flatten("", &json, &mut all);
            }
            all
        };
        let (old, new) = (keys(self), keys(now));
        let names: BTreeSet<&String> = old.keys().chain(new.keys()).collect();
        let differ = names.into_iter().filter(|name| old.get(*name) != new.get(*name));
        differ.map(|name| (name.clone(), old.get(name).cloned(), new.get(name).cloned())).collect()
    }
}

/// Начало отметки согласия на файл человека: по нему её отличают от согласия на настройки git.
pub const MARK: &str = "person ";

fn flatten(name: &str, json: &Json, all: &mut BTreeMap<String, String>) {
    match json.as_object() {
        Some(map) => {
            for (key, value) in map {
                // Имя с точкой не сливается с вложенным, а невидимые знаки в нём видны.
                let plain = key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
                let key = if plain { key.clone() } else { format!("{key:?}") };
                let inner = if name.is_empty() { key } else { format!("{name}.{key}") };
                flatten(&inner, value, all);
            }
        }
        None => drop(all.insert(name.to_owned(), json.to_string())),
    }
}

/// Файл прежней программы bdv; его только читают.
pub fn bdv(home: &Path) -> PathBuf {
    base(home).join("bdv/config.json")
}

/// Действующий файл проекта, а нет его — путь, где его завести. Из рабочей копии задачи — тот, что в основной папке: свой сессия не подсунет.
/// Ссылка и имя в другом регистре не годятся: сторож слияния сверяет только сам этот путь.
pub fn project(folder: &Path) -> Result<PathBuf> {
    let copy = folder.join(".git").is_file();
    let root = if copy { work::main_tree(folder) } else { folder.to_owned() };
    let [new, old] = dotdir::names(settings::PROJECT);
    // Что не прочитать, то не «нет»: иначе старый файл подменил бы новый молча.
    let absent = |e: std::io::Error| matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory);
    let there = |name: &str| !root.join(name).symlink_metadata().is_err_and(absent);
    let name = if !there(&new) && there(&old) { old } else { new };
    let path = root.join(&name);
    if let Ok(real) = fs::canonicalize(&path) {
        let plain = fs::canonicalize(&root).is_ok_and(|root| real == root.join(&name));
        ensure!(plain, words::not_plain(&path));
    }
    Ok(path)
}

/// Источники по старшинству и всё, что в них пропущено. Новый источник — ещё один `read`.
pub fn layers(home: &Path, folder: &Path) -> (Vec<Layer>, Vec<String>) {
    let (layers, skipped, _) = applied(home, folder);
    (layers, skipped)
}

/// То же и файл человека, из которого взят его слой. Читается он один раз: прочитанный второй раз
/// ради сверки мог бы уже быть другим.
pub fn applied(home: &Path, folder: &Path) -> (Vec<Layer>, Vec<String>, Stamp) {
    let mut skipped = Vec::new();
    let project = project(folder).map_err(|why| skipped.push(why.to_string())).ok();
    let project = project.and_then(|path| read(Origin::Project, &path, &mut skipped));
    let path = person(home);
    let stamp = Stamp::of(&path).map_err(|why| skipped.push(words::skipped(&path, &format!("{why:#}"))));
    let stamp = stamp.unwrap_or_default();
    let person = stamp.text.as_deref().map(|text| parse(Origin::Person, &path, text, &mut skipped));
    let layers: Vec<Layer> = [project, person].into_iter().flatten().collect();
    skipped.extend(settings::rules(&layers, None).1);
    (layers, skipped, stamp)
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
    Some(parse(origin, path, &text, skipped))
}

fn parse(origin: Origin, path: &Path, text: &str, skipped: &mut Vec<String>) -> Layer {
    let (layer, why) = settings::layer(origin, text);
    skipped.extend(why.iter().map(|why| words::skipped(path, why)));
    layer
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
    change(path, private, |was| settings::edit(was, entry, value))
}

/// Переписывает файл тем, что сделает из его текста `edit`; `false` — менять было нечего.
pub fn change(
    path: &Path,
    private: bool,
    edit: impl FnOnce(Option<&str>) -> Result<Option<String>, String>,
) -> Result<bool> {
    let refused = |why: &str| anyhow!(words::not_saved(path, why));
    let was = match fs::read_to_string(path) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(e) => return Err(refused(&e.to_string())),
    };
    let Some(new) = edit(was.as_deref()).map_err(|why| refused(&why))? else {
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
