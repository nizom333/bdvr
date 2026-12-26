//! Выходы из непройденной проверки, что пишут вне очереди: убрать критерий.

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use bdvr::accept;
use bdvr::board::Board;
use bdvr::engine::{Parked, Queue, Why, Words};
use bdvr::exits;
use bdvr::finish::Flaw;
use bdvr::forest::Target;
use bdvr::store::{New, Store};
use bdvr::tasks::{Door, Kind};
use jiff::Timestamp;

const RETRY: &str = "повтор через 5 минут";
const SENT: &str = "письмо с чеком уходит";

struct Stand {
    root: PathBuf,
    project: PathBuf,
    board: Board,
    tasks: Door,
    issue: String,
}

/// Задача с двумя критериями и двумя проверками, стоящая на приёмке с провалом `failed`.
fn stand(name: &str, failed: &[&str]) -> Stand {
    let home = std::env::temp_dir().join(format!("bdvr-exits-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&home);
    let project = home.join("shop");
    fs::create_dir_all(&project).unwrap();
    let git = std::process::Command::new("git").args(["init", "-q"]).current_dir(&project).status().unwrap();
    assert!(git.success());
    Store::create(&home.join(".config/bdvr"), &project, "shop", "Анна").unwrap();
    let tasks = Door::named(Kind::Own, &home, &project);
    let description = format!("Чек.\n\n- [ ] {RETRY}\n- [ ] {SENT}");
    let issue = tasks.create(&New { title: "Письмо с чеком", description: &description, ..New::default() }).unwrap();
    let root = accept::root(&home);
    for (name, what) in [("retry", RETRY), ("sent", SENT)] {
        accept::add(&root, &project, &issue, Some(name), what, "exit 1", &project, Duration::from_secs(10)).unwrap();
    }
    let board = Board::open(&home.join(".config/bdvr"), &project).unwrap();
    let sealed = accept::prints(&accept::list(&root, &project, &issue).unwrap());
    board.put(&accept::sealed_note(&issue), &Some(sealed)).unwrap();
    let what = failed.iter().map(|what| format!("- {what}\nassert failed")).collect::<Vec<_>>().join("\n");
    let why = Why::Check { flaw: Flaw::Accept { what, both: String::new() }, repeated: false };
    let mut queue = Queue::new(Target::Project, Timestamp::UNIX_EPOCH);
    let since = Timestamp::UNIX_EPOCH;
    queue.parked.push(Parked { issue: issue.clone(), session: Some("qa".into()), since, why, words: Words::GoOn });
    board.save(&queue).unwrap();
    Stand { root, project, board, tasks, issue }
}

impl Stand {
    fn drop_it(&self, why: Option<&str>) -> anyhow::Result<String> {
        exits::drop_criterion(&self.root, &self.project, &self.board, &self.tasks, &self.issue, why)
    }

    fn checks(&self) -> Vec<String> {
        accept::list(&self.root, &self.project, &self.issue).unwrap().into_iter().map(|c| c.name).collect()
    }
}

#[test]
fn the_failed_criterion_leaves_the_task_with_who_and_why_and_the_rest_stay() {
    let s = stand("drop", &[RETRY]);
    assert_eq!(s.drop_it(Some("почта лежит редко")).unwrap(), RETRY);
    assert_eq!(s.checks(), ["sent"]);
    let is = s.tasks.list().unwrap().into_iter().find(|is| is.id == s.issue).unwrap();
    assert!(!is.description.contains(RETRY) && is.description.contains(&format!("- [ ] {SENT}")), "{is:?}");
    assert!(is.notes.contains(&format!("критерий убран: «{RETRY}»")), "{}", is.notes);
    assert!(is.notes.contains("почта лежит редко") && is.notes.contains("Убрал "), "{}", is.notes);
    // Очередь сверит оставшееся с тем, что запомнила, и правкой это не сочтёт.
    let sealed: Option<accept::Prints> = s.board.note(&accept::sealed_note(&s.issue)).unwrap().unwrap();
    let now = accept::prints(&accept::list(&s.root, &s.project, &s.issue).unwrap());
    assert!(accept::differ(&sealed.unwrap(), &now).is_empty());
    assert!(s.drop_it(None).is_err(), "второй раз убирать нечего");
    assert_eq!(s.checks(), ["sent"]);
}

#[test]
fn with_two_failed_criteria_there_is_no_one_to_drop() {
    let s = stand("two", &[RETRY, SENT]);
    assert!(s.drop_it(None).is_err());
    assert_eq!(s.checks(), ["retry", "sent"]);
}
