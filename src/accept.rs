//! Приёмочные проверки задачи: что должно работать, записано до кода и не тем, кто его пишет.
//!
//! Проверка — sh-скрипт. Код 0 — поведение есть, 1 — его нет, любой другой — сломана она сама,
//! и это вопрос к человеку. Пишет их `bdvr accept add`, и лежат они в папке состояния bdvr, вне
//! проекта: тот, кого проверяют, их не правит и не коммитит. Проверки, записанные прежде
//! `bdv accept add`, переносятся к себе при первом обращении к задаче: от bdv ничего не зависит.
//!
//! До файла проверки сессия с Bash всё же дотягивается, поэтому при записи снимается отпечаток
//! (SHA-256), и скрипт с другим содержимым или вовсе без отпечатка не запускается. Отпечаток лежит
//! в той же папке состояния: от случайной правки он защищает, от умышленной — нет, её переписали
//! бы вместе с ним. Проверкам, записанным до отпечатков, он снимается при первом чтении.
//!
//! Поэтому отпечатки всех проверок задачи очередь ещё и запоминает на доске, запуская её сессию,
//! и сверяет с ними перед приёмкой (`Prints`). Это защита от правки по ходу работы: доска — тоже
//! файл пользователя, и от умысла с полными правами спасает только отдельный пользователь.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};

use crate::environ;
use crate::proc::{self, Cmd};
use crate::work::INERT;

/// Первая строка проверки: поведение словами.
const WHAT: &str = "# what: ";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub name: String,
    pub what: String,
    pub path: PathBuf,
    /// Отпечаток, снятый при записи; пусто — записи не было. Читается вместе со списком, до
    /// запусков: проверка, которая гоняет код задачи, не должна переписать соседнюю вместе с ним.
    seal: String,
}

/// Отпечатки всех проверок задачи по именам: то, что очередь запоминает при запуске сессии.
pub type Prints = BTreeMap<String, String>;

/// Запись доски: отпечатки приёмочных проверок задачи, отложенных до конца эпика. `sealed_note` стирается с
/// закрытием задачи, а эта живёт, пока эпик не пройдёт целиком.
pub fn later_note(issue: &str) -> String {
    format!("later {issue}")
}

/// Запись доски: отпечатки приёмочных проверок задачи на момент запуска её первой сессии.
pub fn sealed_note(issue: &str) -> String {
    format!("sealed {issue}")
}

/// Отпечатки проверок, какие они сейчас на диске.
pub fn prints(checks: &[Check]) -> Prints {
    let print = |c: &Check| fs::read(&c.path).map(|body| fingerprint(&body)).unwrap_or_default();
    checks.iter().map(|c| (c.name.clone(), print(c))).collect()
}

/// Проверки, изменённые, удалённые или добавленные между двумя снимками.
pub fn differ(sealed: &Prints, now: &Prints) -> Vec<String> {
    let names: BTreeSet<&String> = sealed.keys().chain(now.keys()).collect();
    names.into_iter().filter(|n| sealed.get(*n) != now.get(*n)).cloned().collect()
}

