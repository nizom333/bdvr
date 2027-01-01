//! «Поправить до очереди»: что мешает, находит `bdvr::check`; здесь чтение проекта и запись.

use std::path::Path;

use bdvr::board::Board;
use bdvr::check::{self, Fix};
use bdvr::forest::{self, Forest};
use bdvr::model::{Issue, Status};
use bdvr::store::Edit;
use bdvr::tasks::Door;
use bdvr::{compose, merge, places, rate, stale, watch};
use jiff::Timestamp;

use crate::act::{self, Refusal, Result};

/// Проверку зовут там, где очередь ещё не запускали: доска заводится при первой надобности.
fn board(home: &Path, project: &Path) -> Result<Board> {
    Ok(Board::open(&home.join(".config/bdvr"), project)?)
}

pub fn check(home: &Path, project: &Path) -> Result<Vec<Fix>> {
    let board = board(home, project)?;
    let forest = Forest::new(act::tasks(home, project, &board)?.list()?);
    let taken = merge::taken(&board)?;
    let (tracked, moved) = (places::tracked(project), places::renames(project));
    let mut out = check::fixes(&forest, &taken, &tracked, &moved, Timestamp::now());
    // Взятую сессия уже делает: её справка о признаках знает.
    let stale = stale::look(project, &forest, &stale::kept(&board)?).into_iter().filter(|s| !taken.contains(&s.id));
    out.extend(stale.map(|s| {
        let deferred = forest.get(&s.id).is_some_and(|is| is.status == Status::Deferred);
        Fix::Stale { id: s.id, signs: s.signs, deferred }
    }));
    Ok(out)
}

/// «Закрыть как дубль» по слову человека.
pub fn duplicate(home: &Path, project: &Path, board: &Board, issue: &str, of: &str) -> Result<()> {
    let (door, _) = free(home, project, board, issue)?;
    Ok(door.duplicate(issue, of)?)
}

/// Отмена «Закрыть как дубль»: связь снимается, статус возвращается прежний.
pub fn reopen(home: &Path, project: &Path, board: &Board, issue: &str, of: &str, deferred: bool) -> Result<()> {
    let door = act::tasks(home, project, board)?;
    let all = door.list()?;
    let find = |id: &str| all.iter().find(|is| is.id == id);
    let is = find(issue).ok_or_else(|| Refusal::ForeignTask { issue: issue.to_owned() })?;
    // Закрытую с тех пор иначе не открываем: это уже не наша отмена.
    let ours = is.dependencies.iter().any(|d| d.kind == "duplicates" && d.depends_on_id == of);
    if !is.closed() || !ours {
        return Err(Refusal::Changed { issue: issue.to_owned() });
    }
    // Эпик закрылся вместе с последней задачей — открывается с ней же.
    let mut parent = &is.parent;
    while let Some(epic) = find(parent).filter(|x| x.closed()) {
        door.reopen(&epic.id)?;
        parent = &epic.parent;
    }
    door.reopen(issue)?;
    door.unlink(issue, "duplicates", of)?;
    if deferred {
        door.defer(issue)?;
    }
    Ok(())
}

/// «Оставить».
pub fn keep(board: &Board, issue: &str, signs: &[String]) -> Result<()> {
    Ok(stale::keep(board, issue, signs)?)
}

/// Спрашивает дешёвую модель; в задачу ничего не пишет.
pub fn propose(home: &Path, project: &Path, issue: &str) -> Result<Vec<String>> {
    let board = board(home, project)?;
    let (_, is) = free(home, project, &board, issue)?;
    let claude = watch::queue_claude(&board, home, project);
    Ok(compose::criteria(&claude, &board, &is.title, &is.description)?)
}

/// Задача, которую ещё можно править: описание взятой сессия уже прочитала.
fn free(home: &Path, project: &Path, board: &Board, issue: &str) -> Result<(Door, Issue)> {
    let door = act::tasks(home, project, board)?;
    let is = door.list()?.into_iter().find(|is| is.id == issue);
    let is = is.ok_or_else(|| Refusal::ForeignTask { issue: issue.to_owned() })?;
    if is.closed() || merge::taken(board)?.contains(issue) {
        return Err(Refusal::Held { issue: issue.to_owned() });
    }
    Ok((door, is))
}

pub fn write(home: &Path, project: &Path, board: &Board, issue: &str, criteria: &[String]) -> Result<()> {
    let (door, is) = free(home, project, board, issue)?;
    // Пока человек читал предложенное, критерии могли появиться: чужие не затираются.
    if !rate::unspecified(&is) || criteria.is_empty() {
        return Err(Refusal::Changed { issue: issue.to_owned() });
    }
    let lines: Vec<String> = criteria.iter().map(|c| format!("- [ ] {c}")).collect();
    Ok(door.edit(issue, &Edit { acceptance: Some(&lines.join("\n")), ..Edit::default() })?)
}

