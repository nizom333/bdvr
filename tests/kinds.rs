//! Правила «когда звать» по видам задач: какого вида задача и где её остановить.

use bdvr::kinds::{self, Answer, Before, Kind, Own, Past, Rule, Rules, Sign, Touched};
use bdvr::model::Issue;
use bdvr::rate::Level;
use serde_json::{Value, json};

const CODE: Rule = Rule { code: true, check: false, accept: false, merge: false, answer: None };
const MERGE: Rule = Rule { code: false, check: false, accept: false, merge: true, answer: None };

fn task(more: Value) -> Issue {
    let mut all = json!({"id": "a", "title": "a", "status": "open"});
    all.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    serde_json::from_value(all).unwrap()
}

fn rules(named: &[(Kind, Rule)]) -> Rules {
    let mut rules = Rules::default();
    named.iter().for_each(|(kind, rule)| rules.set(*kind, *rule));
    rules
}

/// Где встанет задача, ещё не изменившая ни файла: перед кодом и перед слиянием.
fn stops(is: &Issue, rules: &Rules) -> (bool, bool) {
    (
        kinds::before_code(is, false, rules, false),
        kinds::before(Before::Merge, is, false, rules, None, &Touched::default()),
    )
}

fn whole(kind: Kind) -> Rules {
    rules(&[(kind, CODE.join(MERGE))])
}

#[test]
fn every_kind_is_known_by_labels_type_and_declared_files() {
    let changes = |path: &str| json!({"description": format!("## Where to look\n- Change: `{path}`")});
    let cases = [
        (Kind::Simple, json!({"labels": ["complexity:simple"]})),
        (Kind::Medium, json!({"labels": ["complexity:medium"]})),
        (Kind::Medium, json!({})),
        (Kind::Hard, json!({"labels": ["complexity:hard"]})),
        (Kind::Bug, json!({"issue_type": "bug"})),
        (Kind::Money, json!({"labels": ["risk:high"]})),
        (Kind::Money, changes("src/auth/login.rs")),
        (Kind::Database, changes("db/migrations/1.sql")),
        (Kind::Checks, changes(".claude/settings.json")),
    ];
    for (kind, sign) in cases {
        assert_eq!(stops(&task(sign.clone()), &whole(kind)), (true, true), "{kind:?} {sign}");
    }
    let plain = task(json!({"labels": ["complexity:simple"], "issue_type": "task"}));
    for kind in Kind::ALL.into_iter().filter(|k| *k != Kind::Simple) {
        assert_eq!(stops(&plain, &whole(kind)), (false, false), "{kind:?}");
    }
}

#[test]
fn a_task_of_several_kinds_stops_at_every_stop_of_each() {
    let rules = rules(&[(Kind::Hard, CODE), (Kind::Bug, MERGE)]);
    let both = task(json!({"labels": ["complexity:hard"], "issue_type": "bug"}));
    assert_eq!(stops(&both, &rules), (true, true));
    assert_eq!(stops(&task(json!({"labels": ["complexity:hard"]})), &rules), (true, false));
}

#[test]
fn own_kind_is_known_by_a_label_or_a_path() {
    let own = |sign| {
        let mut rules = Rules::default();
        rules.own.push(Own { name: "Оплата".into(), sign, rule: MERGE });
        rules
    };
    let labelled = task(json!({"labels": ["billing"]}));
    assert_eq!(stops(&labelled, &own(Sign::Label("billing".into()))), (false, true));
    assert_eq!(stops(&labelled, &own(Sign::Label("bill".into()))), (false, false));

    let by_path = own(Sign::Path("src/pay".into()));
    for (path, held) in [("src/pay/card.rs", true), ("shop/src/Pay/card.rs", true), ("src/payload.rs", false)] {
        let touched = Touched { paths: vec![path.into()], checks: false };
        assert_eq!(kinds::before(Before::Merge, &task(json!({})), false, &by_path, None, &touched), held, "{path}");
    }
}

