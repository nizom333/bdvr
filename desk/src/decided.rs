//! Вкладка «Решила сама»: решения очереди с их возвратами и отклонённые предложения.

use std::path::Path;
use std::sync::Arc;

use anyhow::Result;
use bdvr::advice::{self, Advice, Kept};
use bdvr::board::Board;
use bdvr::decided::{self, Back, Shown, What};
use bdvr::work::{self, GIT, Work};
use bdvr::{digest, flaky, undo};
use jiff::ZonedDateTime;

use crate::act::{self, Act, Refusal};
use crate::auto::{existing, made, words};

#[derive(Clone, Debug, Default)]
pub struct Log {
    /// С прошлого вечера, свежие сверху.
    pub decided: Vec<Shown>,
    pub kept: Vec<Kept>,
}

/// Зовёт git по разу на задачу: при открытии и после возврата, не на кадре. Доску не заводит.
pub fn log(home: &Path, project: &Path) -> Result<Log, String> {
    let read = || -> Result<Log> {
        let Some(board) = existing(home, project) else { return Ok(Log::default()) };
        Ok(Log { decided: recent(&board, project)?, kept: advice::kept(&board)? })
    };
    read().map_err(words)
}

fn recent(board: &Board, project: &Path) -> Result<Vec<Shown>> {
    let now = ZonedDateTime::now();
    let mut all = decided::list(board, digest::since(None, &now)?, now.timestamp())?;
    // Без согласованных настроек git откат не предлагают: слияние в памяти запустило бы команды из них.
    let agreed = Some(Arc::new(board.note(GIT)?.unwrap_or_default()));
    let project = work::main_folder(project);
    let work = Work { project, into: String::new(), base: None, agreed, build: Vec::new() };
    decided::possible(board, &work, &mut all)?;
    all.reverse();
    Ok(all)
}

/// Делает возврат решения. Откаты эпика идут по порядку до первого отказа. `answer` — новый ответ агенту.
pub fn back(home: &Path, project: &Path, backs: &[Back], answer: &str) -> act::Result<()> {
    let project = work::main_folder(project);
    for back in backs {
        match back.what {
            What::Revert => {
                let tasks = act::tasks(home, &project, &made(home, &project)?)?;
                let (root, base) = (home.join(".config/bdvr"), back.base.as_deref());
                // Ход отката пишется и в ленту очереди; здесь нужен только исход.
                if let Some(text) = undo::task(&root, home, &project, &tasks, &back.issue, base, &|_| {})? {
                    return Err(Refusal::Other { text });
                }
            }
            What::Flaky => {
                let board = made(home, &project)?;
                flaky::file(&board, &act::tasks(home, &project, &board)?, &back.issue)?;
            }
            What::Answer => {
                let answer = Act::Answer { issue: back.issue.clone(), text: answer.to_owned() };
                act::perform(home, &project, answer)?;
            }
        }
    }
    Ok(())
}

/// «Оставить как есть». Отдаёт все отклонённые.
pub fn keep(home: &Path, project: &Path, one: &Advice) -> Result<Vec<Kept>, String> {
    let write = || -> Result<Vec<Kept>> {
        let board = made(home, project)?;
        advice::keep(&board, one)?;
        advice::kept(&board)
    };
    write().map_err(words)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use bdvr::decided::{Case, Decided, What};
    use bdvr::engine::{Parked, Queue, Why, Words};
    use bdvr::forest::Target;

    use super::*;

    #[test]
    fn a_decision_on_disk_is_listed_and_its_answer_is_sent_once() {
        let home = std::env::temp_dir().join(format!("bdvr-desk-decided-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        let project = home.join("shop");
        fs::create_dir_all(&project).unwrap();
        assert!(log(&home, &project).unwrap().decided.is_empty(), "без доски пусто");
        assert!(!home.join(".config/bdvr").exists(), "чтение доску не заводит");

        let board = made(&home, &project).unwrap();
        let now = jiff::Timestamp::now();
        let case = Case::Answered { question: "цвет?".into(), advised: None, asked: now, waited: 1800 };
        bdvr::decided::add(&board, Decided { at: now, issue: Some("t-1".into()), case }).unwrap();
        let mut queue = Queue::new(Target::Project, now);
        let why = Why::Question { text: "а размер?".into() };
        queue.parked = vec![Parked { issue: "t-1".into(), session: None, since: now, why, words: Words::default() }];
        board.save(&queue).unwrap();

        let offered = log(&home, &project).unwrap().decided.remove(0).back;
        assert_eq!(offered.iter().map(|b| b.what).collect::<Vec<_>>(), [What::Answer]);
        back(&home, &project, &offered, "синий").unwrap();
        assert!(log(&home, &project).unwrap().decided[0].back.is_empty());
        assert!(matches!(back(&home, &project, &offered, "синий"), Err(Refusal::AlreadyTold { .. })));
        let _ = fs::remove_dir_all(&home);
    }
}
