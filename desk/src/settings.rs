//! Настройки для окна: что записано в файлах и запись той же дорогой, что у `bdvr config set`.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use bdvr::board::Board;
pub use bdvr::checkfile::{Committed, Outcome, Script};
pub use bdvr::claude::Without;
pub use bdvr::lists::List;
pub use bdvr::measure::{Measured, Now, Part, runs};
use bdvr::settings::{self, Layer, Origin, Value};
pub use bdvr::summary::Typical;
use bdvr::{arch, checkfile, config, lists, measure, notify, prefs, setup, summary, tidy, work};

/// Что лежит в файлах человека и проекта.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Files {
    pub layers: Vec<Layer>,
    /// Что в файлах не понято и пропущено.
    pub skipped: Vec<String>,
    /// Строки `.worktreeinclude`.
    pub included: Vec<String>,
    /// Имена из `.bdvr/env`, как в папке: очередь возьмёт их после коммита.
    pub env: Vec<String>,
    /// Строки `.bdvr/guard`.
    pub guard: Vec<String>,
    /// `.bdvr/check`; `None` — файла нет, ошибка — почему его не показать.
    pub script: Option<Result<Script, String>>,
    /// Тексты файлов настроек: человека и проекта.
    pub texts: [Option<String>; 2],
    /// Есть ли файл настроек прежней bdv.
    pub bdv: bool,
}

/// Что известно о проекте из его доски; читать дороже, чем файлы, поэтому не каждые две секунды.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Facts {
    pub measured: Measured,
    /// Сколько обычно стоят задачи каждой сложности; мало влитых — сложности здесь нет.
    pub levels: Vec<Typical>,
    /// Через сколько эпиков уборка и напоминание об архитектуре; `None` — ещё не прочитано.
    pub every: Option<[u32; 2]>,
    /// Каким редактором сейчас откроется файл, ключом `window.editor`.
    pub editor: Option<&'static str>,
}

/// Почему значение не записано.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum No {
    /// Ослабит проверки: сначала пусть человек согласится.
    Weakens,
    /// Словами `bdvr config set`.
    Refused(String),
}

pub fn read(home: &Path, project: &Path) -> Files {
    let (layers, mut skipped) = config::layers(home, project);
    let mut list = |list| {
        lists::read(project, list).unwrap_or_else(|why| {
            skipped.push(format!("{why:#}"));
            Vec::new()
        })
    };
    let (included, env, guard) = (list(List::Worktree), list(List::Env), list(List::Guard));
    let script = checkfile::read(project).map_err(|why| format!("{why:#}")).transpose();
    let shared = config::project(project).ok().and_then(|path| setup::read(&path));
    let texts = [setup::read(&config::person(home)), shared];
    let bdv = config::bdv(home).is_file();
    Files { layers, skipped, included, env, guard, script, texts, bdv }
}

/// Пополняет или чистит список проекта и отдаёт перечитанные файлы.
pub fn list(home: &Path, project: &Path, list: List, entry: &str, add: bool) -> Result<Files, String> {
    let done = if add { lists::add(project, list, entry) } else { lists::remove(project, list, entry) };
    done.map_err(|why| format!("{why:#}"))?;
    Ok(read(home, project))
}

pub fn facts(home: &Path, project: &Path) -> Facts {
    let root = home.join(".config/bdvr");
    let read = || -> anyhow::Result<Facts> {
        let measured = measure::read(&root, project)?;
        let main = work::main_folder(project);
        let (levels, every) = match Board::place(&root, &main).exists() {
            true => {
                let board = Board::open(&root, &main)?;
                (summary::typical(&board)?.0, [tidy::scheduled(&board)?, arch::scheduled(&board)?])
            }
            false => (Vec::new(), [0, 0]),
        };
        Ok(Facts { measured, levels, every: Some(every), editor: None })
    };
    let facts = read().unwrap_or_else(|why| {
        eprintln!("bdvr: {why:#}");
        Facts::default()
    });
    Facts { editor: crate::diff::installed(home, project), ..facts }
}

/// Что очередь делает сама раз в несколько эпиков; записано в доске проекта, а не в настройках.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Schedule {
    Tidy,
    Arch,
}

