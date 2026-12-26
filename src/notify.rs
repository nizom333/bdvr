//! Уведомление человеку: системное и своей командой. Одна дорога у очереди и у проверочного из окна.

use std::fs::File;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, ensure};

use crate::{board, proc, watch, words};

/// Сколько ждут программу уведомления: очередь из-за неё стоять не должна.
pub const CALL_TIME: Duration = Duration::from_secs(5);

/// Кто показывает системное уведомление.
pub const SYSTEM: &str = "osascript";

/// Замок рядом с досками: пока программа с окном его держит, о задачах говорит она.
const WINDOW: &str = ".config/bdvr/native-live";

/// Программа с окном берёт уведомления о задачах на себя, пока жив отданный файл. Упадёт — замок снимет система.
pub fn take_over(home: &Path) -> Result<File> {
    let path = home.join(WINDOW);
    // Без `truncate`: содержимого у файла нет, важен только замок.
    let file = File::options().create(true).append(true).open(&path);
    let file = file.with_context(|| path.display().to_string())?;
    file.try_lock().map_err(|e| anyhow::anyhow!("{}: {e}", path.display()))?;
    Ok(file)
}

/// Говорит ли о задачах программа с окном.
pub fn taken_over(home: &Path) -> bool {
    board::held(&home.join(WINDOW))
}

/// Зовёт человека обеими дорогами; отказ одной другой не мешает. `system` — `SYSTEM`, в тестах своя
/// программа, `None` — системное покажет другой. `own` — `queue.call_command`.
pub fn send(
    system: Option<&str>,
    home: &Path,
    project: &Path,
    own: Result<Option<String>>,
    issue: Option<&str>,
    why: &str,
) -> Result<()> {
    let name = project.file_name().unwrap_or_default().to_string_lossy();
    // Причину мог написать агент: в скрипт она не попадает, а приходит ему аргументом.
    let script = ["on run argv", "display notification (item 2 of argv) with title (item 1 of argv)", "end run"];
    let mut args: Vec<String> = script.iter().flat_map(|l| ["-e".to_owned(), (*l).to_owned()]).collect();
    let message = ["bdvr".to_owned(), watch::plain(&words::call(&name, issue, why))];
    args.extend(message.clone());
    let mac = system.and_then(|system| {
        let (program, dir) = (system.into(), project.into());
        let mac = proc::Cmd { program, args, only: None, env: vec![], dir, timeout: CALL_TIME };
        proc::run(&mac).err().map(|e| format!("{e:#}"))
    });
    let own = own.and_then(|own| own.map_or(Ok(()), |own| run_own(home, &own, message.into())));
    let own = own.err().map(|e| words::not_told(&format!("{e:#}")));
    let failed: Vec<String> = mac.into_iter().chain(own).collect();
    ensure!(failed.is_empty(), "{}", failed.join("; "));
    Ok(())
}

/// Запускает свою команду. Из её вывода не берётся ничего: в нём может быть токен.
fn run_own(home: &Path, program: &str, args: Vec<String>) -> Result<()> {
    let program = match program.strip_prefix("~/") {
        Some(rest) => home.join(rest).display().to_string(),
        None => program.to_owned(),
    };
    let cmd = proc::Cmd { program, args, only: None, env: vec![], dir: home.into(), timeout: CALL_TIME };
    let done = proc::output(&cmd)?;
    ensure!(done.code == Some(0), words::call_failed(&cmd.program, done.code));
    Ok(())
}