/// Один отпечаток всего снимка: согласие человека относится к тому, что есть сейчас, а не ко всякой
/// правке впредь.
pub fn mark(now: &Prints) -> String {
    let all: String = now.iter().map(|(name, print)| format!("{name} {print}\n")).collect();
    format!("проверки {}", fingerprint(all.as_bytes()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Works,
    Missing,
    /// Проверка не смогла проверить; `None` — кода нет: не уложилась в срок или не запускалась,
    /// потому что файл не тот, что записывали (см. `Check::changed`).
    Broken(Option<i32>),
}

/// Папка отпечатков, рядом с проверками.
const SEALS: &str = "accept-seals";

/// Папка проверок всех проектов.
pub fn root(home: &Path) -> PathBuf {
    let state = std::env::var_os("XDG_STATE_HOME").filter(|s| !s.is_empty());
    state.map_or_else(|| home.join(".local/state"), PathBuf::from).join("bdvr/accept")
}

/// Где их держал bdv: рядом, `…/bdv/accept`.
fn old_root(root: &Path) -> Option<PathBuf> {
    Some(root.parent()?.parent()?.join("bdv/accept"))
}

/// Все папки, где лежат проверки: сами, их отпечатки и прежние, которые ещё переносятся из bdv.
pub fn folders(root: &Path) -> Vec<PathBuf> {
    [root.to_owned(), root.with_file_name(SEALS)].into_iter().chain(old_root(root)).collect()
}

/// Проверки задачи по имени. Их нет — пусто; не читаются — ошибка, а не «проверять нечего».
pub fn list(root: &Path, project: &Path, issue: &str) -> Result<Vec<Check>> {
    let dir = dir(root, project, issue);
    if !dir.exists() {
        adopt(root, project, issue)?;
    }
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let seals = seals(root, project, issue);
    // Папки отпечатков нет — проверки записаны до них: снять один раз, чтобы не счесть изменёнными.
    let unsealed = !seals.exists();
    let mut all = Vec::new();
    for entry in fs::read_dir(&dir).with_context(|| format!("не прочитать {}", dir.display()))? {
        let path = entry?.path();
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        if path.extension().is_none_or(|e| e != "sh") || name.starts_with('.') {
            continue;
        }
        let raw = fs::read(&path).with_context(|| format!("не прочитать {}", path.display()))?;
        let body = String::from_utf8_lossy(&raw);
        let what = body.lines().next().and_then(|l| l.strip_prefix(WHAT)).unwrap_or(&name).to_owned();
        if unsealed {
            seal(&seals, &name, &fingerprint(&raw))?;
        }
        let seal = fs::read_to_string(seals.join(&name)).unwrap_or_default();
        all.push(Check { name, what, path, seal });
    }
    all.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(all)
}

impl Check {
    /// Не тот ли теперь файл, что записывали.
    pub fn changed(&self) -> bool {
        fs::read(&self.path).map_or(true, |body| fingerprint(&body) != self.seal)
    }

    /// Запускает проверку в папке `at`; вывод — в `log`. Оставленное ею в копии задачи убирает
    /// `Finish`: перед этим он сверяет настройки git.
    ///
    /// `added` — имена из `.bdvr/env` проекта: из своего окружения проверка получает только список.
    pub fn run(
        &self,
        at: &Path,
        added: &[String],
        env: &[(String, String)],
        log: &Path,
        limit: Duration,
    ) -> Result<Answer> {
        if self.changed() {
            return Ok(Answer::Broken(None));
        }
        let tmp = log.with_extension("tmp");
        fs::create_dir_all(&tmp)?;
        let own = [("BDV_TMP".into(), Some(tmp.clone().into_os_string()))];
        let cmd = Cmd {
            program: "sh".into(),
            args: vec![self.path.display().to_string()],
            only: Some(added.to_vec()),
            env: env.iter().map(|(k, v)| (k.clone(), Some(v.into()))).chain(own).collect(),
            dir: at.to_owned(),
            timeout: limit,
        };
        let code = proc::logged(&cmd, log);
        let _ = fs::remove_dir_all(&tmp);
        Ok(match code? {
            Some(0) => Answer::Works,
            Some(1) => Answer::Missing,
            other => Answer::Broken(other),
        })
    }
}

/// Переносит проверки задачи из папки bdv, пока своих у неё нет. Старые остаются на месте.
fn adopt(root: &Path, project: &Path, issue: &str) -> Result<()> {
    let Some(old) = old_root(root).map(|old| dir(&old, project, issue)) else { return Ok(()) };
    let Ok(entries) = fs::read_dir(&old) else { return Ok(()) };
    // Отпечатки задачи уже есть — переносили или записывали: пропавшую папку старое не заменяет.
    if seals(root, project, issue).exists() {
        return Ok(());
    }
    let scripts: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension().is_some_and(|e| e == "sh")
                && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))
        })
        .collect();
    if scripts.is_empty() {
        return Ok(());
    }
    let to = dir(root, project, issue);
    fs::create_dir_all(&to).with_context(|| format!("не создать {}", to.display()))?;
    for from in scripts {
        let name = from.file_name().unwrap_or_default();
        let body = fs::read(&from).with_context(|| format!("не перенести {}", from.display()))?;
        fs::write(to.join(name), &body).with_context(|| format!("не перенести {}", from.display()))?;
        let stem = from.file_stem().unwrap_or_default().to_string_lossy();
        seal(&seals(root, project, issue), &stem, &fingerprint(&body))?;
    }
    Ok(())
}

