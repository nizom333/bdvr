//! Очередь проекта на диске и замок: одну очередь ведёт один процесс.

use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::engine::Queue;

#[derive(Debug, Clone)]
pub struct Store {
    dir: PathBuf,
}

impl Store {
    /// Папка очереди проекта `project` внутри `root`.
    pub fn new(root: &Path, project: &Path) -> Self {
        let name: String =
            project.display().to_string().chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
        Self { dir: root.join(name.trim_matches('-')) }
    }

    /// Замок держится, пока жив возвращённый файл; упавший процесс отпускает его сам.
    pub fn lock(&self) -> Result<File> {
        fs::create_dir_all(&self.dir).with_context(|| format!("не создать {}", self.dir.display()))?;
        let file = File::create(self.dir.join("lock"))?;
        match file.try_lock() {
            Ok(()) => Ok(file),
            Err(fs::TryLockError::WouldBlock) => bail!("очередь этого проекта уже ведёт другой bdvr"),
            Err(fs::TryLockError::Error(e)) => Err(e.into()),
        }
    }

    pub fn load(&self) -> Result<Option<Queue>> {
        let path = self.file();
        match fs::read(&path) {
            Ok(b) => Ok(Some(serde_json::from_slice(&b).with_context(|| format!("испорчен {}", path.display()))?)),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// Пишет рядом и переименовывает: оборванная запись не портит прежний файл.
    pub fn save(&self, queue: &Queue) -> Result<()> {
        fs::create_dir_all(&self.dir)?;
        let draft = self.dir.join("queue.json.new");
        let mut file = File::create(&draft)?;
        file.write_all(&serde_json::to_vec_pretty(queue)?)?;
        file.sync_all()?;
        fs::rename(draft, self.file()).context("очередь не записалась")
    }

    pub fn clear(&self) -> Result<()> {
        match fs::remove_file(self.file()) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }

    fn file(&self) -> PathBuf {
        self.dir.join("queue.json")
    }
}
