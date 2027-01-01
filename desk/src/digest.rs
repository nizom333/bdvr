//! Экран «Итоги»: сводка за срок и то, что сейчас ждёт человека, с тем, чем это решается.

use std::path::Path;
use std::sync::Arc;

use anyhow::Result;
use bdvr::board::{Board, Demand};
use bdvr::digest::{self, Digest};
use bdvr::engine::{Engine, Parked, Queue, Why};
use bdvr::finish::Flaw;
use bdvr::kinds::Before;
use bdvr::work::{self, GIT, Work};
use bdvr::{decided, remote, report, words};
use jiff::{Timestamp, ZonedDateTime};

use crate::act::Act;
use crate::auto::existing;
use crate::diff;

#[derive(Clone, Default)]
pub struct Night {
    pub digest: Digest,
    /// Ждёт человека сейчас, какой бы срок ни смотрели.
    pub todo: Vec<Todo>,
}

#[derive(Clone)]
pub struct Todo {
    /// `None` — стоит вся очередь.
    pub issue: Option<String>,
    pub title: String,
    pub text: String,
    /// Готовые ответы на вопрос.
    pub options: Vec<String>,
    /// Примет ответ своими словами.
    pub answers: bool,
    /// Чем это делают в терминале.
    pub command: Option<String>,
    /// Главная кнопка.
    pub act: Option<(Does, Act)>,
    /// Мест, что прочитать до «Влить»: пока они есть, кнопки нет.
    pub unread: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Does {
    Land,
    /// Пустить остановленную перед этим шагом.
    Pass(Before),
    Retry,
    /// Свою работу сдать на проверку.
    Done,
    Resume,
}

/// Зовёт git: при открытии и после действия, не на кадре. Доску не заводит.
pub fn night(home: &Path, project: &Path, week: bool) -> Result<Night, String> {
    let read = || -> Result<Night> {
        let Some(board) = existing(home, project) else { return Ok(Night::default()) };
        let now = ZonedDateTime::now();
        let since = if week { digest::week_ago(&now)? } else { digest::since(None, &now)? };
        let running = board.running();
        let mut all = digest::collect(&board, since, now.timestamp(), running)?;
        // Как в `bdvr digest`: без согласованных настроек git команды из них не запускаются.
        let work = Work {
            agreed: Some(Arc::new(board.note(GIT)?.unwrap_or_default())),
            into: String::new(),
            base: None,
            build: Vec::new(),
            project: work::main_folder(project),
        };
        all.held.retain(|h| remote::waits(&work, &h.server, &h.branch).unwrap_or(true));
        decided::possible(&board, &work, &mut all.decided)?;
        all.decided.reverse();
        digest::lines(&board, &work, &mut all.merged)?;
        let todo = todo(home, project, &board, &all)?;
        Ok(Night { digest: all, todo })
    };
    read().map_err(crate::auto::words)
}

fn todo(home: &Path, project: &Path, board: &Board, all: &Digest) -> Result<Vec<Todo>> {
    let blank = |issue: Option<String>, title: String, text: String| Todo {
        issue,
        title,
        text,
        options: Vec::new(),
        answers: false,
        command: None,
        act: None,
        unread: 0,
    };
    let mut todo = Vec::new();
    let Some(queue) = board.queue()? else { return Ok(todo) };
    let demands = board.demands()?;
    // Уже сказанное очередь ещё не прочла: второй раз этого не просят.
    let told = |issue: &str| {
        demands.iter().any(|(_, d)| match d {
            Demand::Answer { issue: of, .. } | Demand::Retry { issue: of } | Demand::Check { issue: of } => of == issue,
            _ => false,
        })
    };
    let landing = digest::landing(board)?.filter(|l| l.awaits(&queue));
    if let Some(landing) = &landing
        && !demands.iter().any(|(_, d)| matches!(d, Demand::Resume { .. }))
    {
        let name = landing.name.clone();
        let title = board.note::<String>(&digest::title_note(&name))?.unwrap_or_else(|| name.clone());
        let mut one = blank(Some(name.clone()), title, landing.why.clone().unwrap_or_default());
        (one.unread, one.act) = consent(home, project, &name, None, Does::Land);
        todo.push(one);
    }
    for stuck in &all.stuck {
        match &stuck.issue {
            Some(issue) => {
                let Some(parked) = queue.parked(issue) else { continue };
                // Вернётся сама — не ждёт человека.
                if stuck.command.is_none() || told(issue) {
                    continue;
                }
                let mut one = blank(Some(issue.clone()), stuck.title.clone(), stuck.why.clone());
                one.command = stuck.command.clone();
                ask(home, project, board, &queue, parked, &mut one)?;
                todo.push(one);
            }
            // Очередь, что ждёт «Влить», уже названа первой строкой.
            None if landing.is_none() => {
                let mut one = blank(None, String::new(), stuck.why.clone());
                one.command = stuck.command.clone();
                one.act = (queue.pause.is_some() && board.running()).then_some((Does::Resume, Act::Resume));
                todo.push(one);
            }
            None => {}
        }
    }
    for held in &all.held {
        let mut one = blank(None, held.branch.clone(), held.places.join(", "));
        // Эту строку вставят в терминал, а git пускает в имя ветки `;` и `$`.
        one.command = (plain(&held.branch) && plain(&held.server)).then(|| held.command.clone());
        todo.push(one);
    }
    Ok(todo)
}

fn plain(name: &str) -> bool {
    name.chars().all(|c| c.is_alphanumeric() || "._/-@+".contains(c))
}

/// Что может человек с задачей `parked`.
fn ask(home: &Path, project: &Path, board: &Board, queue: &Queue, parked: &Parked, one: &mut Todo) -> Result<()> {
    let (issue, since) = (parked.issue.clone(), parked.since);
    let engine = Engine::new(queue.clone());
    one.answers = engine.takes_answer(&issue);
    match &parked.why {
        Why::Question { text } => {
            one.text = text.clone();
            if let Some(report) = board.note::<report::Report>(&report::note(&issue))? {
                one.options = report.options_for(text).to_vec();
            }
        }
        Why::Mine { .. } => {
            one.act = Some((Does::Done, Act::Submit { issue }));
        }
        Why::Check { flaw: Flaw::Held { before, .. }, .. } => {
            (one.unread, one.act) = consent(home, project, &issue, Some(since), Does::Pass(*before));
        }
        why => {
            // Там, где ждут согласия, повтор и есть согласие: его дают в инспекторе, прочитав, на что.
            if !why.consent() && engine.takes_retry(&issue) {
                one.act = Some((Does::Retry, Act::Retry { issue, since }));
            }
        }
    }
    Ok(())
}

/// Согласие даётся на прочитанное: пока отмеченные места не открыты, кнопки нет.
fn consent(
    home: &Path,
    project: &Path,
    issue: &str,
    since: Option<Timestamp>,
    does: Does,
) -> (usize, Option<(Does, Act)>) {
    // Изменения не прочитались — вслепую не вливают: остаётся «Посмотреть», там и сказано почему.
    let Ok(review) = diff::review(home, project, issue) else { return (0, None) };
    let unread = review.files.iter().filter(|f| f.place.is_some() && !f.read).count();
    let act = Act::Land { issue: issue.to_owned(), tip: review.tip, since };
    (unread, (unread == 0).then_some((does, act)))
}

/// То же, что печатает `bdvr digest`: это и сохраняют в файл.
pub fn text(digest: &Digest) -> String {
    words::digest(digest)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use bdvr::engine::Parked;
    use bdvr::forest::Target;

    use super::*;

    #[test]
    fn what_waits_for_a_person_is_named_once_and_leaves_when_said() {
        let home = std::env::temp_dir().join(format!("bdvr-digest-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        let project = home.join("shop");
        fs::create_dir_all(project.join(".bdvr")).expect("папка проекта");
        fs::write(project.join(".bdvr/config.json"), r#"{"tasks": {"store": "own"}}"#).expect("настройки");
        let git = std::process::Command::new("git").args(["init", "-q"]).current_dir(&project).status();
        assert!(git.expect("git").success());

        let empty = night(&home, &project, false).expect("пустая ночь");
        assert!(empty.todo.is_empty() && empty.digest.merged.is_empty());
        assert!(existing(&home, &project).is_none(), "чтение не заводит доску");

        bdvr::store::Store::create(&home.join(".config/bdvr"), &project, "shop", "тест").expect("хранилище");
        let board = crate::auto::made(&home, &project).expect("доска");
        let now = Timestamp::now();
        let mut queue = Queue::new(Target::Project, now);
        let parked = |issue: &str, why| Parked {
            issue: issue.into(),
            session: None,
            since: now,
            why,
            words: Default::default(),
        };
        queue.parked = vec![
            parked("shop-1", Why::Question { text: "Почтой?".into() }),
            parked("shop-2", Why::Mine { flaw: None }),
            parked("shop-3", Why::Ended),
            parked("shop-4", Why::Check { flaw: Flaw::Unreviewed, repeated: false }),
        ];
        board.save(&queue).expect("очередь");

        let rows = |week| {
            let night = night(&home, &project, week).expect("итоги");
            night.todo.into_iter().filter(|t| t.issue.is_some()).collect::<Vec<_>>()
        };
        let seen = rows(false);
        let said: Vec<_> = seen.iter().map(|t| (t.answers, t.act.as_ref().map(|(does, _)| *does))).collect();
        assert_eq!(said, [(true, None), (false, Some(Does::Done)), (false, Some(Does::Retry)), (true, None)]);
        assert!(plain("feature/x-1.2") && !plain("x;rm$HOME"), "в буфер — только безобидные имена");
        assert_eq!(seen[0].text, "Почтой?");
        assert_eq!(rows(true).len(), 4, "ждущее не зависит от срока");

        board.demand(&Demand::Answer { issue: "shop-1".into(), text: "да".into() }).expect("ответ");
        let left: Vec<_> = rows(false).into_iter().filter_map(|t| t.issue).collect();
        assert_eq!(left, ["shop-2", "shop-3", "shop-4"], "отвеченное второй раз не спрашивают");
        let _ = fs::remove_dir_all(&home);
    }
}