/// Что вышло с новой проверкой.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Added {
    /// Упала с кодом 1, как и должна до кода: сохранена. `tail` — конец её вывода: автору
    /// видно, отчего она упала, — от отсутствия поведения или от собственной ошибки.
    Saved { check: Check, tail: String },
    /// Проходит ещё до кода: ничего не доказывает.
    Proves,
    /// Не смогла проверить; `None` — не уложилась в срок.
    Broken { code: Option<i32>, tail: String },
}

/// Сколько последних строк вывода показать автору проверки.
const TAIL: usize = 15;

/// Записывает проверку задачи и сразу запускает её в папке `at`, где кода задачи ещё нет:
/// годна та, что падает с кодом 1. Имя уже есть — проверка заменяется; `None` — следующее
/// свободное `check-N`.
#[expect(clippy::too_many_arguments, reason = "это аргументы самой команды accept add и её срок")]
pub fn add(
    root: &Path,
    project: &Path,
    issue: &str,
    name: Option<&str>,
    what: &str,
    script: &str,
    at: &Path,
    limit: Duration,
) -> Result<Added> {
    let what = what.split_whitespace().collect::<Vec<_>>().join(" ");
    ensure!(!what.is_empty() && !script.trim().is_empty(), "проверке нужны --what и скрипт");
    let have = list(root, project, issue)?;
    let name = match name {
        Some(name) => name.to_owned(),
        None => (1..).map(|n| format!("check-{n}")).find(|n| have.iter().all(|c| &c.name != n)).unwrap_or_default(),
    };
    let good = name.len() <= 41
        && name.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    ensure!(good, "имя проверки «{name}» не годится: строчные латинские буквы, цифры и дефис");
    let dir = dir(root, project, issue);
    fs::create_dir_all(&dir).with_context(|| format!("не создать {}", dir.display()))?;
    // Негодная проверка не должна остаться среди годных даже на миг: сначала — под точкой.
    let body = format!("{WHAT}{what}\n{script}");
    let print = fingerprint(body.as_bytes());
    let path = dir.join(format!(".{name}.draft"));
    let draft = Check { name: name.clone(), what: what.clone(), path, seal: print.clone() };
    fs::write(&draft.path, body)?;
    let log = dir.join(format!(".{name}.log"));
    let env = [("BDV_TASK".to_owned(), crate::rules::task_branch(issue))];
    let answer = draft.run(at, &environ::added(project), &env, &log, limit);
    let tail = fs::read_to_string(&log).unwrap_or_default();
    let tail =
        tail.trim_end().lines().rev().take(TAIL).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n");
    let _ = fs::remove_file(&log);
    let added = match answer {
        Ok(Answer::Missing) => {
            let path = dir.join(format!("{name}.sh"));
            fs::rename(&draft.path, &path)?;
            seal(&seals(root, project, issue), &name, &print)?;
            return Ok(Added::Saved { check: Check { name, what, path, seal: print }, tail });
        }
        Ok(Answer::Works) => Added::Proves,
        Ok(Answer::Broken(code)) => Added::Broken { code, tail },
        Err(e) => Added::Broken { code: None, tail: format!("{e:#}") },
    };
    let _ = fs::remove_file(&draft.path);
    Ok(added)
}

/// Убирает проверку задачи по имени, а без имени — все. Сколько убрано.
pub fn remove(root: &Path, project: &Path, issue: &str, name: Option<&str>) -> Result<usize> {
    let seals = seals(root, project, issue);
    let mut n = 0;
    for c in list(root, project, issue)?.into_iter().filter(|c| name.is_none_or(|name| c.name == name)) {
        fs::remove_file(&c.path).with_context(|| format!("не убрать {}", c.path.display()))?;
        let _ = fs::remove_file(seals.join(&c.name));
        n += 1;
    }
    Ok(n)
}