/// То же, что `bdvr tidy --every` и `bdvr arch --every`.
pub fn schedule(home: &Path, project: &Path, what: Schedule, every: u32) -> Result<(), String> {
    let done = || -> anyhow::Result<()> {
        let board = Board::open(&home.join(".config/bdvr"), &work::main_folder(project))?;
        match what {
            Schedule::Tidy => tidy::every(&board, every),
            Schedule::Arch => arch::every(&board, every),
        }
    };
    done().map_err(|why| format!("{why:#}"))
}

/// Проверочное уведомление той же дорогой, что у очереди. `own` — своя команда, какой её видно в окне.
pub fn notify_test(system: &str, home: &Path, project: &Path, own: Option<String>, why: &str) -> Result<(), String> {
    notify::send(Some(system), home, project, Ok(own), None, why).map_err(|why| format!("{why:#}"))
}

/// Проверка проекта, запущенная из окна.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Check {
    Going,
    Done(Result<Outcome, String>),
    /// Её уже ведёт другая программа.
    Elsewhere,
}

/// По проектам и вне окна: закрытое окно её не обрывает, а открытое заново видит.
static CHECKS: Mutex<BTreeMap<PathBuf, Check>> = Mutex::new(BTreeMap::new());

fn checks() -> MutexGuard<'static, BTreeMap<PathBuf, Check>> {
    CHECKS.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn checking(project: &Path) -> Option<Check> {
    checks().get(project).cloned()
}

/// Запускает `.bdvr/check` в своём потоке; поверх идущей не запускает.
pub fn check(home: &Path, project: &Path, shown: &str) {
    let mut all = checks();
    if all.get(project) == Some(&Check::Going) {
        return;
    }
    all.insert(project.to_owned(), Check::Going);
    let (home, project, shown) = (home.to_owned(), project.to_owned(), shown.to_owned());
    std::thread::spawn(move || {
        let done = match checkfile::run(&home, &project, &shown) {
            Ok(Some(done)) => Check::Done(Ok(done)),
            Ok(None) => Check::Elsewhere,
            Err(why) => Check::Done(Err(format!("{why:#}"))),
        };
        checks().insert(project, done);
    });
}

/// Замер идёт: второй рядом заплатил бы за то же самое.
static MEASURING: AtomicBool = AtomicBool::new(false);

pub fn measuring() -> bool {
    MEASURING.load(Ordering::SeqCst)
}

/// Платный замер старта, как `bdvr config measure`.
pub fn measure(home: &Path, project: &Path) -> Result<(), String> {
    if MEASURING.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let done = measure::run(home, &home.join(".config/bdvr"), project, &mut |_, _, _| {});
    MEASURING.store(false, Ordering::SeqCst);
    done.map(drop).map_err(|why| format!("{why:#}"))
}

