//! Нужны ли ещё открытые задачи: задача записана давно, а сделанное с тех пор могло её закрыть,
//! изменить или оставить без файлов. Без модели; программа сама задачу не закрывает и не правит.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::board::Board;
use crate::forest::{self, Forest, Target};
use crate::model::Issue;
use crate::{check, merge, places};

/// Почему задачу стоит проверить.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "sign", rename_all = "kebab-case")]
pub enum Sign {
    /// Похожа на `other`, закрытую после её записи; `file` — файл задачи, который та меняла.
    Closed { other: String, title: String, file: Option<String> },
    /// Похожа на открытую `other`, записанную позже.
    Twin { other: String, title: String },
    /// Файла из «Where to look» в проекте больше нет.
    Gone { path: String },
}

impl Sign {
    /// Чем признак отличается от другого: переименование соседней задачи нового признака не даёт.
    pub fn key(&self) -> String {
        match self {
            Self::Closed { other, .. } => format!("closed {other}"),
            Self::Twin { other, .. } => format!("twin {other}"),
            Self::Gone { path } => format!("gone {path}"),
        }
    }

    /// Задача рядом.
    pub fn other(&self) -> Option<&str> {
        match self {
            Self::Closed { other, .. } | Self::Twin { other, .. } => Some(other),
            Self::Gone { .. } => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Stale {
    pub id: String,
    pub signs: Vec<Sign>,
}

/// Что о проекте сказал git.
#[derive(Default)]
pub struct Repo<'a> {
    pub tracked: Vec<String>,
    /// Удалённое из git. Чего в нём не было, то не пропало: это опечатка, личный файл или тот, что ещё
    /// создаст задача раньше по эпику. Переименованного здесь нет: путь чинит `check::Fix::Path`.
    pub deleted: HashSet<String>,
    /// Файлы, что меняли названные задачи.
    pub changed: HashMap<&'a str, BTreeSet<String>>,
}

/// Что человек оставил: задача — ключи признаков, что он уже видел.
pub type Kept = BTreeMap<String, BTreeSet<String>>;

/// Заметка доски.
const KEPT: &str = "stale:kept";

pub fn kept(board: &Board) -> Result<Kept> {
    Ok(board.note(KEPT)?.unwrap_or_default())
}

/// «Оставить»: пока у задачи не появится признак не из `keys`, о ней молчат.
pub fn keep(board: &Board, id: &str, keys: &[String]) -> Result<()> {
    let mut all = kept(board)?;
    all.entry(id.to_owned()).or_default().extend(keys.iter().cloned());
    board.put(KEPT, &all)
}

/// Задачи, о которых есть что сказать: эпики и служебные записи не в счёт.
fn task(x: &Issue) -> bool {
    x.issue_type != "epic" && x.issue_type != "event"
}

/// Связанные задачи человек или программа уже видели рядом: цепочка и части `split` похожи нарочно.
fn linked(a: &Issue, b: &Issue) -> bool {
    let to = |x: &Issue, y: &Issue| x.dependencies.iter().any(|d| d.depends_on_id == y.id);
    to(a, b) || to(b, a)
}

/// Признаки открытых и отложенных задач. Оставленные человеком без новых признаков не называются.
pub fn find(forest: &Forest, repo: &Repo, kept: &Kept) -> Vec<Stale> {
    let Some(open) = forest.unfinished(&Target::Project) else { return Vec::new() };
    let title = |x: &Issue| merge::Title::of(&x.title);
    let open: Vec<(&Issue, merge::Title)> = open.into_iter().filter(|x| task(x)).map(|x| (x, title(x))).collect();
    // Закрытая как дубль не сделана: её работа осталась в другой.
    let done = |x: &&Issue| x.closed() && task(x) && !x.dependencies.iter().any(|d| d.kind == "duplicates");
    let done: Vec<(&Issue, merge::Title)> = forest.issues().filter(done).map(|x| (x, title(x))).collect();

    let mut out = Vec::new();
    for (is, ours) in &open {
        let like = |x: &Issue, theirs: &merge::Title| {
            let share = ours.likeness(theirs);
            (share >= merge::ALIKE && !linked(is, x)).then_some(share)
        };
        let mut signs = Vec::new();
        let places: BTreeSet<String> = forest::places(&is.description).into_iter().map(|p| p.path).collect();
        let touched = |x: &Issue| repo.changed.get(x.id.as_str()).and_then(|files| files.intersection(&places).next());
        let since = done.iter().filter(|(x, _)| x.closed_at.is_some_and(|at| at > is.created_at));
        let closed = since.filter_map(|(x, t)| Some((like(x, t)?, touched(x), *x)));
        if let Some((_, file, x)) = closed.max_by_key(|(share, file, x)| (file.is_some(), *share, x.closed_at)) {
            signs.push(Sign::Closed { other: x.id.clone(), title: x.title.clone(), file: file.cloned() });
        }
        // У пары называется только давняя: только что записанная новее того, что о ней знают.
        let newer = open.iter().filter(|(x, _)| (x.created_at, &x.id) > (is.created_at, &is.id));
        let twin = newer.filter_map(|(x, t)| Some((like(x, t)?, *x)));
        if let Some((_, x)) = twin.max_by_key(|(share, x)| (*share, x.created_at)) {
            signs.push(Sign::Twin { other: x.id.clone(), title: x.title.clone() });
        }
        let deleted = |path: &String| {
            // Файл могли назвать одним именем, без папки.
            let named = |f: &String| !path.contains('/') && f.rsplit('/').next() == Some(path);
            repo.deleted.contains(path) || repo.deleted.iter().any(named)
        };
        let gone = check::missing(&is.description, &repo.tracked).into_iter().filter(deleted);
        signs.extend(gone.map(|path| Sign::Gone { path }));

        let seen = kept.get(&is.id);
        if !signs.is_empty() && !signs.iter().all(|s| seen.is_some_and(|k| k.contains(&s.key()))) {
            out.push(Stale { id: is.id.clone(), signs });
        }
    }
    out
}

/// То же для проекта в папке `dir`.
pub fn look(dir: &Path, forest: &Forest, kept: &Kept) -> Vec<Stale> {
    let closed = forest.issues().filter(|x| x.closed()).map(|x| x.id.as_str()).collect();
    let tracked = places::tracked(dir);
    let past = places::history(dir, &closed, &tracked);
    // Удалённый из git, но лежащий в папке (стал личным) не пропал.
    let deleted = past.deleted.into_iter().filter(|f| !dir.join(f).exists()).collect();
    let repo = Repo { tracked, deleted, changed: past.changed };
    find(forest, &repo, kept)
}
