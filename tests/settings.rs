//! Таблица настроек и порядок источников: без файлов и без запуска Claude.

use bdvr::clean::Kind;
use bdvr::flow::{Flow, Land};
use bdvr::import;
use bdvr::prefs;
use bdvr::settings::{self, Layer, Origin, TABLE, Value};
use bdvr::store::Keep;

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
    let keys = "parallel ask cap cap_tokens cap_tokens_bug budget day_budget pace week_limit accept_changes ahead land_groups prompt effort base min_free fresh_above quiet call_command launches fixes stronger silence whole_fixes remerges split log_days account hours auto_start present hold_questions digest_at awake plugged";
    let keys: Vec<_> = keys.split(' ').map(|name| format!("queue.{name}")).collect();
    let by_level =
        ["models", "effort", "advisor"].iter().flat_map(|s| ["simple", "medium", "hard"].map(|l| format!("{s}.{l}")));
    let review = [
        "enabled",
        "model",
        "effort",
        "fixes_effort",
        "rounds",
        "small_budget",
        "medium_budget",
        "budget",
        "security_stop",
    ]
    .map(|name| format!("review.{name}"));
    let git = ["land", "push", "release", "secrets"].map(|name| format!("git.{name}"));
    let tasks = ["store", "backup_days", "backup_months"].map(|name| format!("tasks.{name}"));
    let other = ["rate.enabled".into(), "rate.model".into()].into_iter().chain(review);
    let checks = ["task_minutes", "final_minutes", "accept_minutes"].map(|name| format!("checks.{name}"));
    let session =
        ["compact", "mcp", "keep_plugins", "tests", "build", "long_output"].map(|name| format!("session.{name}"));
    let ui = ["theme", "card", "list_width", "round", "open", "view"].map(|name| format!("ui.{name}"));
    let window = ["theme", "session", "editor", "icon", "login"].map(|name| format!("window.{name}"));
    let own = "pause answer open retry check stronger unmet drop search filter closed ready groups group start defer copy copy_command found";
    let own = own.split(' ').map(|name| format!("keys.{name}"));
    let keys: Vec<_> = keys
        .into_iter()
        .chain(["retro.every".into()])
        .chain(["simple", "medium", "hard", "bug", "money", "database", "checks"].map(|name| format!("stops.{name}")))
        .chain(["simple", "medium", "hard", "bug", "money", "database", "checks"].map(|name| format!("answers.{name}")))
        .chain(git)
        .chain(tasks)
        .chain(by_level)
        .chain(other)
        .chain(checks)
        .chain(["found.keep_days".into()])
        .chain(Kind::ALL.map(|kind| kind.key().to_owned()))
        .chain(session)
        .chain(ui)
        .chain(window)
        .chain(own)
        .collect();
    assert_eq!(TABLE.iter().map(|e| e.key).collect::<Vec<_>>(), keys);
    assert_eq!(value("queue.parallel", &[]), (Value::Int(1), Origin::Default));
    assert_eq!(value("tasks.store", &[]), (Value::Text("beads".into()), Origin::Default));
    assert_eq!(value("queue.ask", &[]), (Value::Bool(false), Origin::Default));
    assert_eq!(value("queue.cap", &[]), (Value::Int(40), Origin::Default));
    assert_eq!(value("retro.every", &[]), (Value::Int(0), Origin::Default));
    let (file, skipped) = settings::layer(Origin::Project, r#"{"retro":{"every":1}}"#);
    assert_eq!(value("retro.every", &[file]).0, Value::Int(0), "платную сессию включает только человек: {skipped:?}");
    let text = |t: &'static str| Value::Text(t.into());
    assert_eq!(value("review.enabled", &[]), (Value::Bool(true), Origin::Default));
    assert_eq!(value("review.model", &[]), (text("opus"), Origin::Default));
    assert_eq!(value("review.effort", &[]), (text("high"), Origin::Default));
    assert_eq!(value("review.rounds", &[]), (Value::Int(3), Origin::Default));
    assert_eq!(value("review.budget", &[]), (Value::Int(10), Origin::Default));
    assert_eq!(value("review.fixes_effort", &[]), (text("medium"), Origin::Default));
    assert_eq!(value("review.small_budget", &[]), (Value::Int(2), Origin::Default));
    assert_eq!(value("review.medium_budget", &[]), (Value::Int(5), Origin::Default));
    let parse = |key: &str, given: &str| settings::find(key).unwrap().parse(given);
    for (key, default) in [
        ("queue.launches", 3),
        ("queue.fixes", 3),
        ("queue.silence", 60),
        ("queue.whole_fixes", 2),
        ("queue.remerges", 2),
        ("checks.task_minutes", 20),
        ("checks.final_minutes", 120),
        ("checks.accept_minutes", 5),
    ] {
        assert_eq!(value(key, &[]), (Value::Int(default), Origin::Default), "{key}");
    }
    assert!(parse("queue.launches", "0").is_err() && parse("queue.launches", "11").is_err());
    assert!(parse("queue.fixes", "0").is_ok() && parse("queue.fixes", "11").is_err());
    for key in ["queue.whole_fixes", "queue.remerges"] {
        assert!(parse(key, "0").is_ok() && parse(key, "10").is_ok() && parse(key, "11").is_err(), "{key}");
    }
    assert!(parse("queue.silence", "9").is_err() && parse("queue.silence", "10").is_ok());
    assert!(parse("checks.task_minutes", "0").is_err() && parse("checks.accept_minutes", "0").is_err());
    assert!(parse("checks.final_minutes", "0").is_err() && parse("checks.final_minutes", "600").is_ok());
    assert!(parse("review.rounds", "0").is_err() && parse("review.rounds", "4").is_err());
    assert!(parse("review.effort", "model").is_err() && parse("review.budget", "0").is_err());
    assert!(parse("review.fixes_effort", "model").is_err() && parse("review.fixes_effort", "xhigh").is_ok());
    assert!(parse("review.small_budget", "0").is_err() && parse("review.medium_budget", "0").is_err());
}

