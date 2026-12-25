//! Поручения страницы очереди: те же и теми же значениями, что с экрана терминала.

use std::path::Path;

use anyhow::{Context, Result, ensure};
use bdvr::board::{Board, Demand};
use bdvr::engine::Engine;
use bdvr::{how, tab, watch, words};
use serde::Deserialize;

/// Что странице позволено просить: остального очередь от окна не услышит.
#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Act {
    Pause,
    Resume,
    Answer { issue: String, text: String },
}

fn board(home: &Path, project: &Path) -> Result<Board> {
    let root = home.join(".config/bdvr");
    // `open` завёл бы доску и там, где её не было.
    ensure!(Board::place(&root, project).join("board.db").is_file(), "у проекта нет очереди");
    Board::open(&root, project)
}

pub fn perform(home: &Path, project: &Path, act: Act) -> Result<()> {
    let board = board(home, project)?;
    let queue = board.queue()?.context("очереди нет")?;
    let resume = || words::at_project("bdvr resume", project);
    let demand = match act {
        Act::Pause => {
            ensure!(board.running(), "очередь и так стоит");
            Demand::Pause
        }
        Act::Resume => {
            ensure!(board.running(), "очередь никто не ведёт, продолжить: {}", resume());
            // Как клавиша экрана: новые настройки доходят до идущей очереди.
            let (revised, _) = how::reload(&board, home, project, None)?;
            let how = revised.map(|(how, _)| how);
            let week_limit = how.as_ref().map(|h| h.week_limit);
            let patience = how.as_ref().map(|h| h.patience);
            let accept = how.as_ref().is_some_and(|h| h.accepts());
            let (parallel, ask) = (how.as_ref().map(|h| h.parallel), how.map(|h| h.ask));
            Demand::Resume { parallel, ask, week_limit, patience, budget: None, day_budget: None, accept }
        }
        Act::Answer { issue, text } => {
            let text = text.trim().to_owned();
            ensure!(!text.is_empty(), "пустой ответ не отправляется");
            let queued = queue.job(&issue).is_some() || queue.parked(&issue).is_some() || queue.done.contains(&issue);
            ensure!(queued, "{issue}: такой задачи нет в очереди проекта");
            ensure!(Engine::new(queue).takes_answer(&issue), "{issue} ни о чём не спрашивает: ответ не передан");
            let waits = board.demands()?;
            let told = waits.iter().any(|(_, d)| matches!(d, Demand::Answer { issue: of, .. } if *of == issue));
            ensure!(!told, "{issue}: ответ уже передан");
            Demand::Answer { issue, text }
        }
    };
    board.demand(&demand)
}

/// Строка для буфера: сессия — как клавиша `Y` на экране терминала, без неё — продолжить очередь.
pub fn command(home: &Path, project: &Path, session: Option<&str>) -> Result<String> {
    let Some(session) = session else { return Ok(words::at_project("bdvr resume", project)) };
    // Строку вставят в оболочку.
    ensure!(session.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'), "это не сессия: {session}");
    let account = watch::queue_claude(&board(home, project)?, home, project).of(session).account;
    Ok(tab::line(account.as_deref(), project, session))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use bdvr::engine::{Parked, Queue, Why, Words};
    use bdvr::forest::Target;
    use jiff::Timestamp;

    use super::*;

    /// Свой дом с доской проекта, где `a` спрашивает.
    fn stand(name: &str) -> (PathBuf, PathBuf, Board) {
        let home = std::env::temp_dir().join(format!("bdvr-act-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let project = home.join("shop");
        std::fs::create_dir_all(&project).expect("папка проекта");
        let board = Board::open(&home.join(".config/bdvr"), &project).expect("доска");
        let mut queue = Queue::new(Target::Project, Timestamp::UNIX_EPOCH);
        let why = Why::Question { text: "Синий?".into() };
        let since = Timestamp::UNIX_EPOCH;
        queue.parked.push(Parked { issue: "a".into(), session: None, since, why, words: Words::GoOn });
        board.save(&queue).expect("очередь");
        (home, project, board)
    }

    fn demands(board: &Board) -> Vec<Demand> {
        board.demands().expect("поручения").into_iter().map(|(_, d)| d).collect()
    }

    fn answer(issue: &str, text: &str) -> Act {
        Act::Answer { issue: issue.into(), text: text.into() }
    }

    fn refusal(home: &Path, project: &Path, act: Act) -> String {
        perform(home, project, act).expect_err("отказ").to_string()
    }

    #[test]
    fn an_answer_lies_on_the_board_once_even_with_nobody_leading() {
        let (home, project, board) = stand("answer");

        perform(&home, &project, answer("a", "  синий \n")).expect("ответ");

        let told = [Demand::Answer { issue: "a".into(), text: "синий".into() }];
        assert_eq!(demands(&board), told);
        assert!(refusal(&home, &project, answer("a", "зелёный")).contains("уже передан"));
        assert_eq!(demands(&board), told);
    }

    #[test]
    fn empty_and_foreign_answers_are_refused_and_the_board_stays() {
        let (home, project, board) = stand("refused");

        assert!(refusal(&home, &project, answer("a", " \n")).contains("пустой"));
        assert!(refusal(&home, &project, answer("чужая", "да")).contains("нет в очереди проекта"));
        assert!(refusal(&home, &home.join("bank"), answer("a", "да")).contains("нет очереди"));
        assert_eq!(demands(&board), []);
        assert!(!Board::place(&home.join(".config/bdvr"), &home.join("bank")).exists());
    }

    #[test]
    fn pause_and_resume_go_to_a_led_queue_only() {
        let (home, project, board) = stand("pause");
        assert!(refusal(&home, &project, Act::Pause).contains("стоит"));
        assert!(refusal(&home, &project, Act::Resume).contains("resume"));
        let _led = Board::hold(board.dir()).expect("замок очереди");

        perform(&home, &project, Act::Pause).expect("пауза");
        perform(&home, &project, Act::Resume).expect("дальше");

        // Настроек запуска на доске нет: как и экран, ничего не меняет.
        let resume = Demand::Resume {
            parallel: None,
            ask: None,
            week_limit: None,
            patience: None,
            budget: None,
            day_budget: None,
            accept: false,
        };
        assert_eq!(demands(&board), [Demand::Pause, resume]);
    }

    #[test]
    fn the_page_cannot_ask_for_anything_else() {
        for other in [r#"{"do":"stop"}"#, r#"{"do":"drop","issue":"a"}"#, r#"{"do":"check","issue":"a"}"#] {
            assert!(serde_json::from_str::<Act>(other).is_err(), "{other}");
        }
    }

    #[test]
    fn the_copied_line_is_the_one_of_the_terminal_screen() {
        let (home, project, _board) = stand("copy");

        let line = command(&home, &project, Some("ab12")).expect("строка");

        assert_eq!(line, tab::line(None, &project, "ab12"));
        assert_eq!(command(&home, &project, None).expect("строка"), words::at_project("bdvr resume", &project));
        assert!(command(&home, &project, Some("a; rm -rf /")).is_err());
    }
}