/// Записывает значение, а без него — убирает, и отдаёт перечитанные файлы.
/// `shared` — в файл проекта; `sure` — человек уже согласился ослабить проверки.
pub fn set(
    home: &Path,
    project: &Path,
    key: &str,
    value: Option<Value>,
    shared: bool,
    sure: bool,
) -> Result<Files, No> {
    let entry = settings::find(key).map_err(No::Refused)?;
    let was = read(home, project).layers;
    // Отказ раньше вопроса: незачем соглашаться на то, чего не будет.
    let refused = settings::refusal(&was, entry, value.as_ref(), shared).is_some();
    let to = if shared { Origin::Project } else { Origin::Person };
    if !sure && !refused && settings::weakens(&was, to, entry, value.clone()) {
        return Err(No::Weakens);
    }
    prefs::write(home, project, entry, value, shared).map_err(|why| No::Refused(format!("{why:#}")))?;
    Ok(read(home, project))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::*;

    /// Свой дом с проектом внутри.
    fn stand(name: &str) -> (PathBuf, PathBuf) {
        let home = std::env::temp_dir().join(format!("bdvr-settings-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        let project = home.join("shop");
        fs::create_dir_all(&project).expect("папка проекта");
        (home, project)
    }

    fn now(files: &Files, key: &str) -> (Value, Origin) {
        settings::resolve(settings::find(key).expect("настройка"), &files.layers)
    }

    #[test]
    fn the_person_and_the_project_are_written_to_different_files_and_the_rest_of_the_file_stays() {
        let (home, project) = stand("files");
        let person = config::person(&home);
        fs::create_dir_all(person.parent().expect("папка")).expect("папка настроек");
        fs::write(&person, r#"{"queue": {"cap": 7}, "mine": {"x": 1}}"#).expect("файл");

        let files = set(&home, &project, "queue.parallel", Some(Value::Int(2)), false, false).expect("записано");
        assert_eq!(now(&files, "queue.parallel"), (Value::Int(2), Origin::Person));
        assert!(!project.join(".bdvr/config.json").exists());
        let text = fs::read_to_string(&person).expect("файл человека");
        assert!(text.contains("\"cap\": 7") && text.contains("mine"), "{text}");

        let files = set(&home, &project, "queue.parallel", Some(Value::Int(3)), true, false).expect("записано");
        assert_eq!(now(&files, "queue.parallel"), (Value::Int(3), Origin::Project));
        assert_eq!(fs::read_to_string(&person).expect("файл человека"), text);

        let files = set(&home, &project, "queue.parallel", None, true, false).expect("убрано");
        assert_eq!(now(&files, "queue.parallel"), (Value::Int(2), Origin::Person));
    }

    #[test]
    fn a_personal_setting_is_refused_to_the_project_in_the_words_of_the_command() {
        let (home, project) = stand("personal");
        let program = Some(Value::Text("~/bin/call".into()));
        let no = set(&home, &project, "queue.call_command", program, true, false).expect_err("отказ");
        assert_eq!(no, No::Refused(bdvr::words::key_is_personal("queue.call_command")));
        assert!(!project.join(".bdvr").exists());
    }

    #[test]
    fn checks_get_weaker_only_after_a_yes() {
        let (home, project) = stand("weaker");
        let off = || Some(Value::Bool(false));
        assert_eq!(set(&home, &project, "review.enabled", off(), false, false), Err(No::Weakens));
        assert!(!config::person(&home).exists());
        let files = set(&home, &project, "review.enabled", off(), false, true).expect("согласились");
        assert_eq!(now(&files, "review.enabled").0, Value::Bool(false));
        let on = Some(Value::Bool(true));
        assert!(set(&home, &project, "review.enabled", on, false, false).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn the_test_notification_reaches_both_and_a_failed_command_is_named() {
        use std::os::unix::fs::PermissionsExt;
        let (home, project) = stand("notify");
        let script = |name: &str, code: u8| {
            let at = home.join(name);
            fs::write(&at, format!("#!/bin/sh\nprintf '%s|' \"$@\" > '{}.got'\nexit {code}\n", at.display()))
                .expect("скрипт");
            fs::set_permissions(&at, fs::Permissions::from_mode(0o755)).expect("права");
            at.display().to_string()
        };
        let got = |name: &str| fs::read_to_string(home.join(format!("{name}.got"))).expect("позвали");
        let (system, own) = (script("system", 0), script("own", 0));
        notify_test(&system, &home, &project, Some("~/own".into()), "проверка").expect("отправлено");
        assert_eq!(got("own"), "bdvr|shop: проверка|");
        assert!(got("system").ends_with("end run|bdvr|shop: проверка|"), "{}", got("system"));

        script("own", 3);
        let why = notify_test(&system, &home, &project, Some(own.clone()), "проверка").expect_err("отказ");
        assert_eq!(why, format!("queue.call_command: {own} вышла с кодом 3"));
    }

    #[test]
    fn the_schedule_of_the_window_is_the_one_the_queue_counts() {
        let (home, project) = stand("schedule");
        assert_eq!(facts(&home, &project).every, Some([0, 0]));
        schedule(&home, &project, Schedule::Tidy, 3).expect("записано");
        schedule(&home, &project, Schedule::Arch, 5).expect("записано");
        assert_eq!(facts(&home, &project).every, Some([3, 5]));
    }

    #[test]
    fn a_broken_file_is_not_rewritten() {
        let (home, project) = stand("broken");
        let person = config::person(&home);
        fs::create_dir_all(person.parent().expect("папка")).expect("папка настроек");
        fs::write(&person, "{ сломан").expect("файл");
        let no = set(&home, &project, "queue.ask", Some(Value::Bool(true)), false, false);
        assert!(matches!(no, Err(No::Refused(_))), "{no:?}");
        assert_eq!(fs::read_to_string(&person).expect("файл"), "{ сломан");
        assert!(!read(&home, &project).skipped.is_empty());
    }
}
