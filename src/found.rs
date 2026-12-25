//! Находки ручной проверки: то, что человек заметил и записал подряд, до разбора. Не задачи: в
//! списке задач и в очереди их нет, лежат на доске проекта.

use std::path::Path;

use anyhow::Result;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::board::Board;
use crate::{bug, places};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    /// Номер с доски; убранный второй раз не выдаётся.
    pub id: u64,
    pub at: Timestamp,
    pub text: String,
    pub branch: Option<String>,
    pub commit: Option<String>,
}

/// Записывает находку, замеченную в папке `dir`, и отдаёт её номер; пустую не записывает.
/// Текст чистится, как у `bdvr bug`: дальше он пойдёт в задачу.
pub fn add(board: &Board, dir: &Path, text: &str, now: Timestamp) -> Result<Option<u64>> {
    let text = bug::said(text);
    if text.is_empty() {
        return Ok(None);
    }
    let git = |args: &[&str]| places::git(dir, args).pop().map(|l| bug::redact(&bug::clean(&l)));
    let finding = Finding {
        id: 0,
        at: now,
        text,
        branch: git(&["symbolic-ref", "--short", "-q", "HEAD"]),
        commit: git(&["rev-parse", "--short", "-q", "--verify", "HEAD"]),
    };
    board.add_found(finding).map(Some)
}