/// Кладёт проверки в другую папку вместо прежних, с новыми отпечатками.
pub fn copy(checks: &[Check], to: &Path, project: &Path, issue: &str) -> Result<()> {
    remove(to, project, issue, None)?;
    let dir = dir(to, project, issue);
    fs::create_dir_all(&dir).with_context(|| format!("не создать {}", dir.display()))?;
    for c in checks {
        ensure!(!c.changed(), "{issue}: проверка {} изменена после записи", c.name);
        let body = fs::read(&c.path).with_context(|| format!("не прочитать {}", c.path.display()))?;
        fs::write(dir.join(format!("{}.sh", c.name)), &body)?;
        seal(&seals(to, project, issue), &c.name, &fingerprint(&body))?;
    }
    Ok(())
}

/// Копирует проверки задачи `from` к задаче `to`, не трогая её собственных: занятое имя получает
/// номер, а такая же проверка второй раз не пишется.
pub fn transfer(root: &Path, project: &Path, from: &str, to: &str) -> Result<()> {
    for c in list(root, project, from)? {
        ensure!(!c.changed(), "{from}: проверка {} изменена после записи", c.name);
        let body = fs::read(&c.path).with_context(|| format!("не прочитать {}", c.path.display()))?;
        let print = fingerprint(&body);
        let have = list(root, project, to)?;
        if have.iter().any(|h| h.seal == print) {
            continue;
        }
        // 41 знак — предел имени в `add`.
        let stem: String = c.name.chars().take(37).collect();
        let free = |name: &String| have.iter().all(|h| &h.name != name);
        let name = std::iter::once(c.name.clone()).chain((2..).map(|n| format!("{stem}-{n}"))).find(free);
        let name = name.unwrap_or_default();
        let dir = dir(root, project, to);
        fs::create_dir_all(&dir).with_context(|| format!("не создать {}", dir.display()))?;
        seal(&seals(root, project, to), &name, &print)?;
        fs::write(dir.join(format!("{name}.sh")), &body).with_context(|| format!("не перенести {}", c.name))?;
    }
    Ok(())
}

/// Папка отпечатков задачи: та же раскладка, но в соседней папке, не рядом с проверками.
fn seals(root: &Path, project: &Path, issue: &str) -> PathBuf {
    dir(&root.with_file_name(SEALS), project, issue)
}

fn seal(seals: &Path, name: &str, print: &str) -> Result<()> {
    let at = seals.join(name);
    fs::create_dir_all(seals)
        .and_then(|()| fs::write(&at, print))
        .with_context(|| format!("не записать отпечаток {}", at.display()))
}

pub(crate) fn fingerprint(body: &[u8]) -> String {
    Sha256::digest(body).iter().map(|b| format!("{b:02x}")).collect()
}

/// Задачи проекта, у которых есть проверки: свои и ещё не перенесённые из bdv.
pub fn tasks(root: &Path, project: &Path) -> Vec<String> {
    let folder = |root: &Path| dir(root, project, "x").parent().map(Path::to_owned);
    let mut all: Vec<String> = [Some(root.to_owned()), old_root(root)]
        .into_iter()
        .flatten()
        .filter_map(|r| folder(&r))
        .filter_map(|f| fs::read_dir(f).ok())
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    all.sort();
    all.dedup();
    all
}

/// Сколько проверок у задач проекта, по имени папки задачи; ещё не перенесённые из bdv тоже.
/// Только читает: перенос делает `list`.
pub fn counts(root: &Path, project: &Path) -> HashMap<String, usize> {
    let mut all = HashMap::new();
    for r in [Some(root.to_owned()), old_root(root)].into_iter().flatten() {
        let Some(folder) = dir(&r, project, "x").parent().map(Path::to_owned) else { continue };
        for task in fs::read_dir(folder).into_iter().flatten().flatten() {
            let name = task.file_name().to_string_lossy().into_owned();
            if all.contains_key(&name) {
                continue;
            }
            let shell = |e: &fs::DirEntry| {
                let n = e.file_name().to_string_lossy().into_owned();
                n.ends_with(".sh") && !n.starts_with('.')
            };
            let n = fs::read_dir(task.path()).into_iter().flatten().flatten().filter(shell).count();
            all.insert(name, n);
        }
    }
    all
}

