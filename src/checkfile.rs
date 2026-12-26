//! Проверка проекта вне очереди: что лежит в `.bdvr/check`, закоммичено ли это и запуск по нажатию
//! человека — той же командой, с тем же сроком и теми же переменными, что у очереди.
use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context as _, Result, ensure};

use crate::settings::Checks;
use crate::work::{self, INERT};
use crate::{config, finish, flow, lists, proc, words};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Committed {
    Yes,
    /// В коммите другой текст.
    Changed,
    No,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Script {
    /// Путь в проекте.
    pub name: String,
    pub text: String,
    pub committed: Committed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// `None` — не уложилась в срок.
    pub code: Option<i32>,
    /// Конец вывода.
    pub tail: String,
    pub minutes: u32,
}

/// Последние строки, что показывают рядом с итогом.
const TAIL: usize = 20;

/// `None` — файла нет. Ссылка — отказ: чужой репозиторий показал бы и запустил файл человека.
pub fn read(project: &Path) -> Result<Option<Script>> {
    let root = work::main_folder(project);
    let name = lists::in_dot(&root, finish::CHECK);
    let path = root.join(&name);
    match path.symlink_metadata() {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        meta => ensure!(meta?.is_file(), words::not_plain(&path)),
    }
    let text = fs::read(&path).with_context(|| format!("не прочитать {}", path.display()))?;
    let committed = match git(&root, &["cat-file", "blob", &format!("HEAD:./{name}")]) {
        Some(head) if head == text => Committed::Yes,
        Some(_) => Committed::Changed,
        None => Committed::No,
    };
    Ok(Some(Script { name, text: String::from_utf8_lossy(&text).into_owned(), committed }))
}

fn git(root: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let out = Command::new("git").args(INERT).arg("-C").arg(root).args(args).stderr(Stdio::null()).output().ok()?;
    out.status.success().then_some(out.stdout)
}

/// Запускает файл в папке проекта и ждёт конца. `shown` — текст, который человек видел, когда нажимал:
/// другой не запускается. `None` — уже идёт: другое окно или другая программа держит замок.
pub fn run(home: &Path, project: &Path, shown: &str) -> Result<Option<Outcome>> {
    let root = work::main_folder(project);
    let script = read(&root)?.with_context(|| format!("нет {}", finish::CHECK))?;
    ensure!(script.text == shown, words::CHECK_CHANGED);
    let logs = logs(home, &root);
    fs::create_dir_all(&logs).with_context(|| format!("не создать {}", logs.display()))?;
    // Замок снимается сам, когда процесс убит: тогда брошенную им проверку доводит до конца следующий.
    let lock = File::create(logs.join("lock"))?;
    if lock.try_lock().is_err() {
        return Ok(None);
    }
    // Копия, как у очереди: скрипту нечего опираться на `$0`.
    let (file, log) = (logs.join("check.sh"), logs.join("check.log"));
    proc::end_orphan(&log, &file.display().to_string())?;
    fs::write(&file, script.text).context("не записать проверку проекта")?;
    let (layers, _) = config::layers(home, &root);
    let minutes = Checks::of(&layers).task_minutes;
    let branch = git(&root, &["symbolic-ref", "--short", "-q", "HEAD"]);
    let branch = branch.map_or_else(|| "HEAD".to_owned(), |b| String::from_utf8_lossy(&b).trim().to_owned());
    let env = vec![("BDV_INTO".to_owned(), flow::Flow::of(&layers).main().to_owned()), ("BDV_TASK".to_owned(), branch)];
    let cmd = finish::check_cmd(&root, &file, &root, env, finish::minutes(minutes));
    let code = proc::logged(&cmd, &log)?;
    Ok(Some(Outcome { code, tail: finish::tail(&log, TAIL), minutes }))
}

fn logs(home: &Path, root: &Path) -> PathBuf {
    // Не доска проекта: пустую её папку приняли бы за заведённую.
    let name: String = root.display().to_string().chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
    home.join(".config/bdvr/check-now").join(name)
}
