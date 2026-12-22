//! Таблица настроек и порядок источников: без файлов и без запуска Claude.

use bdvr::settings::{self, Layer, Origin, TABLE, Value};

fn layer(origin: Origin, text: &str) -> Layer {
    let (layer, skipped) = settings::layer(origin, text);
    assert_eq!(skipped, Vec::<String>::new());
    layer
}

fn value(key: &str, layers: &[Layer]) -> (Value, Origin) {
    settings::resolve(settings::find(key).unwrap(), layers)
}

#[test]
fn an_untouched_setting_keeps_todays_behaviour() {
    let keys = "parallel ask cap cap_tokens budget day_budget pace prompt effort base min_free fresh_above quiet";
    let keys: Vec<_> = keys.split(' ').map(|name| format!("queue.{name}")).collect();
    let by_level =
        ["models", "effort", "advisor"].iter().flat_map(|s| ["simple", "medium", "hard"].map(|l| format!("{s}.{l}")));
    let keys: Vec<_> = keys.into_iter().chain(by_level).chain(["rate.enabled".into(), "rate.model".into()]).collect();
    assert_eq!(TABLE.iter().map(|e| e.key).collect::<Vec<_>>(), keys);
    assert_eq!(value("queue.parallel", &[]), (Value::Int(1), Origin::Default));
    assert_eq!(value("queue.ask", &[]), (Value::Bool(false), Origin::Default));
    assert_eq!(value("queue.cap", &[]), (Value::Int(40), Origin::Default));
}

#[test]
fn the_first_source_that_names_a_key_wins() {
    let flag = layer(Origin::Flag, r#"{"queue":{"parallel":3}}"#);
    let person = layer(Origin::Person, r#"{"queue":{"parallel":2,"cap":15}}"#);
    let layers = [flag, person];
    assert_eq!(value("queue.parallel", &layers), (Value::Int(3), Origin::Flag));
    assert_eq!(value("queue.cap", &layers), (Value::Int(15), Origin::Person));
    assert_eq!(value("queue.ask", &layers), (Value::Bool(false), Origin::Default));
}

#[test]
fn typed_values_are_checked_against_the_table() {
    let parse = |key: &str, text: &str| settings::find(key).unwrap().parse(text);
    assert_eq!(parse("queue.parallel", "3"), Ok(Value::Int(3)));
    assert_eq!(parse("queue.ask", "да"), Ok(Value::Bool(true)));
    assert_eq!(parse("queue.ask", "false"), Ok(Value::Bool(false)));
    assert_eq!(parse("queue.cap", "1"), Ok(Value::Int(1)));
    for (key, text, allowed) in [
        ("queue.parallel", "0", "от 1 до 3"),
        ("queue.parallel", "4", "от 1 до 3"),
        ("queue.parallel", "-1", "от 1 до 3"),
        ("queue.ask", "может", "да или нет"),
        ("queue.cap", "0", "от 1"),
        ("queue.cap", "2.5", "целое число долларов"),
        ("queue.cap", "", "целое число долларов"),
    ] {
        let said = parse(key, text).unwrap_err();
        assert!(said.contains(key) && said.contains(allowed), "{key} {text:?}: {said}");
    }
    let said = settings::find("queue.paralel").unwrap_err();
    assert!(said.contains("queue.paralel") && said.contains("queue.parallel, queue.ask, queue.cap"), "{said}");
}

#[test]
fn a_bad_part_of_a_file_is_named_and_the_rest_works() {
    let (read, skipped) = settings::layer(
        Origin::Person,
        r#"{"queue":{"parallel":9,"ask":"yes","cap":12,"speed":1},"ui":{"theme":"x"}}"#,
    );
    let all = skipped.join("\n");
    assert_eq!(skipped.len(), 4, "{all}");
    for word in ["queue.parallel", "queue.ask", "queue.speed", "ui.theme"] {
        assert!(all.contains(word), "{word}: {all}");
    }
    let layers = [read];
    assert_eq!(value("queue.cap", &layers), (Value::Int(12), Origin::Person));
    assert_eq!(value("queue.parallel", &layers), (Value::Int(1), Origin::Default));

    for broken in ["{", "[1]", r#"{"queue":5}"#] {
        let (read, skipped) = settings::layer(Origin::Person, broken);
        assert_eq!(skipped.len(), 1, "{broken}: {skipped:?}");
        assert_eq!(value("queue.parallel", &[read]), (Value::Int(1), Origin::Default));
    }
}

#[test]
fn an_edit_keeps_the_rest_of_the_file() {
    let parallel = settings::find("queue.parallel").unwrap();
    let was = r#"{"ui":{"theme":"x"},"queue":{"cap":12,"speed":1}}"#;
    let set = settings::edit(Some(was), parallel, Some(Value::Int(2))).unwrap().unwrap();
    let json: serde_json::Value = serde_json::from_str(&set).unwrap();
    assert_eq!(json, serde_json::json!({"ui":{"theme":"x"},"queue":{"cap":12,"speed":1,"parallel":2}}));
    let unset = settings::edit(Some(&set), parallel, None).unwrap().unwrap();
    let json: serde_json::Value = serde_json::from_str(&unset).unwrap();
    assert_eq!(json, serde_json::from_str::<serde_json::Value>(was).unwrap());

    // Убирать нечего — файл не переписывают и пустой не заводят.
    assert_eq!(settings::edit(None, parallel, None), Ok(None));
    assert_eq!(settings::edit(Some(was), parallel, None), Ok(None));
    // Чужое не затирают: в таком файле человек сначала исправляет ошибку.
    for broken in ["{", "[1]", r#"{"queue":5}"#] {
        assert!(settings::edit(Some(broken), parallel, Some(Value::Int(2))).is_err(), "{broken}");
        assert!(settings::edit(Some(broken), parallel, None).is_err(), "{broken}");
    }
}

#[test]
fn words_of_a_setting_are_checked_like_its_numbers() {
    let parse = |key: &str, text: &str| settings::find(key).unwrap().parse(text);
    let word = |text: &'static str| Ok(Value::Text(text.into()));
    assert_eq!(parse("queue.prompt", "/mine {id}"), word("/mine {id}"));
    assert_eq!(parse("queue.effort", "model"), word("model"));
    assert_eq!(parse("queue.base", "main"), word("main"));
    assert_eq!(parse("queue.min_free", "0"), Ok(Value::Int(0)));
    for (key, text, allowed) in [
        ("queue.prompt", "/mine", "{id}"),
        ("queue.effort", "huge", "model, auto, low"),
        ("queue.base", " ", "имя ветки"),
        ("queue.cap_tokens", "0", "от 1"),
        ("queue.budget", "0", "от 1"),
        ("queue.fresh_above", "0", "от 1"),
    ] {
        let said = parse(key, text).unwrap_err();
        assert!(said.contains(key) && said.contains(allowed), "{key} {text:?}: {said}");
    }
    let (read, skipped) = settings::layer(Origin::Person, r#"{"queue":{"prompt":"/x","effort":3,"base":"dev"}}"#);
    assert_eq!(skipped.len(), 2, "{skipped:?}");
    assert_eq!(value("queue.base", &[read]), (Value::Text("dev".into()), Origin::Person));
}
