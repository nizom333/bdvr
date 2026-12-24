use bdvr::forest::Forest;
use bdvr::handoff::{heirs, note, summary};
use bdvr::model::Issue;

#[test]
fn the_note_is_one_line_and_points_to_the_details() {
    let report = "Готово.\n\n## Why\n- токен берём из настроек, а не из кода.\n- второе\n## Changed\n- бот\n";
    let files: Vec<String> = (1..=14).map(|i| format!("f{i}.php")).collect();
    assert_eq!(
        note("p-1", "Бот\n исполнителей", report, &files).unwrap(),
        "Done in p-1 (Бот исполнителей): токен берём из настроек, а не из кода. \
         Files: f1.php, f2.php, f3.php and 11 more. Details: `bdvr log p-1`"
    );
    assert_eq!(summary("## Changed\n\n- бот: токен\n- тесты").as_deref(), Some("бот: токен"), "старый отчёт");
    assert_eq!(summary("## Why\n## Verified\n- всё"), None);
    let long = summary(&format!("## Why\n- {}", "я".repeat(500))).unwrap();
    assert_eq!(long.chars().count(), 201);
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
