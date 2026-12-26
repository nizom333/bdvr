//! «Поправить до очереди»: что мешает, находит `bdvr::check`; здесь чтение проекта и запись.

use std::path::Path;

use bdvr::board::Board;
use bdvr::check::{self, Fix};
use bdvr::forest::{self, Forest};
use bdvr::model::Issue;
use bdvr::store::Edit;
use bdvr::tasks::Door;
use bdvr::{compose, merge, places, rate, watch};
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
    Ok(check::fixes(&forest, &taken, &tracked, &moved, Timestamp::now()))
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
}
