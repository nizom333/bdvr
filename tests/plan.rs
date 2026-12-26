//! План задачи «По шагам»: что спрашивают у модели и что берут из ответа.

use bdvr::model::Issue;
use bdvr::plan::{Plan, SCHEMA, numbered, parse, prompt};
use serde_json::json;

fn task() -> Issue {
    serde_json::from_value(json!({"id": "a-1", "title": "Печать чека", "description": "Печатать {сумму}\nпрямо"}))
        .unwrap()
}

#[test]
fn the_plan_is_asked_again_with_the_old_one_and_every_remark() {
    let first = prompt(&task(), &Plan::default());
    assert!(first.contains("Печать чека") && first.contains(r"Печатать {сумму}\nпрямо"), "{first}");
    assert!(!first.contains(r#""remarks""#) && !first.contains(r#""plan""#), "первый раз поправлять нечего");

    let before =
        Plan {
            steps: vec!["Кнопка".into()], remarks: vec!["без кнопки".into(), "крупнее".into()], ..Plan::default()
        };
    let again = prompt(&task(), &before);
    assert!(again.contains(r#""plan":["Кнопка"],"remarks":["без кнопки","крупнее"]"#), "{again}");
}

#[test]
fn a_plan_has_three_to_seven_points() {
    let steps = |n: usize| json!({"steps": vec!["пункт"; n]});
    assert!(parse(steps(2)).is_err() && parse(steps(8)).is_err() && parse(json!({"steps": "нет"})).is_err());
    assert_eq!(parse(steps(7)).unwrap().len(), 7);
    assert_eq!(parse(json!({"steps": [" раз\nдва ", "", "три", "четыре"]})).unwrap(), ["раз два", "три", "четыре"]);
    assert!(parse(json!({"steps": ["раз", " ", "три"]})).is_err(), "пустой пункт — не пункт");
    assert_eq!(numbered(&["раз".into(), "два".into()]), "1. раз\n2. два");
    serde_json::from_str::<serde_json::Value>(SCHEMA).unwrap();
}
