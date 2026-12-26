//! Уведомление человеку: системное и своей командой. Одна дорога у очереди и у проверочного из окна.

use std::path::Path;
use std::time::Duration;

use anyhow::{Result, ensure};

use crate::{proc, watch, words};

/// Сколько ждут программу уведомления: очередь из-за неё стоять не должна.
pub const CALL_TIME: Duration = Duration::from_secs(5);

/// Кто показывает системное уведомление.
pub const SYSTEM: &str = "osascript";

/// Зовёт человека обеими дорогами; отказ одной другой не мешает. `system` — `SYSTEM`, в тестах своя
/// программа. `own` — `queue.call_command`.
pub fn send(
    system: &str,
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
    let mac =
        proc::Cmd { program: system.into(), args, only: None, env: vec![], dir: project.into(), timeout: CALL_TIME };
    let mac = proc::run(&mac).err().map(|e| format!("{e:#}"));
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
