//! Уборка для окна: то же, что `bdvr clean` и `bdvr tidy`. Всё здесь читает диск и git, поэтому
//! зовётся только из фонового потока; модель спрашивает один `search`.
use std::path::Path;
use std::process::Command;

use anyhow::Context as _;
use bdvr::board::Board;
use bdvr::claude::{self, Claude};
use bdvr::clean::{Clean, Item, Kept, Kind, Overview, Removed};
use bdvr::config;
use bdvr::settings::Value;
use bdvr::tasks::Door;
use bdvr::tidy::{self, Spot};

use crate::{act, diff, settings};

/// Что видно на экране «Уборка».
pub struct Seen {
    /// Имя папки проекта для подписи.
    pub project: String,
    pub overview: Overview,
    /// То же поштучно: убирают ровно показанное.
    pub found: Vec<Item>,
    /// Плохие места: их ищет скрипт, а не модель.
    pub spots: Vec<Spot>,
    /// Через сколько эпиков уборка ищет сама; ноль — выключено.
    pub every: u32,
}

type Said<T> = Result<T, String>;

fn said<T>(done: anyhow::Result<T>) -> Said<T> {
    done.map_err(|why| format!("{why:#}"))
}

fn door(home: &Path, project: &Path) -> anyhow::Result<(Board, Door)> {
    // Как `bdvr clean` и `bdvr tidy`: доску заводят и там, где очередь ещё не шла.
    let board = Board::open(&home.join(".config/bdvr"), project)?;
    let tasks = act::tasks(home, project, &board).map_err(|refusal| anyhow::anyhow!("{refusal:?}"))?;
    Ok((board, tasks))
}

fn clean(home: &Path, project: &Path, tasks: &Door) -> anyhow::Result<(Clean, Option<String>, Vec<Kind>)> {
    let (layers, _) = config::layers(home, project);
    let (clean, no_base) = Clean::of(&home.join(".config/bdvr"), project, tasks, &layers, true)?;
    Ok((clean, no_base, Kind::chosen(&layers)))
}

pub fn seen(home: &Path, project: &Path) -> Said<Seen> {
    said((|| {
        let (board, tasks) = door(home, project)?;
        let (clean, no_base, auto) = clean(home, project, &tasks)?;
        let all = tasks.list()?;
        let mut found = clean.scan(&all)?;
        found.kept.extend(no_base.map(|why| Kept { kind: None, why }));
        let overview = Overview::new(&found, &clean.report(&all)?, &auto);
        let working: Vec<String> = board.queue()?.iter().flat_map(|q| &q.jobs).map(|j| j.issue.clone()).collect();
        let spots = tidy::places(&clean.work.project, &all, &working, &tidy::hidden(&board)?);
        let name = clean.work.project.file_name().unwrap_or_default().to_string_lossy().into_owned();
        Ok(Seen { project: name, overview, found: found.items, spots, every: tidy::scheduled(&board)? })
    })())
}

/// Убирает то из `items`, что и сейчас мусор.
pub fn wipe(home: &Path, project: &Path, items: &[Item]) -> Said<Removed> {
    said((|| {
        let (_, tasks) = door(home, project)?;
        let (clean, ..) = clean(home, project, &tasks)?;
        clean.remove(items, &tasks.list()?, &|_| {})
    })())
}

/// «Убирать самой» у вида мусора.
pub fn auto(home: &Path, project: &Path, kind: Kind, on: bool) -> Said<()> {
    match settings::set(home, project, kind.key(), Some(Value::Bool(on)), false, false) {
        Ok(_) => Ok(()),
        Err(settings::No::Refused(why)) => Err(why),
        Err(settings::No::Weakens) => Err("настройка ослабляет проверки".into()),
    }
}

/// Отложенные задачи о местах; отдаёт их номера.
pub fn record(home: &Path, project: &Path, spots: &[Spot]) -> Said<Vec<String>> {
    said((|| {
        let (_, tasks) = door(home, project)?;
        spots.iter().map(|spot| tidy::record(&tasks, spot)).collect()
    })())
}

