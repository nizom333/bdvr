//! «Открыть сессию»: в программе терминала этой системы. Свой терминал окна — следующий этап.
use std::path::Path;
use std::process::Command;

use anyhow::{Context as _, Result};

/// Сценарий, что открывает терминал: выполняет строку и отдаёт оболочку человеку, чтобы текст не пропал.
pub fn script(line: &str) -> String {
    format!("#!/bin/sh\nrm -f \"$0\"\n{line}\nexec \"${{SHELL:-/bin/sh}}\"\n")
}

/// Запускает `line` в новом окне терминала; `home` — куда положить сценарий.
#[cfg(target_os = "macos")]
pub fn open(home: &Path, line: &str) -> Result<()> {
    use std::io::Write as _;
    let folder = home.join(".config/bdvr");
    std::fs::create_dir_all(&folder)?;
    let file = folder.join(format!("session-{}.command", std::process::id()));
    let mut to = std::fs::File::create(&file)?;
    to.write_all(script(line).as_bytes())?;
    // `open` берёт только исполняемые; права ставит `chmod`, чтобы код собирался и на Windows.
    Command::new("chmod").arg("700").arg(&file).status().context("chmod")?;
    Command::new("open").arg(&file).status().context("open")?;
    Ok(())
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn open(_home: &Path, line: &str) -> Result<()> {
    let run = format!("{line}\nexec \"${{SHELL:-/bin/sh}}\"");
    Command::new("x-terminal-emulator").args(["-e", "sh", "-c", &run]).spawn().context(super::words::NO_TERMINAL)?;
    Ok(())
}

/// Строка сессии написана для `sh`, поэтому на Windows её не выполнить.
#[cfg(not(unix))]
pub fn open(_home: &Path, _line: &str) -> Result<()> {
    anyhow::bail!(super::words::NO_TERMINAL)
}