pub fn repath(home: &Path, project: &Path, board: &Board, issue: &str, from: &str) -> Result<()> {
    let (door, is) = free(home, project, board, issue)?;
    let moved = places::renames(project);
    let description = forest::repoint(&is.description, from, moved.get(from).map(String::as_str));
    if description == is.description {
        return Err(Refusal::Changed { issue: issue.to_owned() });
    }
    Ok(door.rewrite(issue, &description, None, &[], &[])?)
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use bdvr::store::{New, Store};

    use super::*;
    use crate::act::{Act, perform};

    #[test]
    fn a_fix_writes_what_was_shown_and_only_once() {
        let home = std::env::temp_dir().join(format!("bdvr-fixes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let project = home.join("shop");
        std::fs::create_dir_all(&project).expect("папка проекта");
        std::fs::create_dir_all(home.join(".config/bdvr")).expect("настройки");
        std::fs::write(home.join(".config/bdvr/config.json"), r#"{"tasks":{"store":"own"}}"#).expect("настройки");
        let git = |args: &[&str]| {
            let as_test = ["-c", "user.name=t", "-c", "user.email=t@t"];
            let done = Command::new("git").arg("-C").arg(&project).args(as_test).args(args).status();
            assert!(done.expect("git").success());
        };
        git(&["init", "-q"]);
        std::fs::write(project.join("old.rs"), "fn main() {}\n").expect("файл");
        git(&["add", "-A"]);
        git(&["commit", "-qm", "1"]);
        git(&["mv", "old.rs", "new.rs"]);
        git(&["commit", "-qm", "2"]);
        Store::create(&home.join(".config/bdvr"), &project, "shop", "t").expect("хранилище");
        let door = Door::of(&home, &project).expect("дверь");
        let description = "## Where to look\n- `old.rs`";
        let id = door.create(&New { title: "Подсказки", description, ..New::default() }).expect("задача");
        let task = || door.list().expect("задачи").into_iter().find(|i| i.id == id).expect("задача");

        let found = check(&home, &project).expect("проверка");
        let path = Fix::Path { id: id.clone(), from: "old.rs".into(), to: Some("new.rs".into()) };
        assert_eq!(found, [Fix::Criteria { id: id.clone() }, path]);

        let criteria = Act::Criteria { issue: id.clone(), criteria: vec!["видно".into()] };
        perform(&home, &project, criteria).expect("записать");
        let from = "old.rs".to_owned();
        perform(&home, &project, Act::Path { issue: id.clone(), from: from.clone() }).expect("исправить");
        assert_eq!(task().acceptance_criteria, "- [ ] видно");
        assert_eq!(task().description, "## Where to look\n- `new.rs`");
        assert_eq!(check(&home, &project).expect("проверка"), []);

        let changed = Refusal::Changed { issue: id.clone() };
        let again = Act::Criteria { issue: id.clone(), criteria: vec!["другое".into()] };
        assert_eq!(perform(&home, &project, again).expect_err("отказ"), changed);
        assert_eq!(perform(&home, &project, Act::Path { issue: id.clone(), from }).expect_err("отказ"), changed);
    }

    #[test]
    fn closing_as_a_duplicate_is_taken_back_whole() {
        let home = std::env::temp_dir().join(format!("bdvr-dup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let project = home.join("shop");
        std::fs::create_dir_all(&project).expect("папка проекта");
        std::fs::create_dir_all(home.join(".config/bdvr")).expect("настройки");
        std::fs::write(home.join(".config/bdvr/config.json"), r#"{"tasks":{"store":"own"}}"#).expect("настройки");
        let git = Command::new("git").arg("-C").arg(&project).args(["init", "-q"]).status();
        assert!(git.expect("git").success());
        Store::create(&home.join(".config/bdvr"), &project, "shop", "t").expect("хранилище");
        let door = Door::of(&home, &project).expect("дверь");
        let new = |title: &'static str, parent: &str, kind: &'static str| {
            let links: &[(&str, &str)] = if parent.is_empty() { &[] } else { &[("parent-child", parent)] };
            door.create(&New { title, links, issue_type: kind, ..New::default() }).expect("задача")
        };
        let of = new("Поиск", "", "task");
        let epic = new("Эпик", "", "epic");
        let id = new("Поиск снова", &epic, "task");
        door.defer(&id).expect("отложить");
        // Как в окне: карточка есть только после проверки.
        check(&home, &project).expect("проверка");
        let status = |id: &str| door.list().expect("задачи").into_iter().find(|i| i.id == id).expect("задача").status;

        let close = Act::Duplicate { issue: id.clone(), of: of.clone(), deferred: true };
        perform(&home, &project, close).expect("закрыть");
        assert_eq!((status(&id), status(&epic)), (Status::Closed, Status::Closed));

        let back = Act::Reopen { issue: id.clone(), of: of.clone(), deferred: true };
        perform(&home, &project, back.clone()).expect("отменить");
        assert_eq!((status(&id), status(&epic)), (Status::Deferred, Status::Open));
        let links = door.list().expect("задачи").into_iter().find(|i| i.id == id).expect("задача").dependencies;
        assert!(links.iter().all(|d| d.kind != "duplicates"), "{links:?}");
        // Открытую снова повторная отмена не трогает.
        let changed = Refusal::Changed { issue: id.clone() };
        assert_eq!(perform(&home, &project, back).expect_err("отказ"), changed);
    }
}