#[test]
fn the_mode_of_the_task_beats_rules_and_always_still_works() {
    let rules = whole(Kind::Medium);
    assert_eq!(stops(&task(json!({"labels": ["mode:auto"]})), &rules), (false, false));
    assert_eq!(stops(&task(json!({"labels": ["stop:merge"]})), &rules), (false, true));

    let plain = task(json!({}));
    assert!(kinds::before_code(&plain, true, &Rules::default(), false));
    assert!(kinds::before(Before::Merge, &plain, true, &Rules::default(), None, &Touched::default()));
    assert_eq!(stops(&plain, &Rules::default()), (false, false));
    assert!(!kinds::before_code(&plain, false, &rules, true), "код уже есть");
}

#[test]
fn a_level_changed_during_the_work_does_not_lift_the_stop() {
    let now_simple = task(json!({"labels": ["complexity:simple"]}));
    let held = |begun| kinds::before(Before::Merge, &now_simple, false, &whole(Kind::Hard), begun, &Touched::default());
    assert!(held(Some(Level::Hard)));
    assert!(!held(Some(Level::Simple)));
}

#[test]
fn the_project_only_adds_stops_and_rules_of_another_version_are_read() {
    let person = rules(&[(Kind::Hard, MERGE)]);
    let project = rules(&[(Kind::Hard, CODE), (Kind::Bug, CODE)]);
    let all = person.with(&project);
    assert_eq!((all.get(Kind::Hard), all.get(Kind::Bug)), (Some(CODE.join(MERGE)), Some(CODE)));
    assert_eq!(person.kept(&project), [("stops.hard".to_owned(), MERGE)]);
    assert!(person.kept(&person).is_empty());

    let newer = json!({"known": {"stops.hard": {"code": true, "deploy": true}, "stops.next": {}}, "later": 1});
    assert_eq!(serde_json::from_value::<Rules>(newer).unwrap().get(Kind::Hard), Some(CODE));
}

#[test]
fn stops_before_the_check_and_the_acceptance_come_only_from_the_kind() {
    let middle = Rule { check: true, accept: true, ..Rule::default() };
    assert_eq!(Rule::parse("accept, check"), Some(middle));
    assert_eq!(middle.text(), "check,accept");
    let rules = rules(&[(Kind::Hard, middle)]);
    let at = |labels: Value, always| {
        let is = task(json!({ "labels": labels }));
        Before::ALL.map(|step| kinds::before(step, &is, always, &rules, None, &Touched::default()))
    };
    assert_eq!(at(json!(["complexity:hard"]), false), [true, true, false]);
    assert_eq!(at(json!(["complexity:hard", "stop:merge"]), false).last(), Some(&true));
    assert_eq!(at(json!(["complexity:hard", "mode:auto"]), false), [false; 3], "свой режим задачи главнее вида");
    assert_eq!(at(json!(["complexity:simple"]), true), [false, false, true], "«всегда» — это план и слияние");
}

#[test]
fn consent_to_one_step_is_not_consent_to_another() {
    for step in Before::ALL {
        let consent = step.consent("ab12");
        let taken = Before::ALL.map(|other| other.agreed(&consent));
        assert_eq!(taken, Before::ALL.map(|other| (other == step).then_some("ab12")));
        assert_eq!(step.agreed("tests/a.rs"), None, "согласие убрать тест");
    }
}

fn says(answer: Answer) -> Rule {
    Rule { answer: Some(answer), ..Rule::default() }
}

/// Через сколько минут агент решит вопрос сам; `None` — ждёт человека.
fn decides(is: &Issue, rules: &Rules, asked: &str) -> Option<u32> {
    kinds::decides(is, false, rules, &Past::default(), asked)
}

const COLOUR: &str = "Кнопка синяя или зелёная? Советую синюю";

