//! Что задача изменила против общей ветки: ветка и файлы с числом строк. Читает git, поэтому не часть
//! [`super::View::of`]: спрашивают только о задаче, которую смотрят.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::screen::Shot;
use crate::{places, rules};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changes {
    pub branch: String,
    /// По убыванию изменённых строк.
    pub files: Vec<File>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct File {
    pub path: String,
    pub added: u32,
    pub removed: u32,
}

/// Ветка, куда вольётся задача: всё, что [`changes`] нужно от снимка.
pub fn into_branch(shot: &Shot) -> Option<String> {
    rules::into_branch(shot.how.as_ref()?, &shot.queue.as_ref()?.target)
}

/// `None` — ветки задачи нет: очередь не начинала, уже убрала или работает без веток.
pub fn changes(project: &Path, into: &str, id: &str) -> Option<Changes> {
    let branch = rules::task_branch(id);
    let exists =
        |name: &str| !places::git(project, &["rev-parse", "--verify", "-q", &format!("refs/heads/{name}")]).is_empty();
    if !exists(&branch) || !exists(into) {
        return None;
    }
    let range = format!("refs/heads/{into}...refs/heads/{branch}");
    let mut files: Vec<File> =
        places::git(project, &["-c", "core.quotepath=false", "diff", "--no-renames", "--numstat", &range])
            .iter()
            .filter_map(|line| {
                let mut cols = line.splitn(3, '\t');
                // У двоичного файла вместо чисел «-».
                let [added, removed] = [cols.next()?, cols.next()?].map(|n| n.parse().unwrap_or(0));
                Some(File { path: super::line(cols.next()?), added, removed })
            })
            .collect();
    files.sort_by_key(|f| std::cmp::Reverse(u64::from(f.added) + u64::from(f.removed)));
    Some(Changes { branch, files })
}
