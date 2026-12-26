//! Проекты, у которых есть доска очереди: из них выбирают, чей показывать.

use std::io;
use std::path::{Path, PathBuf};

use bdvr::board::Board;
use serde::Serialize;

/// Сюда система складывает временное: учебные и тестовые проекты.
const TEMPORARY: [&str; 4] = ["/private/var/folders", "/var/folders", "/private/tmp", "/tmp"];

/// Проект, у которого есть доска очереди.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct Project {
    pub path: PathBuf,
    pub running: bool,
    /// Его смотрели в прошлый раз.
    pub chosen: bool,
}

/// Из всех папок доски — последняя, что есть на диске и не временная.
pub(crate) fn lasting(paths: Vec<PathBuf>, there: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    paths.into_iter().rev().find(|p| !TEMPORARY.iter().any(|t| p.starts_with(t)) && there(p))
}

/// Проекты по имени папки; `chosen` — выбранный в прошлый раз.
pub fn list(home: &Path, chosen: Option<&Path>) -> io::Result<Vec<Project>> {
    let boards = match std::fs::read_dir(home.join(".config/bdvr")) {
        Ok(boards) => boards,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut all: Vec<Project> = boards
        .flatten()
        .filter_map(|board| Board::peek(&board.path()).ok())
        .filter_map(|peek| {
            let path = lasting(peek.projects, Path::is_dir)?;
            Some(Project { chosen: chosen == Some(&path), path, running: peek.running })
        })
        .collect();
    all.sort_by(|a, b| a.path.file_name().cmp(&b.path.file_name()).then_with(|| a.path.cmp(&b.path)));
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temporary_and_missing_folders_are_not_projects() {
        let paths = |all: &[&str]| all.iter().map(PathBuf::from).collect();
        let there = |p: &Path| p != Path::new("/work/gone");

        let found = lasting(paths(&["/work/shop", "/private/tmp/stand", "/work/gone"]), there);
        assert_eq!(found, Some("/work/shop".into()));
        let temporary = ["/private/var/folders/ab/T/x", "/var/folders/ab/T/x", "/tmp/stand"];
        assert_eq!(lasting(paths(&temporary), there), None);
    }
}