pub fn hide(home: &Path, project: &Path, spot: &Spot) -> Said<()> {
    said((|| tidy::hide(&door(home, project)?.0, spot))())
}

/// Платный поиск, как `bdvr tidy`; отдаёт его строки.
pub fn search(home: &Path, project: &Path) -> Said<Vec<String>> {
    said((|| {
        let (board, tasks) = door(home, project)?;
        let claude = Claude {
            account: claude::account_from_env(home),
            home: home.to_path_buf(),
            project: project.to_owned(),
            in_place: false,
            marks: None,
            session: Default::default(),
            away: Vec::new(),
        };
        let lines = std::cell::RefCell::new(Vec::new());
        tidy::up(&board, &tasks, &claude, &|line| lines.borrow_mut().push(line.to_owned()))?;
        Ok(lines.into_inner())
    })())
}

/// Сколько коммитов чужой ветки показать.
const COMMITS: &str = "-20";

/// Коммиты ветки, которых нет в открытой сейчас.
pub fn commits(project: &Path, branch: &str) -> Said<Vec<String>> {
    said((|| {
        let range = format!("HEAD..refs/heads/{branch}");
        let out = Command::new("git")
            .arg("-C")
            .arg(project)
            .args(["log", "--oneline", "--no-decorate", COMMITS, &range, "--"])
            .output()
            .context("git log")?;
        anyhow::ensure!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr).trim());
        Ok(String::from_utf8_lossy(&out.stdout).lines().map(str::to_owned).collect())
    })())
}

/// Открывает файл проекта в редакторе на строке.
pub fn open(home: &Path, project: &Path, path: &str, line: u32) -> Said<()> {
    diff::open_at(home, project, path, line).map_err(|refusal| format!("{refusal:?}"))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use bdvr::store::Store;

    use super::*;

    fn git(dir: &Path, args: &[&str]) {
        let name = ["-c", "user.name=t", "-c", "user.email=t@t"];
        assert!(Command::new("git").arg("-C").arg(dir).args(name).args(args).status().unwrap().success());
    }

    #[test]
    fn a_project_is_looked_over_and_its_places_leave_the_list() {
        let dir = std::env::temp_dir().join(format!("bdvr-clean-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let (home, at) = (dir.join("home"), dir.join("shop"));
        fs::create_dir_all(at.join("src")).unwrap();
        git(&at, &["init", "-q", "-b", "main"]);
        let body: String = (0..120).map(|i| format!("    call({i});\n")).collect();
        fs::write(at.join("src/cart.rs"), format!("fn total() {{\n{body}}}\n")).unwrap();
        let big: String = (0..1001).map(|i| format!("var v{i} = {i}\n")).collect();
        fs::write(at.join("src/big.go"), big).unwrap();
        git(&at, &["add", "src"]);
        git(&at, &["commit", "-qm", "0"]);
        git(&at, &["checkout", "-qb", "gifts"]);
        git(&at, &["commit", "-qm", "Карты", "--allow-empty"]);
        git(&at, &["checkout", "-q", "main"]);
        Store::create(&home.join(".config/bdvr"), &at, "shop", "Анна").unwrap();
        // Хранилище задач называет настройка проекта.
        let own = Some(Value::Text("own".into()));
        assert!(settings::set(&home, &at, "tasks.store", own, false, false).is_ok());

        let first = seen(&home, &at).unwrap();
        assert_eq!(first.project, "shop");
        assert_eq!(first.spots.len(), 2, "{:?}", first.spots);
        assert_eq!(record(&home, &at, &first.spots[..1]).unwrap().len(), 1);
        hide(&home, &at, &first.spots[1]).unwrap();
        assert!(seen(&home, &at).unwrap().spots.is_empty());
        let lines = commits(&at, "gifts").unwrap();
        assert!(lines.len() == 1 && lines[0].ends_with("Карты"), "{lines:?}");
        auto(&home, &at, Kind::Branches, true).unwrap();
        let heaps = seen(&home, &at).unwrap().overview.kinds;
        assert!(heaps.iter().any(|h| h.kind == Kind::Branches && h.auto));
        fs::remove_dir_all(&dir).unwrap();
    }
}