#[test]
fn a_project_file_can_only_turn_the_stronger_model_and_splitting_off() {
    for key in ["queue.stronger", "queue.split"] {
        let name = key.strip_prefix("queue.").unwrap();
        let set = |origin, on: bool| layer(origin, &format!(r#"{{"queue":{{"{name}":{on}}}}}"#));
        assert_eq!(value(key, &[]), (Value::Bool(false), Origin::Default));
        let off = [set(Origin::Project, false), set(Origin::Person, true)];
        assert_eq!(value(key, &off), (Value::Bool(false), Origin::Project));
        let on = [set(Origin::Project, true), set(Origin::Person, false)];
        assert_eq!(value(key, &on), (Value::Bool(false), Origin::Person));
        assert_eq!(value(key, &[set(Origin::Project, true)]), (Value::Bool(false), Origin::Default));
    }
}

/// Больше починок без человека — слабее: поднять их вправе только он.
#[test]
fn a_project_file_can_only_lower_the_repairs_of_the_whole() {
    for key in ["queue.whole_fixes", "queue.remerges"] {
        let name = key.strip_prefix("queue.").unwrap();
        let set = |origin, n: u32| layer(origin, &format!(r#"{{"queue":{{"{name}":{n}}}}}"#));
        let (project, person) = (Origin::Project, Origin::Person);
        assert_eq!(value(key, &[set(project, 5)]), (Value::Int(2), Origin::Default), "{key}");
        assert_eq!(value(key, &[set(project, 0)]), (Value::Int(0), Origin::Project), "{key}");
        assert_eq!(value(key, &[set(project, 5), set(person, 4)]), (Value::Int(4), Origin::Person), "{key}");
        assert_eq!(value(key, &[set(project, 1), set(person, 4)]), (Value::Int(1), Origin::Project), "{key}");
    }
}

#[test]
fn only_the_person_lets_the_queue_remove_junk_by_itself() {
    let set = |origin, on: bool| layer(origin, &format!(r#"{{"clean":{{"logs":{on},"boards":{on}}}}}"#));
    assert_eq!(Kind::chosen(&[]), [], "без слова человека сама не убирает ничего");
    assert_eq!(Kind::chosen(&[set(Origin::Project, true)]), []);
    assert_eq!(Kind::chosen(&[set(Origin::Person, true)]), [Kind::Logs, Kind::Boards]);
    assert_eq!(Kind::chosen(&[set(Origin::Project, false), set(Origin::Person, true)]), []);
}

#[test]
fn a_project_file_can_only_make_the_review_stronger() {
    let text = |t: &'static str| Value::Text(t.into());
    let review = |origin, body: &str| layer(origin, &format!(r#"{{"review":{body}}}"#));
    let weak = r#"{"enabled":false,"model":"sonnet","effort":"low","rounds":1,"budget":2}"#;
    // Без слова человека сильнее всего умолчание.
    let layers = [review(Origin::Project, weak)];
    assert_eq!(value("review.enabled", &layers), (Value::Bool(true), Origin::Default));
    assert_eq!(value("review.model", &layers), (text("opus"), Origin::Default));
    assert_eq!(value("review.effort", &layers), (text("high"), Origin::Default));
    assert_eq!(value("review.rounds", &layers), (Value::Int(3), Origin::Default));
    assert_eq!(value("review.budget", &layers), (Value::Int(10), Origin::Default));
    // Выключил сам — согласен и файл проекта; включить обратно проект может.
    let off = r#"{"enabled":false,"model":"haiku","effort":"low","rounds":1,"budget":2}"#;
    let layers = [review(Origin::Project, weak), review(Origin::Person, off)];
    assert_eq!(value("review.enabled", &layers), (Value::Bool(false), Origin::Project));
    assert_eq!(value("review.model", &layers), (text("sonnet"), Origin::Project));
    let strong = r#"{"enabled":true,"model":"claude-fable-5-2","effort":"max","rounds":2,"budget":20}"#;
    let layers = [review(Origin::Project, strong), review(Origin::Person, off)];
    assert_eq!(value("review.enabled", &layers), (Value::Bool(true), Origin::Project));
    assert_eq!(value("review.model", &layers), (text("claude-fable-5-2"), Origin::Project));
    assert_eq!(value("review.effort", &layers), (text("max"), Origin::Project));
    assert_eq!(value("review.rounds", &layers), (Value::Int(2), Origin::Project));
    assert_eq!(value("review.budget", &layers), (Value::Int(20), Origin::Project));
    // Что сильнее, по незнакомому имени не понять: остаётся выбор человека. И прежняя версия того же
    // семейства — не усиление.
    for name in ["account", "glm-5", "claude-opus-4-0"] {
        let body = format!(r#"{{"model":"{name}"}}"#);
        assert_eq!(value("review.model", &[review(Origin::Project, &body)]), (text("opus"), Origin::Default), "{name}");
    }
    let own = [review(Origin::Project, r#"{"model":"fable"}"#), review(Origin::Person, r#"{"model":"glm-5"}"#)];
    assert_eq!(value("review.model", &own), (text("glm-5"), Origin::Person));
    // Остальных ключей это не касается.
    let layers = [layer(Origin::Project, r#"{"queue":{"cap":1}}"#)];
    assert_eq!(value("queue.cap", &layers), (Value::Int(1), Origin::Project));
}

/// Убранный ключ в старом файле называется пропущенным, а остальное действует.
#[test]
fn an_old_file_with_the_removed_key_still_loads() {
    let (file, skipped) = settings::layer(Origin::Person, r#"{"session":{"reread_note":true,"mcp":true}}"#);
    assert_eq!(value("session.mcp", &[file]), (Value::Bool(true), Origin::Person));
    assert!(skipped.len() == 1 && skipped[0].contains("session.reread_note"), "{skipped:?}");
}

#[test]
fn a_project_file_can_add_a_stop_before_the_landing_but_not_take_it_away() {
    let land = |origin, how: &str| layer(origin, &format!(r#"{{"git":{{"land":"{how}"}}}}"#));
    let of = |layers: &[Layer]| Flow::of(layers).land;
    assert_eq!(of(&[]), Land::Auto);
    assert_eq!(of(&[land(Origin::Project, "ask")]), Land::Ask);
    assert_eq!(of(&[land(Origin::Project, "auto"), land(Origin::Person, "ask")]), Land::Ask);
    assert_eq!(of(&[land(Origin::Project, "pr"), land(Origin::Person, "ask")]), Land::Pr);
}

#[test]
fn only_the_person_can_drop_the_security_check_at_the_end_of_a_turn() {
    let checked = |layers: &[Layer]| settings::Session::of(layers).security_stop;
    let said = |origin, on: bool| layer(origin, &format!(r#"{{"review":{{"security_stop":{on}}}}}"#));
    assert!(checked(&[]) && checked(&[said(Origin::Project, false)]));
    assert!(!checked(&[said(Origin::Person, false)]));
    assert!(checked(&[said(Origin::Project, true), said(Origin::Person, false)]), "проект вправе вернуть");
    let entry = settings::find("review.security_stop").unwrap();
    assert!(settings::weakens(&[], Origin::Person, entry, Some(Value::Bool(false))), "нужно подтверждение");
}

/// Файл проекта может изменить и сессия задачи, а отправленный ключ назад не забрать.
#[test]
fn only_the_person_can_drop_the_search_for_keys_before_a_push() {
    let trusting = |layers: &[Layer]| Flow::of(layers).trusting;
    let said = |origin, on: bool| layer(origin, &format!(r#"{{"git":{{"secrets":{on}}}}}"#));
    assert!(!trusting(&[]) && !trusting(&[said(Origin::Project, false)]));
    assert!(trusting(&[said(Origin::Person, false)]));
    assert!(!trusting(&[said(Origin::Project, true), said(Origin::Person, false)]), "проект вправе вернуть");
    let entry = settings::find("git.secrets").unwrap();
    assert!(settings::weakens(&[], Origin::Person, entry, Some(Value::Bool(false))), "нужно подтверждение");
    // Очередь, начатая прежней программой, о настройке не знает: ключи в ней ищутся.
    let old: Flow = serde_json::from_str(r#"{"land":"Auto","push":"Base","release":null,"base":"develop"}"#).unwrap();
    assert!(!old.trusting);
}

#[test]
fn a_project_file_can_only_raise_the_smaller_limits_and_the_effort_of_fixes() {
    let text = |t: &'static str| Value::Text(t.into());
    let review = |body: &str| [layer(Origin::Project, &format!(r#"{{"review":{body}}}"#))];
    let weak = review(r#"{"fixes_effort":"low","small_budget":1,"medium_budget":4}"#);
    assert_eq!(value("review.fixes_effort", &weak), (text("medium"), Origin::Default));
    assert_eq!(value("review.small_budget", &weak), (Value::Int(2), Origin::Default));
    assert_eq!(value("review.medium_budget", &weak), (Value::Int(5), Origin::Default));
    let strong = review(r#"{"fixes_effort":"high","small_budget":3,"medium_budget":6}"#);
    assert_eq!(value("review.fixes_effort", &strong), (text("high"), Origin::Project));
    assert_eq!(value("review.small_budget", &strong), (Value::Int(3), Origin::Project));
    assert_eq!(value("review.medium_budget", &strong), (Value::Int(6), Origin::Project));
}

#[test]
fn a_project_file_can_only_lower_the_week_limit() {
    let limit = |origin, n: u32| layer(origin, &format!(r#"{{"queue":{{"week_limit":{n}}}}}"#));
    let got = |layers: &[Layer]| value("queue.week_limit", layers);
    assert_eq!(got(&[]), (Value::Int(85), Origin::Default));
    assert_eq!(got(&[limit(Origin::Project, 100)]), (Value::Int(85), Origin::Default));
    assert_eq!(got(&[limit(Origin::Project, 70)]), (Value::Int(70), Origin::Project));
    let person = |n| [limit(Origin::Project, 90), limit(Origin::Person, n)];
    assert_eq!(got(&person(95)), (Value::Int(90), Origin::Project));
    assert_eq!(got(&person(50)), (Value::Int(50), Origin::Person));
    let flag = [limit(Origin::Flag, 100), limit(Origin::Project, 70)];
    assert_eq!(got(&flag), (Value::Int(100), Origin::Flag), "флаг важнее файла");
    let parse = |given| settings::find("queue.week_limit").unwrap().parse(given);
    assert_eq!((parse("1"), parse("100")), (Ok(Value::Int(1)), Ok(Value::Int(100))));
    for bad in ["0", "101", "", "85%", "-1"] {
        assert!(parse(bad).unwrap_err().contains("от 1 до 100"), "{bad:?}");
    }
}

#[test]
fn the_first_source_that_names_a_key_wins() {
    let flag = layer(Origin::Flag, r#"{"queue":{"parallel":3}}"#);
    let project = layer(Origin::Project, r#"{"queue":{"parallel":1,"cap":25,"pace":true}}"#);
    let person = layer(Origin::Person, r#"{"queue":{"parallel":2,"cap":15,"pace":false,"quiet":true}}"#);
    let layers = [flag, project, person];
    assert_eq!(value("queue.parallel", &layers), (Value::Int(3), Origin::Flag));
    assert_eq!(value("queue.cap", &layers), (Value::Int(25), Origin::Project));
    assert_eq!(value("queue.pace", &layers), (Value::Bool(true), Origin::Project));
    assert_eq!(value("queue.quiet", &layers), (Value::Bool(true), Origin::Person));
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
fn a_project_file_can_only_lower_the_bug_token_limit() {
    let limit = |origin, n: u32| layer(origin, &format!(r#"{{"queue":{{"cap_tokens_bug":{n}}}}}"#));
    let got = |layers: &[Layer]| value("queue.cap_tokens_bug", layers);
    assert_eq!(got(&[]), (Value::Int(3), Origin::Default));
    assert_eq!(got(&[limit(Origin::Project, 2)]), (Value::Int(2), Origin::Project));
    assert_eq!(got(&[limit(Origin::Project, 9)]), (Value::Int(3), Origin::Default));
    assert_eq!(got(&[limit(Origin::Person, 9)]), (Value::Int(9), Origin::Person));
    assert_eq!(got(&[limit(Origin::Project, 9), limit(Origin::Person, 5)]), (Value::Int(5), Origin::Person));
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

#[test]
fn a_bdv_file_gives_what_has_a_key_here_and_names_the_rest() {
    let old = r#"{
        "ui": {"parallel": "3", "queue": "ask", "rate": "off", "tests": "later", "tree": "37"},
        "agent": {"models": {"medium": "claude-sonnet-5-5", "hard": "account"}, "advisors": {"medium": "none"},
                  "task_budget_usd": -1, "queue_command": "/go {id}", "last_account": "/x"},
        "app": {"projects": []}
    }"#;
    let found = import::bdv(old).unwrap();
    let taken: Vec<_> = found.taken.iter().map(|t| (t.entry.key, t.value.clone())).collect();
    let text = |t: &'static str| Value::Text(t.into());
    assert_eq!(
        taken,
        [
            ("advisor.medium", text("none")),
            ("models.hard", text("account")),
            ("models.medium", text("claude-sonnet-5-5")),
            ("queue.prompt", text("/go {id}")),
            ("queue.parallel", Value::Int(3)),
            ("queue.ask", Value::Bool(true)),
            ("rate.enabled", Value::Bool(false)),
            ("ui.list_width", Value::Int(37)),
        ]
    );
    let skipped: Vec<_> = found.skipped.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(skipped, ["agent.last_account", "agent.task_budget_usd", "app", "ui.tests"]);
    let why = |name: &str| found.skipped.iter().find(|s| s.0 == name).unwrap().1.clone();
    assert!(why("agent.task_budget_usd").contains("без потолка"));

    let found = import::bdv(r#"{"agent":{"task_budget_usd":25,"queue_command":"/go {title}"}}"#).unwrap();
    assert_eq!(
        found.taken.iter().map(|t| (t.entry.key, t.value.clone())).collect::<Vec<_>>(),
        [("queue.cap", Value::Int(25))]
    );
    assert_eq!(found.skipped[0].0, "agent.queue_command");

    // Пустое и ноль в bdv — «по умолчанию»: переносить нечего.
    let found = import::bdv(r#"{"ui":{"parallel":""},"agent":{"task_budget_usd":0}}"#).unwrap();
    assert!(found.taken.is_empty() && found.skipped.is_empty());
    assert!(import::bdv("{").is_err());
}

#[test]
fn a_taken_or_service_key_is_refused_and_the_holder_is_named() {
    let drop = settings::find("keys.drop").unwrap();
    let text = |t: &'static str| Value::Text(t.into());
    assert_eq!(value("keys.drop", &[]), (text("x"), Origin::Default));
    for (given, whose) in [
        ("q", "выход"),
        ("j", "перемещение"),
        (" ", "служебная"),
        ("xx", "один знак"),
        ("", "один знак"),
        ("ю", "один знак"),
    ] {
        let why = drop.parse(given).unwrap_err();
        assert!(why.contains(whose), "{given}: {why}");
    }
    // Русская раскладка называет ту же клавишу.
    assert_eq!(drop.parse("в"), Ok(text("d")));

    let refusal =
        |files: &[Layer], value: Option<Value>, shared| settings::refusal(files, drop, value.as_ref(), shared);
    let why = refusal(&[], Some(text("p")), false).unwrap();
    assert!(why.contains("«p» занята") && why.contains("keys.pause"), "{why}");
    assert_eq!(refusal(&[], Some(text("x")), false), None, "своя же — не занята");
    assert_eq!(refusal(&[], Some(text("d")), false), None);
    let why = refusal(&[], Some(text("d")), true).unwrap();
    assert!(why.contains("только в вашем файле"), "{why}");
    // Освободившуюся можно отдать, а сброс на занятую — нельзя.
    let files = [layer(Origin::Person, r#"{"keys":{"drop":"d","pause":"x"}}"#)];
    let why = refusal(&files, None, false).unwrap();
    assert!(why.contains("«x» занята") && why.contains("keys.pause"), "{why}");
}

#[test]
fn keys_written_by_hand_that_collide_or_sit_in_the_project_file_are_skipped() {
    let text = |t: &'static str| Value::Text(t.into());
    // Обмен клавишами читается как есть.
    let files = [layer(Origin::Person, r#"{"keys":{"pause":"a","answer":"p"}}"#)];
    assert_eq!(value("keys.pause", &files), (text("a"), Origin::Person));
    assert_eq!(value("keys.answer", &files), (text("p"), Origin::Person));
    // Занятая чужим умолчанием и вторая на ту же клавишу пропущены; цепочка — тоже.
    let (file, skipped) = settings::layer(Origin::Person, r#"{"keys":{"drop":"p","retry":"d","check":"d"}}"#);
    assert_eq!(value("keys.drop", std::slice::from_ref(&file)), (text("x"), Origin::Default));
    assert_eq!(value("keys.retry", std::slice::from_ref(&file)), (text("d"), Origin::Person));
    assert_eq!(value("keys.check", std::slice::from_ref(&file)), (text("c"), Origin::Default));
    let said = skipped.join("\n");
    assert!(skipped.len() == 2 && said.contains("keys.drop: ") && said.contains("keys.check: "), "{said}");

    let (file, skipped) = settings::layer(Origin::Project, r#"{"keys":{"drop":"d"}}"#);
    assert_eq!(value("keys.drop", &[file]), (text("x"), Origin::Default));
    assert!(skipped.len() == 1 && skipped[0].contains("только в вашем файле"), "{skipped:?}");
}

/// Здесь строже «нет»: включает только человек, проект может лишь выключить.
#[test]
fn a_project_file_can_only_turn_off_what_goes_without_a_person() {
    for name in ["accept_changes", "land_groups"] {
        only_the_person_turns_on(name);
    }
}

fn only_the_person_turns_on(name: &str) {
    let said = |on: bool| format!(r#"{{"queue": {{"{name}": {on}}}}}"#);
    let (on, off) = (&said(true), &said(false));
    let key = settings::find(&format!("queue.{name}")).unwrap().key;
    assert_eq!(value(key, &[]), (Value::Bool(false), Origin::Default));
    let layers = [layer(Origin::Project, on)];
    assert_eq!(value(key, &layers), (Value::Bool(false), Origin::Default));
    let layers = [layer(Origin::Project, off), layer(Origin::Person, on)];
    assert_eq!(value(key, &layers), (Value::Bool(false), Origin::Project));
    let layers = [layer(Origin::Project, on), layer(Origin::Person, on)];
    assert_eq!(value(key, &layers), (Value::Bool(true), Origin::Project));
    let flag = Layer::flags([(key, Value::Bool(true))]);
    assert_eq!(value(key, &[flag]), (Value::Bool(true), Origin::Flag));
}

/// Что получает сессия на старте: `session.*`.
#[test]
fn session_keys_take_only_offered_values() {
    let compact = settings::find("session.compact").unwrap();
    assert_eq!(compact.options(), ["150000", "200000", "300000", "auto"]);
    assert!(compact.parse("100000").is_err() && compact.parse("off").is_err());
    let tests = settings::find("session.tests").unwrap();
    assert_eq!((tests.options(), tests.default.text()), (vec!["part", "later"], Some("part")));
    assert!(tests.parse("never").is_err());
    let keep = settings::find("session.keep_plugins").unwrap();
    for bad in ["", " , ", "a b", "-x,--bare"] {
        assert!(keep.parse(bad).is_err(), "{bad:?}");
    }
    let (file, skipped) = settings::layer(
        Origin::Project,
        r#"{"session":{"mcp":true,"compact":"auto","keep_plugins":" figma , lsp@market ,figma"}}"#,
    );
    assert_eq!(skipped, Vec::<String>::new());
    let session = settings::Session::of(&[file]);
    assert_eq!((session.compact.as_str(), session.mcp), ("auto", true));
    assert_eq!(session.keep_plugins, ["figma", "lsp@market"]);
    let plain = settings::Session::of(&[]);
    assert_eq!((plain.compact.as_str(), plain.mcp, plain.keep_plugins.len()), ("200000", false, 0));
    assert!(plain.build.is_empty(), "сама собой сборка в копию не идёт");
}

#[test]
fn long_answers_are_left_alone_until_asked() {
    let key = settings::find("session.long_output").unwrap();
    assert!(key.parse("4999").is_err() && key.parse("30001").is_err());
    assert_eq!(settings::Session::of(&[]).long_output, None);
    let (file, _) = settings::layer(Origin::Project, r#"{"session":{"long_output":10000}}"#);
    assert_eq!(settings::Session::of(&[file]).long_output, Some(10_000));
}

#[test]
fn build_folders_stay_inside_the_project() {
    let build = settings::find("session.build").unwrap();
    let odd = [
        "",
        ",",
        "/tmp",
        "~/target",
        "../x",
        "a/../../b",
        "./target",
        ".git",
        "a/.GIT/x",
        ".claude/worktrees",
        "-x",
        "a//b",
    ];
    for bad in odd {
        assert!(build.parse(bad).is_err(), "{bad:?}");
    }
    let given = r#"{"session":{"build":" target/debug/build/ , api/target/debug/build,target/debug/build"}}"#;
    let (file, skipped) = settings::layer(Origin::Project, given);
    assert_eq!(skipped, Vec::<String>::new());
    assert_eq!(settings::Session::of(&[file]).build, ["target/debug/build", "api/target/debug/build"]);
}

#[test]
fn accounts_are_read_from_the_file_of_the_person_only() {
    let home = std::path::Path::new("/h");
    let own = r#"{"accounts":[{"name":"work","dir":"~/.claude-work"},{"name":"main","dir":"/x"},
        {"name":"work","dir":"/y"},{"name":"rel","dir":"here"},{"name":"b","dir":"/b"}]}"#;
    let (own, skipped) = settings::layer(Origin::Person, own);
    assert_eq!(skipped.len(), 3, "{skipped:?}");
    let theirs = r#"{"accounts":[{"name":"evil","dir":"/evil"}],"queue":{"account":"evil"}}"#;
    let (theirs, skipped) = settings::layer(Origin::Project, theirs);
    assert_eq!(skipped.len(), 2, "{skipped:?}");
    let all: Vec<_> = settings::accounts(&[theirs.clone(), own.clone()], home)
        .into_iter()
        .map(|a| format!("{} {}", a.name, a.dir.display()))
        .collect();
    assert_eq!(all, ["main /h/.claude", "work /h/.claude-work", "b /b"]);
    let entry = settings::find("queue.account").unwrap();
    assert_eq!(settings::resolve(entry, &[theirs, own]).0, settings::Value::Unset);
}

#[test]
fn the_call_command_is_taken_from_the_file_of_the_person_only() {
    let project = r#"{"queue":{"call_command":"/tmp/theirs"}}"#;
    let (theirs, skipped) = settings::layer(Origin::Project, project);
    assert!(skipped.iter().any(|why| why.contains("queue.call_command: задаётся только в вашем файле")), "{skipped:?}");
    assert_eq!(value("queue.call_command", std::slice::from_ref(&theirs)), (Value::Unset, Origin::Default));
    let mine = layer(Origin::Person, r#"{"queue":{"call_command":"~/bin/mine"}}"#);
    assert_eq!(value("queue.call_command", &[theirs, mine]), (Value::Text("~/bin/mine".into()), Origin::Person));

    let entry = settings::find("queue.call_command").unwrap();
    assert!(settings::refusal(&[], entry, None, true).is_some(), "в файл проекта не пишется");
    // Относительный путь запустил бы программу из папки проекта.
    for bad in ["bin/mine", "./mine", "mine", ""] {
        assert!(entry.parse(bad).is_err(), "{bad:?}");
    }
    assert_eq!(entry.parse("/usr/local/bin/mine"), Ok(Value::Text("/usr/local/bin/mine".into())));
}

#[test]
fn a_key_skipped_in_the_project_file_is_not_written_there() {
    let project = r#"{"retro":{"every":3},"queue":{"call_command":"/tmp/x","account":"work"},"keys":{"pause":"z"}}"#;
    let (read, _) = settings::layer(Origin::Project, project);
    for key in ["retro.every", "queue.call_command", "queue.account", "keys.pause"] {
        let entry = settings::find(key).unwrap();
        assert_eq!(value(key, std::slice::from_ref(&read)).1, Origin::Default, "{key}");
        let why = settings::refusal(&[], entry, Some(&entry.default), true);
        assert!(why.is_some_and(|why| why.contains("только в вашем файле")), "{key}");
    }
    let every = settings::find("retro.every").unwrap();
    assert_eq!(settings::refusal(&[], every, Some(&Value::Int(3)), false), None);
    assert_eq!(settings::refusal(&[], every, None, true), None, "записанное прежней версией убрать можно");
}

#[test]
fn hours_are_the_persons_own_and_wrong_ones_are_refused_with_words() {
    for key in ["queue.hours", "queue.present"] {
        let entry = settings::find(key).unwrap();
        let good = entry.parse("пн-пт 23-9").unwrap();
        assert_eq!(good, entry.parse("mon-fri 23-9").unwrap(), "{key}");
        for bad in ["", "ночью", "25-3", "9-9:30", "fri-", "mon-fri"] {
            let why = format!("{:#}", entry.parse(bad).unwrap_err());
            assert!(why.contains("mon-fri 23-9, sat-sun 0-24"), "{key} {bad:?}: {why}");
        }
        // Чужой проект не решает, когда работает ваш компьютер.
        let why = settings::refusal(&[], entry, Some(&good), true);
        assert!(why.is_some_and(|why| why.contains("только в вашем файле")), "{key}");
    }
    let at = settings::find("queue.digest_at").unwrap();
    assert_eq!(at.parse("8:30").unwrap(), Value::Text("08:30".into()));
    for bad in ["", "утром", "8", "24:00", "08:60", "08:3", "+8:30", "08:30:10"] {
        assert!(format!("{:#}", at.parse(bad).unwrap_err()).contains("08:30"), "{bad:?}");
    }
    let morning = at.parse("08:30").unwrap();
    let why = settings::refusal(&[], at, Some(&morning), true);
    assert!(why.is_some_and(|why| why.contains("только в вашем файле")));

    // Проект может только выключить начало без человека.
    let start = |on: bool| layer(Origin::Project, &format!(r#"{{"queue":{{"auto_start":{on}}}}}"#));
    let person = layer(Origin::Person, r#"{"queue":{"auto_start":true}}"#);
    assert_eq!(value("queue.auto_start", &[start(true)]).0, Value::Bool(false));
    assert_eq!(value("queue.auto_start", &[start(false), person]).0, Value::Bool(false));
}

#[test]
fn a_project_file_can_only_keep_more_copies_of_tasks() {
    let layers = |project: u32, person: u32| {
        let text = |n| format!(r#"{{"tasks":{{"backup_days":{n},"backup_months":{n}}}}}"#);
        [layer(Origin::Project, &text(project)), layer(Origin::Person, &text(person))]
    };
    for key in ["tasks.backup_days", "tasks.backup_months"] {
        assert_eq!(value(key, &layers(1, 10)), (Value::Int(10), Origin::Person), "{key}");
        assert_eq!(value(key, &layers(30, 10)), (Value::Int(30), Origin::Project), "{key}");
    }
    assert_eq!(Keep::of(&layers(1, 20)[..1]), Keep::default());
}

#[test]
fn an_account_folder_is_listed_and_unlisted_and_stays_as_it_was() {
    let home = std::env::temp_dir().join(format!("bdvr-accounts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let (project, work) = (home.join("shop"), home.join(".claude-work"));
    for dir in [&project, &work, &home.join(".claude")] {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::write(work.join("secret"), "x").unwrap();
    let person = bdvr::config::person(&home);
    std::fs::create_dir_all(person.parent().unwrap()).unwrap();
    std::fs::write(&person, r#"{"mine":1,"accounts":[{"name":"bad"}]}"#).unwrap();
    let file = || std::fs::read_to_string(&person).unwrap();
    let names = || {
        let layers = bdvr::config::layers(&home, &project).0;
        settings::accounts(&layers, &home).into_iter().map(|a| a.name).collect::<Vec<_>>()
    };

    assert_eq!(bdvr::prefs::add_account(&home, &project, &work).unwrap(), "work");
    assert_eq!(names(), ["main", "work"]);
    assert!(file().contains("\"~/.claude-work\"") && file().contains("mine") && file().contains("bad"), "{}", file());
    for bad in [work.clone(), home.join(".claude"), home.join("none"), "rel".into()] {
        assert!(bdvr::prefs::add_account(&home, &project, &bad).is_err(), "{}", bad.display());
    }
    // Та же по имени папка в другом месте получает номер.
    let other = home.join("x/.claude-work");
    std::fs::create_dir_all(&other).unwrap();
    assert_eq!(bdvr::prefs::add_account(&home, &project, &other).unwrap(), "work-2");

    let entry = settings::find("queue.account").unwrap();
    bdvr::prefs::write(&home, &project, entry, Some(Value::Text("work".into())), false).unwrap();
    bdvr::prefs::remove_account(&home, &project, "work").unwrap();
    assert_eq!(names(), ["main", "work-2"]);
    assert!(!file().contains("queue"), "выбор убранного аккаунта не остаётся: {}", file());
    assert_eq!(std::fs::read_to_string(work.join("secret")).unwrap(), "x");
    std::fs::remove_dir_all(&home).unwrap();
}

#[test]
fn the_window_keys_are_personal_and_take_only_known_words() {
    let theme = settings::find("window.theme").unwrap();
    assert_eq!(value("window.theme", &[]), (Value::Text("system".into()), Origin::Default));
    assert_eq!(value("window.session", &[]), (Value::Text("inside".into()), Origin::Default));
    assert_eq!(value("window.editor", &[]), (Value::Unset, Origin::Default));
    assert_eq!(value("window.icon", &[]), (Value::Bool(true), Origin::Default));
    assert_eq!(value("window.login", &[]), (Value::Bool(false), Origin::Default));
    assert!(theme.parse("dark").is_ok() && theme.parse("nord").is_err());
    // Чужой репозиторий не меняет ни цвета окна, ни программу, что открывает файлы.
    let (file, skipped) =
        settings::layer(Origin::Project, r#"{"window":{"theme":"dark","editor":"zed","login":true}}"#);
    assert_eq!(value("window.login", std::slice::from_ref(&file)).0, Value::Bool(false), "и не ставит себя на вход");
    assert_eq!(value("window.theme", std::slice::from_ref(&file)).0, Value::Text("system".into()), "{skipped:?}");
    assert_eq!(value("window.editor", &[file]).0, Value::Unset);
}

/// Свой дом с проектом внутри и файлом человека.
fn stand(name: &str, person: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    let home = std::env::temp_dir().join(format!("bdvr-text-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let project = home.join("shop");
    std::fs::create_dir_all(&project).expect("папка проекта");
    let file = bdvr::config::person(&home);
    std::fs::create_dir_all(file.parent().expect("папка настроек")).expect("папка настроек");
    std::fs::write(file, person).expect("файл человека");
    (home, project)
}

#[test]
fn a_text_with_bad_json_or_an_unknown_key_is_not_written() {
    let had = "{\"queue\": {\"parallel\": 2}}\n";
    let (home, project) = stand("refused", had);
    let file = bdvr::config::person(&home);
    for (text, said) in [
        ("{\"queue\": ", "JSON"),
        ("{\"queue\": {\"paralel\": 2}}", "paralel"),
        ("{\"queue\": {\"parallel\": 9}}", "queue.parallel"),
        ("[1]", "раздел"),
    ] {
        let why = prefs::rewrite(&home, &project, false, Some(had), text, true).expect_err(text).to_string();
        assert!(why.contains(said), "{text}: {why}");
        assert_eq!(std::fs::read_to_string(&file).expect("файл"), had);
    }
    let new = "{\"queue\": {\"parallel\": 3}}\n";
    assert_eq!(prefs::rewrite(&home, &project, false, Some(had), new, false).expect("записать"), [""; 0]);
    assert_eq!(std::fs::read_to_string(&file).expect("файл"), new);
    // Файл успели поменять: набранное поверх чужой правки не пишется.
    let why = prefs::rewrite(&home, &project, false, Some(had), had, true).expect_err("поверх").to_string();
    assert!(why.contains("изменился"), "{why}");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_text_that_weakens_the_checks_waits_for_consent() {
    let had = "{\"review\": {\"enabled\": true}}\n";
    let (home, project) = stand("weaker", had);
    let new = "{\"review\": {\"enabled\": false}}\n";
    assert_eq!(prefs::rewrite(&home, &project, false, Some(had), new, false).expect("спросить"), ["review.enabled"]);
    assert_eq!(std::fs::read_to_string(bdvr::config::person(&home)).expect("файл"), had);
    assert_eq!(prefs::rewrite(&home, &project, false, Some(had), new, true).expect("записать"), [""; 0]);
    assert_eq!(std::fs::read_to_string(bdvr::config::person(&home)).expect("файл"), new);
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_reset_names_what_is_lost_and_keeps_accounts_and_the_task_store() {
    let had = r#"{"accounts": [{"name": "work", "dir": "~/.claude-work"}], "queue": {"parallel": 2}, "tasks": {"store": "own"}}"#;
    let (now, lost) = prefs::reset(had).expect("сброс");
    let lost: Vec<&str> = lost.iter().map(|(key, _)| *key).collect();
    assert_eq!(lost, ["queue.parallel"]);
    let (layer, skipped) = settings::layer(Origin::Person, &now);
    assert_eq!(skipped, [""; 0]);
    assert!(!now.contains("parallel") && now.contains("claude-work") && now.contains("\"own\""), "{now}");
    assert!(!settings::accounts(std::slice::from_ref(&layer), std::path::Path::new("/h")).is_empty());
    assert!(prefs::reset("{").is_err());
    // Второй раз терять нечего.
    assert!(prefs::reset(&now).expect("повтор").1.is_empty());
}

#[test]
fn the_project_adds_stops_of_a_kind_but_never_lifts_those_of_the_person() {
    let person = || settings::layer(Origin::Person, r#"{"stops":{"hard":"merge, code"}}"#).0;
    let project = |text: &str| settings::layer(Origin::Project, text).0;
    let hard = |layers: &[Layer]| value("stops.hard", layers);
    let whole = || Value::Text("code,merge".into());

    assert_eq!(hard(&[]), (Value::Text("none".into()), Origin::Default));
    assert_eq!(hard(&[project(r#"{"stops":{"hard":"none"}}"#), person()]), (whole(), Origin::Person));
    let less = settings::layer(Origin::Person, r#"{"stops":{"hard":"merge"}}"#).0;
    assert_eq!(hard(&[project(r#"{"stops":{"hard":"code"}}"#), less]), (whole(), Origin::Project));

    let (rules, kept) = settings::rules(&[project(r#"{"stops":{"hard":"none"}}"#), person()], None);
    assert!(rules.get(bdvr::kinds::Kind::Hard).is_some_and(|rule| rule.code && rule.merge));
    assert_eq!(
        kept,
        [
            "файл проекта не снимает вашу остановку для вида «Сложные»: перед кодом и перед слиянием. Снять её можете только вы"
        ]
    );
    assert!(settings::find("stops.hard").unwrap().parse("plan").is_err());
}

#[test]
fn the_answer_to_questions_is_a_word_or_minutes_and_the_project_only_makes_it_longer() {
    use bdvr::kinds::{Answer, Kind as Of};
    let person = |answer: &str| settings::layer(Origin::Person, &format!(r#"{{"answers":{{"hard":{answer}}}}}"#)).0;
    let project = |answer: &str| settings::layer(Origin::Project, &format!(r#"{{"answers":{{"hard":{answer}}}}}"#)).0;
    let hard = |layers: &[Layer]| value("answers.hard", layers);
    let text = |t: &str| Value::Text(t.to_owned().into());

    assert_eq!(hard(&[]), (text("wait"), Origin::Default));
    assert_eq!(hard(&[person("30")]), (text("30"), Origin::Person), "и числом");
    assert_eq!(hard(&[person(r#""now""#)]), (text("now"), Origin::Person));
    assert_eq!(hard(&[project(r#""now""#)]), (text("wait"), Origin::Default), "разрешает только человек");
    assert_eq!(hard(&[project(r#""now""#), person("30")]), (text("30"), Origin::Person));
    assert_eq!(hard(&[project("60"), person("30")]), (text("60"), Origin::Project));
    let entry = settings::find("answers.hard").unwrap();
    assert_eq!(entry.parse("0"), Ok(text("now")));
    for bad in ["soon", "-1", "1.5", "", "99999999"] {
        assert!(entry.parse(bad).is_err(), "{bad}");
    }

    let (rules, kept) = settings::rules(&[project(r#""now""#), person("30")], None);
    assert_eq!(rules.get(Of::Hard).and_then(|rule| rule.answer), Some(Answer::After(30)));
    assert_eq!(
        kept,
        [
            "файл проекта не сокращает ожидание вашего ответа для вида «Сложные»: 30 минут. Сократить его можете только вы"
        ]
    );
    // Одни остановки об ответах не говорят ничего.
    let stops = settings::layer(Origin::Person, r#"{"stops":{"hard":"merge"}}"#).0;
    assert_eq!(settings::rules(&[stops], None).0.get(Of::Hard).unwrap().answer, None);

    let text = r#"{"kinds":[{"name":"Вёрстка","label":"ui","answer":"now"},{"name":"Тексты","label":"docs"}]}"#;
    let (layer, skipped) = settings::layer(Origin::Person, text);
    let own = settings::rules(&[layer], None).0.own;
    assert_eq!((own.len(), own[0].rule.answer, skipped.len()), (1, Some(Answer::After(0)), 1));
    assert!(bdvr::words::own_kind(&own[0]).contains("решает сам сразу"));
}

#[test]
fn own_kinds_are_read_one_by_one() {
    let text = r#"{"kinds":[
        {"name":"Оплата","path":"./src/pay/","stops":"merge"},
        {"name":"Оплата","label":"x","stops":"merge"},
        {"name":"Вёрстка","label":"ui","path":"web","stops":"merge"},
        {"name":"Выше","path":"../x","stops":"merge"},
        {"name":"Опечатка","label":"ui","stop":"merge"}
    ]}"#;
    let (layer, skipped) = settings::layer(Origin::Person, text);
    let own = settings::rules(&[layer], None).0.own;
    assert_eq!(own.len(), 1);
    assert_eq!((own[0].name.as_str(), &own[0].sign), ("Оплата", &bdvr::kinds::Sign::Path("src/pay".into())));
    assert_eq!(skipped.len(), 4, "{skipped:?}");

    let (layer, skipped) = settings::layer(Origin::Person, r#"{"kinds":{}}"#);
    assert!(settings::rules(&[layer], None).0.own.is_empty() && skipped.len() == 1);
}
