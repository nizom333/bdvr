//! Чтение задач через `bd`. Пишут в bd сами сессии.

use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result};

use crate::model::Issue;
use crate::proc::{self, Cmd};

/// Все задачи проекта, закрытые тоже. Без `--flat` bd не слушает `--json`.
pub fn list(project: &Path) -> Result<Vec<Issue>> {
    let args = ["--readonly", "list", "--flat", "--json", "--all", "-n", "0"];
    let out = proc::run(&Cmd {
        program: "bd".into(),
        args: args.map(String::from).to_vec(),
        env: Vec::new(),
        dir: project.to_owned(),
        timeout: Duration::from_secs(60),
    })?;
    serde_json::from_str(&out).context("bd list: непонятный ответ")
}
