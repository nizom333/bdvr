//! Отметка о конце хода. Формат журнала Claude Code нигде не описан, и однажды конец хода в него
//! не попал: очередь прождала час (bdvr-self.4). Хук `Stop` описан, поэтому сессии задачи получают
//! его в настройках запуска, а командой служит сама программа: файл в проекте сессия могла бы
//! переписать.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    /// Полный id сессии.
    pub session: String,
    pub at: Timestamp,
    /// Последние слова ответа.
    pub message: String,
}

#[derive(Deserialize)]
struct Input {
    session_id: String,
    #[serde(default)]
    last_assistant_message: Option<String>,
}

/// Путь одним словом для командной строки хука.
pub(crate) fn quoted(path: &Path) -> String {
    format!("'{}'", path.display().to_string().replace('\'', r"'\''"))
}

/// Команда хука для настроек запуска. `|| true`: код выхода 2 заставил бы сессию продолжать, а с
/// ним выходит и программа без этой подкоманды, если её заменили прежней сборкой.
pub fn command(program: &Path, board: &Path) -> String {
    format!("{} hook stop {} || true", quoted(program), quoted(board))
}

/// Пишет отметку по тому, что Claude Code передал хуку.
pub fn record(board: &Path, input: &str, at: Timestamp) -> Result<()> {
    let input: Input = serde_json::from_str(input).context("непонятный ввод хука")?;
    let path = path(board, &input.session_id).context("странный id сессии")?;
    let mark = Mark { session: input.session_id, at, message: input.last_assistant_message.unwrap_or_default() };
    let dir = path.parent().context("нет папки отметок")?;
    fs::create_dir_all(dir)?;
    // Очередь читает в любой миг: половину файла она видеть не должна.
    let part = path.with_extension("part");
    let mut out = OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&part)?;
    out.write_all(&serde_json::to_vec(&mark)?)?;
    fs::rename(&part, &path)?;
    Ok(())
}

/// Последняя отметка сессии `session` (полный id).
pub fn read(board: &Path, session: &str) -> Option<Mark> {
    serde_json::from_slice(&fs::read(path(board, session)?).ok()?).ok()
}

/// `None` — id не годится в имя файла.
fn path(board: &Path, session: &str) -> Option<PathBuf> {
    let plain = !session.is_empty() && session.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c));
    plain.then(|| board.join("stops").join(format!("{session}.json")))
}
