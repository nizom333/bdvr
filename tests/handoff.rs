use bdvr::forest::Forest;
use bdvr::handoff::{changed, heirs, note};
use bdvr::model::Issue;

#[test]
fn the_note_says_what_was_done_and_where() {
    let report = "Готово.\n\n## Changed\n- Бот исполнителей: токен и включение\n- **Тесты**: `BotTest`\n\n- третье\n- четвёртое\n## Verified\n- всё";
    assert_eq!(changed(report), ["Бот исполнителей: токен и включение", "**Тесты**: `BotTest`", "третье"]);
    let files: Vec<String> = (1..=14).map(|i| format!("f{i}.php")).collect();
    let n = note("p-1", "Бот\n исполнителей", report, &files).unwrap();
    assert!(n.starts_with("Done in p-1 (Бот исполнителей): Бот исполнителей: токен и включение; "), "{n}");
    assert!(n.ends_with("f11.php, f12.php and 2 more"), "{n}");
    assert_eq!(note("p-1", "x", "READY", &[]), None, "сказать нечего — не пишем");
}

#[test]
fn the_note_goes_to_waiting_tasks_or_else_to_the_epic() {
    let all = r#"[{"id":"p-1","issue_type":"epic","status":"open"},
{"id":"p-1.1","parent":"p-1","status":"closed"},
{"id":"p-1.2","parent":"p-1","status":"open","dependencies":[{"issue_id":"p-1.2","depends_on_id":"p-1.1","type":"blocks"}]},
{"id":"p-1.3","parent":"p-1","status":"closed","dependencies":[{"issue_id":"p-1.3","depends_on_id":"p-1.1","type":"blocks"}]},
{"id":"p-1.4","parent":"p-1","status":"closed"}]"#;
    let f = Forest::new(serde_json::from_str::<Vec<Issue>>(all).unwrap());
    assert_eq!(heirs(&f, "p-1.1"), ["p-1.2"], "закрытым не пишем");
    assert_eq!(heirs(&f, "p-1.4"), ["p-1"]);
    assert!(heirs(&f, "p-1").is_empty());
}
