use bdvr::forest::{Forest, Hold};
use bdvr::model::Issue;
use bdvr::tree::{self, View};

fn forest() -> Forest {
    let all = r#"[
{"id":"p-10","title":"Оплата","issue_type":"epic","status":"open"},
{"id":"p-10.1","title":"Схема","parent":"p-10","status":"closed"},
{"id":"p-10.2","title":"API карт","parent":"p-10","status":"open",
 "dependencies":[{"issue_id":"p-10.2","depends_on_id":"p-10.1","type":"blocks"}]},
{"id":"p-10.10","title":"Экран","parent":"p-10","status":"open",
 "dependencies":[{"issue_id":"p-10.10","depends_on_id":"p-10.2","type":"blocks"}]},
{"id":"p-2","title":"Отложенный эпик","issue_type":"epic","status":"deferred"},
{"id":"p-2.1","title":"Внутри отложенного","parent":"p-2","status":"open"},
{"id":"p-3","title":"Старое","status":"closed"}
]"#;
    Forest::new(serde_json::from_str::<Vec<Issue>>(all).unwrap())
}

fn ids(view: &View) -> Vec<String> {
    tree::rows(&forest(), view).iter().map(|n| format!("{}{}", "  ".repeat(n.depth), n.id)).collect()
}

#[test]
fn epics_open_on_demand_and_closed_stay_hidden() {
    let mut view = View::default();
    assert_eq!(ids(&view), ["p-2", "p-10"], "числа по порядку, закрытого нет");
    view.open.insert("p-10".into());
    assert_eq!(ids(&view), ["p-2", "p-10", "  p-10.2", "  p-10.10"]);
    view.closed = true;
    assert_eq!(ids(&view), ["p-2", "p-3", "p-10", "  p-10.1", "  p-10.2", "  p-10.10"]);
}

#[test]
fn a_filter_shows_what_it_found_with_its_epic() {
    let view = View { find: "экран".into(), ..View::default() };
    let rows = tree::rows(&forest(), &view);
    assert_eq!(rows.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(), ["p-10", "p-10.10"]);
    assert!(rows[0].open, "найденное видно без раскрытия");
    let ready = View { ready: true, ..View::default() };
    assert_eq!(ids(&ready), ["p-10", "  p-10.2"], "готова одна: блокер закрыт");
}

#[test]
fn tells_why_the_queue_does_not_take_a_task() {
    let f = forest();
    assert_eq!(f.hold("p-10.2"), None);
    assert_eq!(f.hold("p-10.10"), Some(Hold::Waits("p-10.2".into())));
    assert_eq!(f.hold("p-2.1"), Some(Hold::Deferred(Some("p-2".into()))));
    assert_eq!(f.hold("p-10"), Some(Hold::Container));
    assert_eq!(f.hold("p-3"), Some(Hold::Closed));
    assert_eq!(bdvr::words::hold(&f.hold("p-2.1").unwrap()), "лежит в отложенном p-2");
    assert_eq!(f.blocks("p-10.2"), ["p-10.10"]);
}

#[test]
fn groups_gather_tasks_from_different_epics_and_the_rest_goes_last() {
    let all = r#"[
{"id":"p-1","title":"Оплата","issue_type":"epic","status":"open"},
{"id":"p-1.1","title":"Схема","parent":"p-1","status":"open","labels":["group:rel"]},
{"id":"p-1.2","title":"API","parent":"p-1","status":"open"},
{"id":"p-2","title":"Вход","issue_type":"epic","status":"open"},
{"id":"p-2.1","title":"Форма","parent":"p-2","status":"open","labels":["group:rel","group:ui"]},
{"id":"p-2.2","title":"Старое","parent":"p-2","status":"closed","labels":["group:old"]}
]"#;
    let forest = Forest::new(serde_json::from_str::<Vec<Issue>>(all).unwrap());
    let ids = |view: &View| -> Vec<String> {
        tree::rows(&forest, view).iter().map(|n| format!("{}{}", "  ".repeat(n.depth), n.id)).collect()
    };
    let mut view = View { groups: true, ..View::default() };
    assert_eq!(ids(&view), ["group:rel", "group:ui", "group:"], "закрытой группы нет, «без группы» в конце");
    view.open.extend(["group:rel".to_owned(), "group:ui".to_owned(), "group:".to_owned()]);
    assert_eq!(
        ids(&view),
        ["group:rel", "  p-1.1", "  p-2.1", "group:ui", "  p-2.1", "group:", "  p-1.2"],
        "задача с двумя метками видна в обеих, эпики без метки — не задачи"
    );
    view.closed = true;
    assert_eq!(ids(&view)[0], "group:old", "с закрытыми видна и сделанная группа");
    let found = View { groups: true, find: "форма".into(), ..View::default() };
    assert_eq!(ids(&found), ["group:rel", "  p-2.1", "group:ui", "  p-2.1"]);
}