#[test]
fn a_question_waits_for_the_person_until_the_rule_of_the_kind_says_otherwise() {
    let hard = task(json!({"labels": ["complexity:hard"]}));
    let after = |n| rules(&[(Kind::Hard, says(Answer::After(n)))]);
    assert_eq!(decides(&hard, &Rules::default(), COLOUR), None);
    assert_eq!(decides(&hard, &after(30), COLOUR), Some(30));
    assert_eq!(decides(&hard, &after(0), COLOUR), Some(0), "сразу");
    assert_eq!(decides(&task(json!({"labels": ["complexity:simple"]})), &after(0), COLOUR), None, "другой вид");

    // Нескольких видов — по самому строгому, а несказанное — это «ждать».
    let bug = task(json!({"labels": ["complexity:hard"], "issue_type": "bug"}));
    assert_eq!(decides(&bug, &after(10), COLOUR), None, "о багах не сказано");
    assert_eq!(decides(&bug, &rules(&[(Kind::Bug, says(Answer::After(10)))]), COLOUR), None, "о сложных не сказано");
    // Метку сменили посреди работы: о втором уровне тоже должно быть сказано.
    let past = Past { begun: Some(Level::Medium), ..Past::default() };
    assert_eq!(kinds::decides(&hard, false, &after(10), &past, COLOUR), None);
    // Свой вид, о вопросах которого сказаны только остановки.
    let mut own = after(10);
    own.own.push(Own { name: "Вёрстка".into(), sign: Sign::Label("ui".into()), rule: CODE });
    assert_eq!(decides(&task(json!({"labels": ["complexity:hard", "ui"]})), &own, COLOUR), None);
    let mut both = after(10);
    both.set(Kind::Bug, says(Answer::After(60)));
    assert_eq!(decides(&bug, &both, COLOUR), Some(60));
    both.set(Kind::Bug, says(Answer::Wait));
    assert_eq!(decides(&bug, &both, COLOUR), None);
}

#[test]
fn a_risky_question_waits_until_its_own_kind_allows_it() {
    let plain = || task(json!({}));
    let allowed = |risky: Option<Kind>| {
        let mut all = rules(&[(Kind::Medium, says(Answer::After(5)))]);
        risky.into_iter().for_each(|kind| all.set(kind, says(Answer::After(20))));
        all
    };
    let asked = [
        (Kind::Money, "Сколько брать за подписку?"),
        (Kind::Money, "Оплату проводить сразу?"),
        (Kind::Money, "Пускать ли без пароля?"),
        (Kind::Money, "Should the login expire?"),
        (Kind::Money, "Сколько живёт userSession?"),
        (Kind::Money, "Куда вести после signIn?"),
        (Kind::Database, "Менять схему таблицы заказов?"),
        (Kind::Database, "Удалить старые записи пользователей?"),
        (Kind::Database, "Drop the old rows?"),
        (Kind::Database, "Вызывать ли dropTable при установке?"),
        (Kind::Checks, "Тест падает: убрать его или чинить?"),
        (Kind::Checks, "Отключить проверку формата?"),
        (Kind::Checks, "Skip the failing test?"),
    ];
    for (kind, text) in asked {
        assert_eq!(decides(&plain(), &allowed(None), text), None, "{text}");
        assert_eq!(decides(&plain(), &allowed(Some(kind)), text), Some(20), "{text}");
    }
    for text in [COLOUR, "Какой автор у страницы?", "Назвать поле name или title?", "Какой тест написать первым?"]
    {
        assert_eq!(decides(&plain(), &allowed(None), text), Some(5), "{text}");
    }

    // Вид виден и по самой задаче, и по тому, что она уже изменила.
    let risky = task(json!({"labels": ["risk:high"]}));
    assert_eq!(decides(&risky, &allowed(None), COLOUR), None);
    assert_eq!(decides(&risky, &allowed(Some(Kind::Money)), COLOUR), Some(20));
    let touched = Touched { paths: vec!["db/migrations/1.sql".into()], checks: false };
    for past in [Past { touched, ..Past::default() }, Past { risky: true, ..Past::default() }] {
        assert_eq!(kinds::decides(&plain(), false, &allowed(None), &past, COLOUR), None, "{past:?}");
    }
}

