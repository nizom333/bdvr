//! С чем запускается очередь и что `resume` берёт из настроек заново.

use bdvr::board::{Board, Demand};
use bdvr::config::Stamp;
use bdvr::engine::{Patience, Queue};
use bdvr::flow::{Flow, Land, Push};
use bdvr::forest::Target;
use bdvr::hours::Week;
use bdvr::how::{self, How, Uncalled};
use bdvr::kinds::{Answer, Kind, Rules};
use bdvr::settings::{self, Checks, Layer, Origin, Value};
use jiff::Timestamp;

fn file(text: &str) -> Vec<Layer> {
    vec![settings::layer(Origin::Person, text).0]
}

fn flags(named: &[(&'static str, Value)]) -> Layer {
    Layer::flags(named.iter().cloned())
}

#[test]
fn a_flag_beats_the_file_and_the_file_beats_the_default() {
    let how = How::new(flags(&[]), vec![]);
    assert_eq!((how.parallel, how.ask, how.pace, how.quiet), (1, false, false, false));
    assert!(!how.ahead);
    assert_eq!((how.cap, how.cap_tokens, how.min_free, how.fresh_above), (40, 20, 5, None));
    assert_eq!(how.cap_tokens_bug, 3);
    assert_eq!((how.prompt.as_str(), how.effort.as_deref(), how.base), ("/bdvr-implement {id}", None, None));

    let text = r#"{"queue":{"parallel":3,"ask":true,"pace":true,"cap":7,"cap_tokens":2,"cap_tokens_bug":1,"min_free":0,
        "fresh_above":90,"quiet":true,"prompt":"/mine {id}","effort":"model","base":"main"}}"#;
    let how = How::new(flags(&[]), file(text));
    assert_eq!((how.parallel, how.ask, how.pace, how.quiet), (3, true, true, true));
    assert_eq!((how.cap, how.cap_tokens, how.min_free, how.fresh_above), (7, 2, 0, Some(90)));
    assert_eq!(how.cap_tokens_bug, 1);
    assert_eq!(
        (how.prompt.as_str(), how.effort.as_deref(), how.base.as_deref()),
        ("/mine {id}", Some("model"), Some("main"))
    );

    assert!(How::new(flags(&[]), file(r#"{"queue":{"ahead":true}}"#)).ahead);
    assert!(!how.land_groups);
    assert!(How::new(flags(&[]), file(r#"{"queue":{"land_groups":true}}"#)).land_groups);

    let named = [("queue.parallel", Value::Int(2)), ("queue.ask", Value::Bool(false)), ("queue.cap", Value::Unset)];
    let how = How::new(flags(&named), file(text));
    assert_eq!((how.parallel, how.ask, how.cap), (2, false, 7));
}

#[test]
fn tries_and_time_limits_come_from_the_files_and_resume_reads_them_again() {
    let set = r#"{"queue":{"launches":5,"fixes":0,"silence":90,"stronger":true,
        "whole_fixes":0,"remerges":4,"split":true},
        "checks":{"task_minutes":45,"final_minutes":200,"accept_minutes":9}}"#;
    let mut how = How::new(flags(&[]), file(set));
    let asked =
        Patience { launches: 5, fixes: 0, silence: 90, stronger: true, whole_fixes: 0, remerges: 4, split: true };
    let limits = Checks { task_minutes: 45, final_minutes: 200, accept_minutes: 9 };
    assert_eq!((how.patience, how.checks), (asked, limits));
    assert_eq!(how.revise(None, &file(set)), Vec::<String>::new());
    let said = how.revise(None, &[]);
    assert_eq!((how.patience, how.checks), (Patience::default(), Checks::default()));
    assert_eq!(said.len(), 10, "{said:?}");
    assert!(said.contains(&"настройка queue.stronger: было да, стало нет".to_owned()), "{said:?}");
    assert!(said.contains(&"настройка checks.task_minutes: было 45, стало 20".to_owned()), "{said:?}");

    // Доска, записанная до этих настроек.
    let old: How =
        serde_json::from_str(r#"{"parallel":1,"ask":false,"prompt":"","model":null,"branch":null,"no_branch":false}"#)
            .unwrap();
    assert_eq!((old.patience, old.checks), (Patience::default(), Checks::default()));
}

#[test]
fn resume_takes_only_what_was_changed_in_the_settings() {
    let three = r#"{"queue":{"parallel":3}}"#;
    let mut how = How::new(flags(&[("queue.parallel", Value::Int(2)), ("queue.ask", Value::Bool(true))]), file(three));
    // Файл тот же: флаги запуска остаются.
    assert_eq!(how.revise(None, &file(three)), Vec::<String>::new());
    assert_eq!((how.parallel, how.ask), (2, true));

    let said = how.revise(None, &file(r#"{"queue":{"parallel":1,"ask":true,"cap":5,"prompt":"/new {id}"}}"#));
    assert_eq!((how.parallel, how.ask, how.cap), (1, true, 40), "остальное очередь не меняет");
    assert_eq!(how.prompt, "/bdvr-implement {id}");
    assert_eq!(said, ["настройка queue.parallel: было 2, стало 1"]);

    // Убранная из файла настройка — тоже перемена: снова умолчание.
    let said = how.revise(None, &[]);
    assert_eq!((how.parallel, how.ask), (1, false));
    assert_eq!(said, ["настройка queue.ask: было да, стало нет"]);

    let said = how.revise(Some(3), &[]);
    assert_eq!(said, ["настройка queue.parallel: было 1, стало 3"]);
    assert_eq!(how.revise(None, &[]), Vec::<String>::new());
    assert_eq!(how.parallel, 3, "флаг resume переживает следующий resume");
}

#[test]
fn resume_takes_a_new_week_limit_like_parallel() {
    assert_eq!(How::new(flags(&[]), vec![]).week_limit, 85);
    let named = flags(&[("queue.week_limit", Value::Int(50))]);
    let mut how = How::new(named, file(r#"{"queue":{"week_limit":70}}"#));
    assert_eq!(how.week_limit, 50);
    assert_eq!(how.revise(None, &file(r#"{"queue":{"week_limit":70}}"#)), Vec::<String>::new());
    assert_eq!(how.week_limit, 50, "файл тот же: флаг запуска остаётся");
    let said = how.revise(None, &file(r#"{"queue":{"week_limit":95}}"#));
    assert_eq!((how.week_limit, said), (95, vec!["настройка queue.week_limit: было 50, стало 95".to_owned()]));

    let old = r#"{"parallel":1,"ask":false,"prompt":"/x {id}","model":null,"branch":null,"no_branch":false}"#;
    let mut how: How = serde_json::from_str(old).unwrap();
    assert_eq!((how.week_limit, how.revise(None, &[])), (85, Vec::<String>::new()));
}

#[test]
fn a_project_file_never_raises_the_limit_of_a_running_queue() {
    let project = |n: u32| {
        let text = format!(r#"{{"queue":{{"week_limit":{n}}}}}"#);
        vec![settings::layer(Origin::Project, &text).0]
    };
    let mut how = How::new(flags(&[("queue.week_limit", Value::Int(10))]), vec![]);
    how.revise(None, &project(70));
    assert_eq!(how.week_limit, 10, "флаг строже того, что назвал проект");
    how.revise(None, &project(5));
    assert_eq!(how.week_limit, 5, "понизить проект может");

    how.revise(None, &project(70));
    assert_eq!(how.week_limit, 10, "после понижения проектом флаг не забыт");

    // Флаг, совпавший с файлом, — всё равно флаг.
    let mut how = How::new(flags(&[("queue.week_limit", Value::Int(50))]), project(50));
    how.revise(None, &project(70));
    assert_eq!(how.week_limit, 50);

    // Без флага очередь идёт за файлами: проект вправе вернуть то, что сам понизил.
    let mut how = How::new(flags(&[]), project(50));
    how.revise(None, &project(70));
    assert_eq!(how.week_limit, 70);
}

#[test]
fn resume_takes_the_order_of_branches_anew() {
    let mut how = How::new(flags(&[]), vec![]);
    how.open = Some("develop".into());
    assert_eq!(
        (how.flow.clone(), how.flow.online()),
        (Flow::default(), false),
        "без спроса на сервер ничего не уходит"
    );
    let ask = file(r#"{"git":{"land":"ask","push":"all","release":"master"}}"#);
    let said = how.reflow(&ask, Some("develop"));
    assert_eq!((how.flow.land, how.flow.push), (Land::Ask, Push::All));
    assert_eq!(
        said,
        [
            "настройка git.land: было auto, стало ask",
            "настройка git.push: было none, стало all",
            "настройка git.release: было —, стало master"
        ]
    );

    let trusting = file(r#"{"git":{"land":"ask","push":"all","release":"master","secrets":false}}"#);
    assert_eq!(how.reflow(&trusting, Some("develop")), ["настройка git.secrets: было да, стало нет"]);
    assert!(how.flow.trusting);
    how.reflow(&ask, Some("develop"));

    // Файл проекта читают из открытой ветки: на чужой он другой, и остановка перед слиянием пропала бы молча.
    for open in [Some("master"), None] {
        let said = how.reflow(&[], open);
        assert!(how.flow.land == Land::Ask && said.len() == 1 && said[0].contains("git switch develop"), "{said:?}");
    }
    assert_eq!(how.reflow(&ask, Some("rel")), Vec::<String>::new(), "в общей ветке порядок тот же");
    assert_eq!((how.reflow(&[], Some("develop")).len(), how.flow.land), (3, Land::Auto));

    // Без ветки сравнивают сам коммит. Начала очередь прежняя версия — с чего, неизвестно, и это тоже чужое.
    let commit = "0123456789abcdef0123456789abcdef01234567";
    let mut how = How::new(flags(&[]), ask.clone());
    how.open = Some(commit.into());
    let said = how.reflow(&[], Some("develop"));
    assert!(how.flow.land == Land::Ask && said[0].contains("git switch --detach 01234567,"), "{said:?}");
    how.open = None;
    let said = how.reflow(&[], Some(commit));
    assert!(how.flow.land == Land::Ask && said[0].contains("на 01234567, а с чего начата очередь"), "{said:?}");
    how.open = Some(commit.into());
    assert_eq!((how.reflow(&[], Some(commit)).len(), how.flow.land), (3, Land::Auto));

    // Основную ветку начатая очередь помнит: с новым порядком её готовое ушло бы прямо в ветку выпусков.
    let mut how = How::new(flags(&[]), file(r#"{"queue":{"base":"main"}}"#));
    how.open = Some("main".into());
    let said = how.reflow(&file(r#"{"queue":{"base":"develop"},"git":{"release":"main"}}"#), Some("main"));
    assert!(how.flow.release.is_none() && said.len() == 1, "{said:?}");
    assert!(said[0].contains("была main, стала develop") && said[0].contains("bdvr stop"), "{said:?}");

    // Флаг `--base` запуска основную ветку проекта не меняет.
    let how = How::new(flags(&[("queue.base", Value::Text("master".into()))]), file(r#"{"queue":{"base":"dev"}}"#));
    assert_eq!((how.base.as_deref(), how.flow.base.as_deref()), (Some("master"), Some("dev")));

    // Доска, записанная до этих настроек.
    let old = r#"{"parallel":1,"ask":false,"prompt":"","model":null,"branch":null,"no_branch":false}"#;
    assert_eq!(serde_json::from_str::<How>(old).unwrap().flow, Flow::default());
}

#[test]
fn resume_takes_the_review_settings_anew() {
    let mut how = How::new(flags(&[]), file(r#"{"review":{"model":"claude-opus-5-55"}}"#));
    let said = how.revise(None, &file(r#"{"review":{"model":"sonnet","budget":3}}"#));
    assert_eq!((how.review.model.as_str(), how.review.budget), ("sonnet", 3));
    assert_eq!(
        said,
        ["настройка review.model: было claude-opus-5-55, стало sonnet", "настройка review.budget: было 10, стало 3"]
    );
}

#[test]
fn resume_takes_the_smaller_limits_and_the_effort_of_fixes() {
    let mut how = How::new(flags(&[]), vec![]);
    let said = how.revise(None, &file(r#"{"review":{"fixes_effort":"high","small_budget":3,"medium_budget":7}}"#));
    let rules = &how.review;
    assert_eq!((rules.fixes_effort.as_str(), rules.small_budget, rules.medium_budget), ("high", 3, 7));
    assert_eq!(
        said,
        [
            "настройка review.fixes_effort: было medium, стало high",
            "настройка review.small_budget: было 2, стало 3",
            "настройка review.medium_budget: было 5, стало 7"
        ]
    );
}

#[test]
fn a_queue_from_before_the_settings_takes_the_named_ones() {
    let old = r#"{"parallel":2,"ask":false,"prompt":"/x {id}","model":null,"branch":null,"no_branch":false}"#;
    let mut how: How = serde_json::from_str(old).unwrap();
    assert_eq!(how.revise(None, &[]), Vec::<String>::new());
    assert_eq!((how.parallel, how.cap), (2, 40));
    let mut how: How = serde_json::from_str(old).unwrap();
    how.revise(None, &file(r#"{"queue":{"parallel":3}}"#));
    assert_eq!(how.parallel, 3);
}

#[test]
fn resume_takes_the_new_word_about_accepting_changes() {
    let on = r#"{"queue":{"accept_changes":true}}"#;
    let mut how = How::new(flags(&[]), vec![]);
    assert!(!how.accept_changes);
    let said = how.revise(None, &file(on));
    assert!(how.accept_changes);
    assert_eq!(said, ["настройка queue.accept_changes: было нет, стало да"]);

    // Флаг запуска стоит, пока настройку не тронули; сказанное человеком «нет» отменяет и его.
    let mut how = How::new(flags(&[("queue.accept_changes", Value::Bool(true))]), vec![]);
    assert_eq!(how.revise(None, &[]), Vec::<String>::new());
    assert!(how.accept_changes);
    let said = how.revise(None, &file(r#"{"queue":{"accept_changes":false}}"#));
    assert!(!how.accept_changes);
    assert_eq!(said, ["настройка queue.accept_changes: было да, стало нет"]);
}

#[test]
fn the_choice_of_the_window_outlives_resume_until_the_project_forbids_it() {
    let dir = tempfile::TempDir::new().unwrap();
    let board = Board::open(dir.path(), dir.path()).unwrap();
    let mut how = How::new(flags(&[]), vec![]);
    how.review.enabled = false;
    board.put(how::KEY, &how).unwrap();
    // Ревью выключено: убранный тест после очереди никто не увидит.
    assert_eq!(how::call(&board, &[], true, false).unwrap(), Some(Uncalled::NoReview));
    how.review.enabled = true;
    board.put(how::KEY, &how).unwrap();

    assert_eq!(how::call(&board, &[], true, false).unwrap(), None);
    let mut how = board.note::<How>(how::KEY).unwrap().unwrap();
    assert!(how.accepts());
    assert_eq!(how.revise(None, &[]), Vec::<String>::new());
    assert!(how.accepts());

    let forbid = [settings::layer(Origin::Project, r#"{"queue":{"accept_changes":false}}"#).0];
    how.revise(None, &forbid);
    assert!(!how.accept_changes);
    assert_eq!(how.called, None);
}

#[test]
fn a_second_resume_does_not_forget_the_unagreed_file_of_the_first() {
    let dir = tempfile::TempDir::new().unwrap();
    let board = Board::open(dir.path(), dir.path()).unwrap();
    let file = |text: &str| Stamp { link: None, text: Some(text.to_owned()) };
    let kept = || board.note::<Vec<Stamp>>(how::LOADED).unwrap().unwrap();
    board.put(how::PERSON, &file("{}")).unwrap();
    let (off, other) = (file(r#"{"review":{"enabled":false}}"#), file(r#"{"queue":{"cap":5}}"#));
    for read in [&off, &other, &file("{ }"), &off] {
        how::keep_loaded(&board, read, false).unwrap();
    }
    assert_eq!(kept(), [off.clone(), other.clone()]);
    how::keep_loaded(&board, &other, true).unwrap();
    assert_eq!(kept(), [other]);
}

#[test]
fn the_session_settings_go_with_the_queue_and_resume_reads_them_again() {
    let set = r#"{"session":{"compact":"300000","mcp":true,"keep_plugins":"figma,lsp","tests":"later"},"review":{"security_stop":false}}"#;
    let mut how = How::new(flags(&[]), file(set));
    assert_eq!((how.session.compact.as_str(), how.session.mcp), ("300000", true));
    assert_eq!(how.session.keep_plugins, ["figma", "lsp"]);
    assert!(!how.session.security_stop);
    // Только там, где эпик потом проверят целиком.
    let epic = Target::Epic("shop-5".into());
    assert!(how.tests_later(&epic) && !how.tests_later(&Target::Group("rel".into())));
    how.no_branch = true;
    assert!(!how.tests_later(&epic));
    let said = how.revise(None, &[]);
    assert!(said.contains(&"настройка session.tests: было later, стало part".to_owned()), "{said:?}");
    assert_eq!(how.session, settings::Session::default());
    assert!(said.contains(&"настройка session.keep_plugins: было figma,lsp, стало —".to_owned()), "{said:?}");
    assert!(said.contains(&"настройка review.security_stop: было нет, стало да".to_owned()), "{said:?}");
}

#[test]
fn resume_takes_the_call_command_the_person_has_now() {
    let mine = r#"{"queue":{"call_command":"/bin/mine"}}"#;
    let mut how = How::new(Layer::flags([]), Vec::new());
    how.revise(None, &file(mine));
    assert_eq!(how.call_command.as_deref(), Some("/bin/mine"));
    how.revise(None, &[]);
    assert_eq!(how.call_command, None);
}

#[test]
fn resume_takes_the_hours_the_person_has_now() {
    let mut how = How::new(Layer::flags([]), Vec::new());
    assert_eq!(how.hours, Week::ALWAYS);
    let said = how.revise(None, &file(r#"{"queue":{"hours":"mon-fri 23-9"}}"#));
    assert_eq!(how.hours, "mon-fri 23-9".parse().unwrap());
    assert_eq!(said, ["настройка queue.hours: было —, стало mon-fri 23-9"]);
}

#[test]
fn a_remembered_choice_does_not_pass_risky_places_without_the_review() {
    let dir = tempfile::TempDir::new().unwrap();
    let board = Board::open(dir.path(), dir.path()).unwrap();
    assert_eq!(how::call(&board, &[], true, false).unwrap(), None);

    // Следующий `run --no-review` берёт выбор с доски: окно говорит «на важном», и слияние ждёт.
    let mut how = How::new(flags(&[]), vec![]);
    how.called = board.note::<Option<bool>>(how::CALL).unwrap().flatten();
    how.no_review = true;
    how.follow(&[]);
    assert!(!how.accepts());
    assert!(!how.passes_risky());
    how.no_review = false;
    assert!(how.passes_risky());

    // Флаг запуска называет рискованные места и без ревью, как и раньше.
    (how.called, how.no_review) = (None, true);
    assert!(how.passes_risky());
}

#[test]
fn rules_chosen_on_the_board_replace_the_file_of_the_person_but_not_of_the_project() {
    let dir = tempfile::TempDir::new().unwrap();
    let board = Board::open(dir.path(), dir.path()).unwrap();
    let files = [
        settings::layer(Origin::Project, r#"{"stops":{"bug":"code"}}"#).0,
        settings::layer(Origin::Person, r#"{"stops":{"hard":"merge"}}"#).0,
    ];
    let how = How::new(flags(&[]), files.to_vec());
    let of = |rules: &Rules| [Kind::Hard, Kind::Bug].map(|k| rules.get(k).unwrap_or_default().text());
    assert_eq!(of(&how.rules), ["merge", "code"]);
    board.put(how::KEY, &how).unwrap();

    let chosen = Rules::default();
    assert_eq!(of(&how::call_rules(&board, &files, Some(chosen)).unwrap()), ["none", "code"]);
    let mut how = board.note::<How>(how::KEY).unwrap().unwrap();
    // Переживает `resume`, а правка файла проекта доходит — но не из чужой ветки.
    how.rerule(&files, None);
    assert_eq!(of(&how.rules), ["none", "code"]);
    let said = how.rerule(&files[1..], Some("other"));
    assert_eq!(of(&how.rules), ["none", "code"]);
    assert!(said.len() == 1 && said[0].contains("не та ветка"), "{said:?}");
    let said = how.rerule(&files[1..], None);
    assert_eq!(of(&how.rules), ["none", "none"]);
    assert_eq!(said, ["настройка stops.bug: было code, стало none"]);

    assert_eq!(of(&how::call_rules(&board, &files, None).unwrap()), ["merge", "code"]);

    // Идущей очереди правила передают, только когда у неё другие.
    let how = board.note::<How>(how::KEY).unwrap().unwrap();
    let mut queue = Queue::new(Target::Project, Timestamp::now());
    (queue.rules, queue.kept) = (how.rules.clone(), how.project_rules.clone());
    board.save(&queue).unwrap();
    how::send_rules(&board, &how).unwrap();
    assert!(board.demands().unwrap().is_empty());
    queue.rules = Rules::default();
    board.save(&queue).unwrap();
    how::send_rules(&board, &how).unwrap();
    assert!(matches!(&board.demands().unwrap()[..], [(_, Demand::Rules { rules, .. })] if *rules == how.rules));
}

#[test]
fn a_changed_answer_to_questions_is_named_and_another_branch_does_not_shorten_it() {
    let file = |origin, answer: &str| settings::layer(origin, &format!(r#"{{"answers":{{"hard":"{answer}"}}}}"#)).0;
    let files = |project, person| vec![file(Origin::Project, project), file(Origin::Person, person)];
    let mut how = How::new(flags(&[]), files("60", "now"));
    let hard = |how: &How| how.rules.get(Kind::Hard).and_then(|rule| rule.answer);
    assert_eq!(hard(&how), Some(Answer::After(60)));

    how.rerule(&files("5", "now"), Some("other"));
    assert_eq!(hard(&how), Some(Answer::After(60)), "файл проекта из чужой ветки");
    assert_eq!(how.rerule(&files("5", "now"), None), ["настройка answers.hard: было 60, стало 5"]);
    assert_eq!(how.rerule(&files("5", "wait"), None).first().unwrap(), "настройка answers.hard: было 5, стало wait");
}

#[test]
fn a_board_of_the_former_version_has_no_rules() {
    let mut old = serde_json::to_value(How::new(flags(&[]), vec![])).unwrap();
    let fields = old.as_object_mut().unwrap();
    assert!(fields.remove("rules").is_some() && fields.remove("chosen_rules").is_some());
    let how: How = serde_json::from_value(old).unwrap();
    assert!(how.rules.idle() && how.chosen_rules.is_none());
}
