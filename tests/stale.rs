use std::collections::{BTreeSet, HashMap};

use bdvr::forest::Forest;
use bdvr::model::Issue;
use bdvr::stale::{Kept, Repo, Sign, find};
use serde_json::{Value, json};

fn issue(id: &str, title: &str, created: &str) -> Value {
    let created = format!("2026-{created}T00:00:00Z");
    json!({"id": id, "title": title, "description": "", "status": "open", "priority": 2, "created_at": created})
}

fn closed(mut issue: Value, at: &str) -> Value {
    issue["status"] = "closed".into();
    issue["closed_at"] = format!("2026-{at}T00:00:00Z").into();
    issue
}

fn with(mut issue: Value, key: &str, value: Value) -> Value {
    issue[key] = value;
    issue
}

fn forest(issues: Vec<Value>) -> Forest {
    let issues: Vec<Issue> = serde_json::from_value(Value::Array(issues)).expect("задачи");
    Forest::new(issues)
}

fn signs(forest: &Forest, repo: &Repo, kept: &Kept) -> Vec<(String, Vec<String>)> {
    find(forest, repo, kept).into_iter().map(|s| (s.id, s.signs.iter().map(Sign::key).collect())).collect()
}

fn files(names: &[&str]) -> Repo<'static> {
    Repo { tracked: names.iter().map(|&n| n.to_owned()).collect(), ..Repo::default() }
}

fn deleted(gone: &[&str], tracked: &[&str]) -> Repo<'static> {
    Repo { deleted: gone.iter().map(|&n| n.to_owned()).collect(), ..files(tracked) }
}

const LOOK: &str = "## Where to look\n- `src/mail.rs`";

fn one(id: &str, keys: &[&str]) -> (String, Vec<String>) {
    (id.to_owned(), keys.iter().map(|&k| k.to_owned()).collect())
}

#[test]
fn a_task_like_one_closed_after_it_was_written_is_named() {
    let f = forest(vec![
        issue("a", "Письмо о сбросе пароля", "01-10"),
        closed(issue("b", "Письмо для сброса пароля клиента", "01-01"), "02-01"),
        // Записана после закрытия похожей: автор о ней знал.
        issue("c", "Экран выгрузки отчёта склада", "03-01"),
        closed(issue("d", "Экран выгрузки отчёта продаж", "01-01"), "02-01"),
    ]);
    assert_eq!(signs(&f, &files(&[]), &Kept::new()), [one("a", &["closed b"])]);
}

#[test]
fn a_file_the_closed_task_changed_is_named_with_it() {
    let f = forest(vec![
        with(issue("a", "Письмо о сбросе пароля", "01-10"), "description", LOOK.into()),
        closed(issue("b", "Письмо о смене пароля", "01-01"), "02-01"),
    ]);
    let changed = HashMap::from([("b", BTreeSet::from(["src/mail.rs".to_owned()]))]);
    let repo = Repo { changed, ..files(&["src/mail.rs"]) };
    let found = find(&f, &repo, &Kept::new());
    let [Sign::Closed { file, .. }] = &found[0].signs[..] else { panic!("{found:?}") };
    assert_eq!(file.as_deref(), Some("src/mail.rs"));
}

#[test]
fn of_two_open_alike_tasks_only_the_older_is_named() {
    let f = forest(vec![
        issue("a", "Письмо о сбросе пароля", "01-10"),
        with(issue("b", "Письмо о смене пароля", "02-01"), "status", "deferred".into()),
    ]);
    assert_eq!(signs(&f, &files(&[]), &Kept::new()), [one("a", &["twin b"])]);
}

#[test]
fn linked_tasks_epics_and_duplicates_are_not_alike() {
    let link = |on: &str, kind: &str| json!([{"issue_id": "z", "depends_on_id": on, "type": kind}]);
    let f = forest(vec![
        issue("a", "Письмо о сбросе пароля", "01-10"),
        with(issue("b", "Письмо о сбросе пароля", "02-01"), "dependencies", link("a", "blocks")),
        with(issue("e", "Письмо о сбросе пароля", "02-01"), "issue_type", "epic".into()),
        with(closed(issue("d", "Письмо о сбросе пароля", "01-01"), "03-01"), "dependencies", link("x", "duplicates")),
    ]);
    assert_eq!(signs(&f, &files(&[]), &Kept::new()), []);
}

#[test]
fn a_deleted_file_is_named_but_not_one_git_never_had() {
    let look = "## Where to look\n- `src/gone.rs`, `src/later.rs`, `new:src/made.rs`, `src/mail.rs`";
    let f = forest(vec![with(issue("a", "Поиск", "01-10"), "description", look.into())]);
    let repo = deleted(&["src/gone.rs", "src/made.rs"], &["src/mail.rs"]);
    assert_eq!(signs(&f, &repo, &Kept::new()), [one("a", &["gone src/gone.rs"])]);
}

#[test]
fn a_kept_task_is_silent_until_a_new_sign_appears() {
    let f = forest(vec![
        with(issue("a", "Письмо о сбросе пароля", "01-10"), "description", LOOK.into()),
        closed(issue("b", "Письмо о смене пароля", "01-01"), "02-01"),
    ]);
    let kept = Kept::from([("a".to_owned(), BTreeSet::from(["closed b".to_owned()]))]);
    assert_eq!(signs(&f, &files(&["src/mail.rs"]), &kept), []);
    // Файл пропал — это новое: называется всё.
    assert_eq!(
        signs(&f, &deleted(&["src/mail.rs"], &["src/other.rs"]), &kept),
        [one("a", &["closed b", "gone src/mail.rs"])]
    );
}