#[test]
fn a_task_the_person_leads_by_steps_and_a_question_left_to_them_wait() {
    let all = rules(&[(Kind::Medium, says(Answer::After(0)))]);
    for (labels, minutes) in
        [(json!(["mode:steps"]), None), (json!(["stop:merge"]), None), (json!(["mode:auto"]), Some(0))]
    {
        assert_eq!(decides(&task(json!({ "labels": labels })), &all, COLOUR), minutes, "{labels}");
    }
    assert_eq!(kinds::decides(&task(json!({})), true, &all, &Past::default(), COLOUR), None, "«звать всегда»");
    for mark in ["Решать вам:", "«Решать вам:»", "**решать вам**:", "\n> Решать вам —"]
    {
        assert_eq!(decides(&task(json!({})), &all, &format!("{mark} синяя или зелёная?")), None, "{mark}");
    }
}

#[test]
fn the_project_makes_the_answer_stricter_but_never_softer() {
    let hard = task(json!({"labels": ["complexity:hard"]}));
    let after = |answer: Option<Answer>| rules(&[(Kind::Hard, Rule { answer, ..Rule::default() })]);
    let (now, later, wait) = (Some(Answer::After(0)), Some(Answer::After(30)), Some(Answer::Wait));
    let cases = [
        (now, later, Some(30)),
        (later, now, Some(30)),
        (now, wait, None),
        (wait, now, None),
        // Человек молчит: разрешить за него проект не может.
        (None, now, None),
        (now, None, Some(0)),
    ];
    for (person, project, minutes) in cases {
        let both = after(person).with(&after(project));
        assert_eq!(decides(&hard, &both, COLOUR), minutes, "{person:?} {project:?}");
    }
    let refused = |person, project| after(person).softer(&after(project));
    assert_eq!(refused(later, now), [("stops.hard".to_owned(), Answer::After(30))]);
    assert_eq!(refused(None, now), [("stops.hard".to_owned(), Answer::Wait)]);
    assert!(refused(now, later).is_empty() && refused(None, wait).is_empty());

    // Свой вид проекта — тоже не разрешение.
    let mut project = Rules::default();
    project
        .own
        .push(Own { name: "Вёрстка".into(), sign: Sign::Label("ui".into()), rule: says(Answer::After(0)) });
    let ui = task(json!({"labels": ["ui"]}));
    assert_eq!(decides(&ui, &Rules::default().with(&project), COLOUR), None);
    assert_eq!(decides(&ui, &project, COLOUR), None, "о средних не сказано");
    let mut both = project.clone();
    both.set(Kind::Medium, says(Answer::After(0)));
    assert_eq!(decides(&ui, &both, COLOUR), Some(0));
    // Разрешённое человеком для средних не отвечает за вид проекта, о котором человек молчит.
    let person = rules(&[(Kind::Medium, says(Answer::After(0)))]);
    assert_eq!(decides(&ui, &person.with(&project), COLOUR), None);
}

#[test]
fn an_answer_of_another_version_means_to_wait() {
    let read = |answer: &str| {
        let all = json!({"known": {"stops.medium": {"answer": answer}}});
        decides(&task(json!({})), &serde_json::from_value(all).unwrap(), COLOUR)
    };
    assert_eq!((read("now"), read("15"), read("wait"), read("ask-twice")), (Some(0), Some(15), None, None));
}

#[test]
fn the_card_names_the_kinds_that_have_a_rule_even_without_stops_but_not_over_the_tasks_own_mode() {
    let rules = rules(&[(Kind::Hard, Rule::default()), (Kind::Money, CODE)]);
    let ruling = |sign: Value| rules.ruling(&task(sign), None, &Touched::default()).0;
    assert_eq!(ruling(json!({"labels": ["complexity:hard", "risk:high"]})), [Kind::Hard, Kind::Money]);
    assert_eq!(ruling(json!({"labels": ["complexity:simple"]})), []);
    assert_eq!(ruling(json!({"labels": ["complexity:hard", "stop:merge"]})), []);
}
