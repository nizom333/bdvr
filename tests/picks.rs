//! Какая модель, усилие и советник достаются задаче по сложности и настройкам: без запуска Claude.

use bdvr::how::How;
use bdvr::rate::{Asked, Level, Plan};
use bdvr::settings::{self, Layer, Origin, Value};

const LEVELS: [Level; 3] = [Level::Simple, Level::Medium, Level::Hard];

fn how(flags: &[(&'static str, Value)], text: &str) -> How {
    let (file, skipped) = settings::layer(Origin::Person, text);
    assert_eq!(skipped, Vec::<String>::new());
    How::new(Layer::flags(flags.iter().cloned()), vec![file])
}

/// Модель, усилие и советник каждого уровня; «-» — не задаётся флагом.
fn picked(how: &How, asked: Asked) -> Vec<String> {
    let said = |v: Option<Option<&str>>| v.map_or("?".to_owned(), |v| v.unwrap_or("-").to_owned());
    LEVELS
        .map(|level| {
            let Plan { model, effort, advisor } = how.picks.plan(asked, Some(level));
            format!("{} {} {}", said(model), said(effort), said(advisor))
        })
        .to_vec()
}

fn asked(how: &How) -> Asked<'_> {
    Asked { model: how.model.as_deref(), effort: how.effort.as_deref(), advisor: how.advisor.as_deref() }
}

#[test]
fn untouched_settings_keep_todays_choice() {
    let how = how(&[], "{}");
    assert_eq!(picked(&how, asked(&how)), ["haiku low -", "sonnet medium -", "opus medium -"]);
}

#[test]
fn a_level_takes_its_model_effort_and_advisor_from_the_settings() {
    let how = how(
        &[],
        r#"{"models":{"simple":"account","medium":"claude-sonnet-5-5","hard":"fable"},
            "effort":{"simple":"model","medium":"high","hard":"max"},
            "advisor":{"simple":"opus","medium":"claude-opus-5-5","hard":"fable"}}"#,
    );
    // Советник, равный модели задачи, не ставится; неизвестной модели аккаунта он достаётся.
    assert_eq!(picked(&how, asked(&how)), ["- - opus", "claude-sonnet-5-5 high claude-opus-5-5", "fable max -"]);
}

#[test]
fn run_flags_beat_the_settings() {
    let text = r#"{"models":{"hard":"fable"},"effort":{"hard":"max"},"advisor":{"medium":"opus"}}"#;
    let settings = how(&[], text);
    let flags = Asked { model: Some("claude-x-1"), effort: Some("auto"), advisor: Some("off") };
    assert_eq!(picked(&settings, flags), ["claude-x-1 low -", "claude-x-1 medium -", "claude-x-1 medium -"]);
    let flags = Asked { model: None, effort: Some("model"), advisor: Some("auto") };
    assert_eq!(picked(&settings, flags), ["haiku - -", "sonnet - opus", "fable - -"]);
    // `--effort auto` из командной строки — встроенное по сложности, а не `effort.*`.
    let named = how(&[("queue.effort", Value::Text("auto".into()))], text);
    assert_eq!(picked(&named, asked(&named))[2], "fable medium -");
    // То же слово в файле — по настройкам уровней; другое — всем сразу.
    let auto = how(&[], r#"{"queue":{"effort":"auto"},"effort":{"hard":"max"}}"#);
    assert_eq!(picked(&auto, asked(&auto))[2], "opus max -");
    let all = how(&[], r#"{"queue":{"effort":"xhigh"},"effort":{"hard":"max"}}"#);
    assert_eq!(picked(&all, asked(&all))[2], "opus xhigh -");
}

#[test]
fn an_unrated_task_waits_for_the_rating_or_goes_as_medium_without_it() {
    let on = how(&[], r#"{"advisor":{"hard":"fable"}}"#);
    let plan = on.picks.plan(Asked::default(), None);
    assert_eq!((plan.model, plan.effort, plan.advisor), (None, None, None));
    // Ответ один при любой оценке — ждать её незачем.
    let none = how(&[], "{}");
    assert_eq!(none.picks.plan(Asked::default(), None).advisor, Some(None));
    let same = none.picks.plan(Asked { model: Some("opus"), effort: Some("high"), advisor: None }, None);
    assert_eq!((same.model, same.effort), (Some(Some("opus")), Some(Some("high"))));

    let off = how(&[], r#"{"rate":{"enabled":false},"models":{"medium":"fable"}}"#);
    let plan = off.picks.plan(Asked::default(), None);
    assert_eq!((plan.model, plan.effort, plan.advisor), (Some(Some("fable")), Some(Some("medium")), Some(None)));
}

#[test]
fn a_queue_saved_before_the_choice_settings_keeps_todays_choice() {
    let old = r#"{"parallel":1,"ask":false,"prompt":"/x {id}","model":null,"branch":null,"no_branch":false}"#;
    let how: How = serde_json::from_str(old).unwrap();
    assert_eq!(picked(&how, asked(&how)), ["haiku low -", "sonnet medium -", "opus medium -"]);
    assert!(how.picks.rating);
}

#[test]
fn a_model_is_an_alias_or_a_name_without_spaces() {
    let parse = |key: &str, text: &str| settings::find(key).unwrap().parse(text);
    for good in ["haiku", "fable", "account", "claude-opus-5-5", "glm-4.6[1m]", "us.anthropic.claude-v1:0"] {
        assert!(parse("models.medium", good).is_ok(), "{good}");
    }
    for bad in ["", "opus 5", "-p", "a\tb", "a\u{7}b", "none"] {
        let said = parse("models.medium", bad).unwrap_err();
        assert!(said.contains("models.medium") && said.contains("account"), "{bad:?}: {said}");
    }
    assert!(parse("advisor.hard", "none").is_ok() && parse("advisor.hard", "opus").is_ok());
    assert!(parse("advisor.hard", "account").is_err());
    assert!(parse("rate.model", "account").is_ok() && parse("rate.model", "none").is_err());
    assert!(parse("effort.hard", "max").is_ok() && parse("effort.hard", "model").is_ok());
    assert!(parse("effort.hard", "auto").is_err());
}