/// Файлы папки, которых git не знает.
pub(crate) fn untracked(at: &Path) -> Vec<String> {
    let out = git(at, &["ls-files", "--others", "--exclude-standard", "-z"]).unwrap_or_default();
    out.split('\0').filter(|f| !f.is_empty()).map(str::to_owned).collect()
}

fn git(at: &Path, args: &[&str]) -> Result<String> {
    proc::run(&Cmd {
        program: "git".into(),
        args: INERT.iter().chain(args).map(ToString::to_string).collect(),
        only: None,
        env: Vec::new(),
        dir: at.to_owned(),
        timeout: Duration::from_secs(60),
    })
}

/// Папка проверок задачи: имена те же, что даёт им bdv.
pub fn dir(root: &Path, project: &Path, issue: &str) -> PathBuf {
    let project = project.canonicalize().unwrap_or_else(|_| project.to_owned());
    let hash = |text: &str, n: usize| sha1(text.as_bytes())[..n].iter().map(|b| format!("{b:02x}")).collect::<String>();
    let base = project.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let base = match plain(&base).trim_matches('-') {
        "" => "project".to_owned(),
        name => name.to_owned(),
    };
    let mut name = plain(issue).trim_matches(['.', '-']).to_owned();
    if name != issue {
        name = format!("{name}-{}", hash(issue, 3));
    }
    root.join(format!("{base}-{}", hash(&project.display().to_string(), 4))).join(name)
}

/// Чужие знаки подряд — один дефис.
fn plain(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        let good = c.is_ascii_alphanumeric() || "._-".contains(c);
        if good {
            out.push(c);
        } else if !out.ends_with('\u{0}') {
            out.push('\u{0}');
        }
    }
    out.replace('\u{0}', "-")
}

/// SHA-1 по RFC 3174. Только для имён папок, которые так назвал bdv: ради них библиотека не нужна.
fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x6745_2301, 0xEFCD_AB89, 0x98BA_DCFE, 0x1032_5476, 0xC3D2_E1F0];
    let mut all = data.to_vec();
    all.push(0x80);
    while all.len() % 64 != 56 {
        all.push(0);
    }
    all.extend((data.len() as u64 * 8).to_be_bytes());
    for block in all.chunks(64) {
        let mut w = [0u32; 80];
        for (i, b) in block.chunks(4).enumerate() {
            w[i] = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, word) in w.iter().enumerate() {
            let (f, k) = match i / 20 {
                0 => ((b & c) | (!b & d), 0x5A82_7999),
                1 => (b ^ c ^ d, 0x6ED9_EBA1),
                2 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6_u32),
            };
            let next = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*word);
            (e, d, c, b, a) = (d, c, b.rotate_left(30), a, next);
        }
        for (sum, x) in h.iter_mut().zip([a, b, c, d, e]) {
            *sum = sum.wrapping_add(x);
        }
    }
    let mut out = [0; 20];
    for (to, word) in out.chunks_mut(4).zip(h) {
        to.copy_from_slice(&word.to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_are_named_like_bdv_names_them() {
        // Настоящая папка, которую создал bdv accept add.
        let at = dir(Path::new("/r"), Path::new("/Users/nizom/Documents/products/ai-getaway"), "ai-getaway-213.1.7");
        assert_eq!(at, Path::new("/r/ai-getaway-a6162f16/ai-getaway-213.1.7"));
        // Примеры из RFC 3174.
        assert_eq!(sha1(b"abc")[..4], [0xA9, 0x99, 0x3E, 0x36]);
        assert_eq!(sha1(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq")[..4], [0x84, 0x98, 0x3E, 0x44]);
    }
}
