//! Движок очереди. Сценарии перенесены из bdv (internal/queue), где они выросли из
//! настоящих сбоев.

use std::collections::{HashMap, HashSet};

use bdvr::engine::{
    AFTER_SLEEP, CLOSED_HOLD, Cost, Decision, Engine, LAUNCH_GRACE, MAX_FIXES, MAX_HALTS, MAX_LAUNCHES, MAX_NUDGES,
    NotTaken, Parked, Patience, Pause, QUIET, Queue, Raise, SAVED, SETTLED, SILENCE, Saved, Session, State, View,
    WholeRun, Why, Words,
};
use bdvr::finish::Flaw;
use bdvr::forest::{Forest, Hold, Target};
use bdvr::hours::Week;
use bdvr::journal::{Halt, HaltKind, Pulse};
use bdvr::kinds::{Answer, Before, Kind, Past, Rule, Rules};
use bdvr::machine::Strain;
use bdvr::rate::Level;
use bdvr::words;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use serde_json::json;

fn t(secs: i64) -> Timestamp {
    "2026-11-27T12:00:00Z".parse::<Timestamp>().unwrap() + SignedDuration::from_secs(secs)
}

/// a, b, c, d независимы, e ждёт a; `st` — статусы, остальные открыты.
fn wide(st: &[(&str, &str)]) -> Forest {
    let status: HashMap<_, _> = st.iter().copied().collect();
    let all: Vec<_> = ["a", "b", "c", "d", "e"]
        .iter()
        .enumerate()
        .map(|(i, id)| {
            let deps =
                if *id == "e" { json!([{"issue_id": "e", "depends_on_id": "a", "type": "blocks"}]) } else { json!([]) };
            json!({"id": id, "title": id, "status": status.get(id).unwrap_or(&"open"), "acceptance_criteria": "готово", "labels": ["group:rel"],
                   "created_at": t(i as i64 * 3600), "dependencies": deps})
        })
        .collect();
    Forest::new(serde_json::from_value(json!(all)).unwrap())
}

/// a, затем b, который ждёт a.
fn pair(a: &str, b: &str) -> Forest {
    Forest::new(
        serde_json::from_value(json!([
            {"id": "a", "status": a, "acceptance_criteria": "готово", "labels": ["group:rel"], "created_at": t(0)},
            {"id": "b", "status": b, "acceptance_criteria": "готово", "labels": ["group:rel"], "created_at": t(1),
             "dependencies": [{"issue_id": "b", "depends_on_id": "a", "type": "blocks"}]},
        ]))
        .unwrap(),
    )
}

fn view(f: &Forest, now: Timestamp, parallel: usize) -> View<'_> {
    View {
        grace: LAUNCH_GRACE,
        forest: f,
        listed: now,
        now,
        hours: Week::ALWAYS,
        zone: TimeZone::UTC,
        unplugged: false,
        gone: false,
        absent: false,
        parallel,
        ahead: false,
        ask: false,
        hold: false,
        strain: None,
        later: HashSet::new(),
        idle: HashSet::new(),
        former: HashMap::new(),
        away: HashSet::new(),
        blind: false,
        busy: HashSet::new(),
        fresh_above: None,
        patience: Patience { stronger: true, ..Patience::default() },
        models: HashMap::new(),
        alone: false,
        unmerged: HashSet::new(),
        pulses: HashMap::new(),
        guarded: HashSet::new(),
        unreviewed: HashSet::new(),
        changed: HashSet::new(),
        awake: t(0),
        slept: None,
        calm: HashSet::new(),
        cap: Cost { micros: 40_000_000, tokens: 20_000_000 },
        cap_bug_tokens: 3_000_000,
        saved: HashMap::new(),
        past: HashMap::new(),
        spent: 0,
        spent_today: 0,
    }
}

fn engine() -> Engine {
    Engine::new(Queue::new(Target::Group("rel".into()), t(0)))
}

fn busy(ids: &[&str]) -> Option<Vec<Session>> {
    Some(ids.iter().map(|id| Session { id: (*id).into(), state: State::Working }).collect())
}

fn launch(issue: &str) -> Decision {
    Decision::Launch { issue: issue.into() }
}

/// Запускает задачи, пока движок их даёт; сессия задачи x — «qx».
fn fill(e: &mut Engine, v: &View) -> Vec<String> {
    let mut ids = Vec::new();
    while let Decision::Launch { issue } = e.step(v) {
        e.launched(&issue, format!("q{issue}"), v.now);
        ids.push(issue);
        assert!(ids.len() < 10, "запускам нет конца");
    }
    ids
}

fn jobs(e: &Engine) -> Vec<&str> {
    e.queue().jobs.iter().map(|j| j.issue.as_str()).collect()
}

fn wake(issue: &str, words: Words) -> Decision {
    Decision::Wake { issue: issue.into(), session: format!("q{issue}"), words }
}

fn state(id: &str, state: State) -> Option<Vec<Session>> {
    Some(vec![Session { id: id.into(), state }])
}

/// Журнал сессии: последняя запись, отказ и цена.
fn pulse(last: Timestamp, halt: Option<(HaltKind, Option<Timestamp>)>, micros: u64) -> Pulse {
    let halt = halt.map(|(kind, until)| Halt { kind, at: last, until, said: String::new() });
    Pulse {
        last,
        halt,
        micros,
        guessed: 0,
        tokens: 0,
        context: 0,
        ready: false,
        ended: false,
        told: None,
        running: false,
    }
}

/// Задача стоит столько долларов — больше потолка.
fn dear(dollars: u64) -> Why {
    Why::Cost { micros: dollars * 1_000_000, tokens: 0, by_tokens: false }
}

/// Журнал сессии, которая закончила отчёт словом READY.
fn ready(last: Timestamp) -> Pulse {
    Pulse { ready: true, ..pulse(last, None, 0) }
}

fn with<'a>(v: View<'a>, session: &str, p: Pulse) -> View<'a> {
    View { pulses: HashMap::from([(session.to_owned(), p)]), ..v }
}

/// Отвечает движку, что вопросов у задачи нет.
fn step(e: &mut Engine, v: &View) -> Decision {
    match e.step(v) {
        Decision::ReadTalk { issue } => {
            e.talk(&issue, None);
            e.step(v)
        }
        d => d,
    }
}

fn why<'a>(e: &'a Engine, issue: &str) -> Option<&'a Why> {
    e.queue().parked(issue).map(|p| &p.why)
}

fn pause(e: &Engine) -> Option<&Pause> {
    e.queue().pause.as_ref()
}

#[test]
fn closed_task_gives_its_place_after_its_session_ends() {
    let mut e = engine();
    assert_eq!(fill(&mut e, &view(&pair("open", "open"), t(0), 1)), ["a"]);
    let f = pair("closed", "open");
    e.sessions(busy(&["qa"]), t(29)); // собран до закрытия: не в счёт
    assert_eq!(e.step(&view(&f, t(30), 1)), Decision::ListSessions);
    e.sessions(busy(&["qa"]), t(31));
    assert_eq!(e.step(&view(&f, t(32), 1)), Decision::Wait, "сессия ещё сливает ветку");
    e.sessions(busy(&[]), t(36));
    assert_eq!(e.step(&view(&f, t(37), 1)), launch("b"));
    assert_eq!(e.queue().done, ["a"]);
}

#[test]
fn closed_task_does_not_hold_its_place_forever() {
    let mut e = engine();
    fill(&mut e, &view(&pair("open", "open"), t(0), 1));
    let f = pair("closed", "open");
    e.step(&view(&f, t(30), 1));
    let late = t(31) + CLOSED_HOLD;
    e.sessions(busy(&["qa"]), late);
    assert_eq!(e.step(&view(&f, late, 1)), launch("b"), "в сессии работает человек: место — следующей");
}

#[test]
fn closed_long_ago_frees_the_place_at_once() {
    let mut e = engine();
    fill(&mut e, &view(&pair("open", "open"), t(0), 1));
    let f = Forest::new(
        serde_json::from_value(json!([
            {"id": "a", "status": "closed", "closed_at": t(60), "labels": ["group:rel"]},
            {"id": "b", "status": "open", "acceptance_criteria": "готово", "labels": ["group:rel"]},
        ]))
        .unwrap(),
    );
    let now = t(120) + CLOSED_HOLD;
    e.step(&view(&f, now, 1));
    e.sessions(busy(&["qa"]), now);
    assert_eq!(e.step(&view(&f, now, 1)), launch("b"));
}

#[test]
fn unreadable_session_list_means_wait() {
    let mut e = engine();
    fill(&mut e, &view(&pair("open", "open"), t(0), 1));
    let f = pair("closed", "open");
    e.step(&view(&f, t(30), 1));
    e.sessions(None, t(31));
    assert_eq!(e.step(&view(&f, t(32), 1)), Decision::Wait);
}

#[test]
fn deleted_task_frees_the_place() {
    let mut e = engine();
    fill(&mut e, &view(&pair("open", "open"), t(0), 1));
    let f = Forest::new(
        serde_json::from_value(
            json!([{"id": "b", "status": "open", "acceptance_criteria": "готово", "labels": ["group:rel"]}]),
        )
        .unwrap(),
    );
    assert_eq!(e.step(&view(&f, t(60), 1)), launch("b"));
    assert!(e.queue().done.is_empty());
}

#[test]
fn ended_session_of_an_open_task_is_parked() {
    let mut e = engine();
    let f = pair("in_progress", "open");
    fill(&mut e, &view(&pair("open", "open"), t(0), 1));
    e.sessions(busy(&[]), t(5));
    assert_eq!(e.step(&view(&f, t(5), 1)), Decision::Wait, "список мог собраться до запуска");
    let gone = t(1) + LAUNCH_GRACE;
    e.sessions(busy(&[]), gone);
    let mut v = view(&f, gone, 1);
    v.listed = t(5);
    assert_eq!(e.step(&v), Decision::ReloadTasks, "закрытие могло не дойти");
    let mut now = gone;
    for _ in 0..MAX_NUDGES {
        now += SignedDuration::from_secs(1);
        e.sessions(busy(&[]), now);
        assert_eq!(step(&mut e, &view(&f, now, 1)), wake("a", Words::GoOn));
        e.launched("a", "qa".into(), now);
        now += LAUNCH_GRACE;
    }
    e.sessions(busy(&[]), now);
    assert_eq!(step(&mut e, &view(&f, now, 1)), Decision::Paused, "b ждёт a: больше брать нечего");
    assert_eq!((why(&e, "a"), pause(&e)), (Some(&Why::Ended), Some(&Pause::NothingReady)));
    e.resume();
    e.sessions(busy(&[]), now);
    assert_eq!(step(&mut e, &view(&f, now, 1)), wake("a", Words::GoOn), "человек разрешил ещё");
}

#[test]
fn finished_turn_is_continued_after_a_quiet_minute() {
    let mut e = engine();
    let f = pair("in_progress", "open");
    fill(&mut e, &view(&pair("open", "open"), t(0), 1));
    let done = || state("qa", State::Done);
    e.sessions(done(), t(60));
    assert_eq!(e.step(&view(&f, t(60), 1)), Decision::Wait, "с ней мог говорить человек");
    let later = t(60) + QUIET;
    e.sessions(done(), later);
    assert_eq!(e.step(&view(&f, later, 1)), Decision::ReadTalk { issue: "a".into() }, "спросившего не торопим");
    e.talk("a", None);
    assert_eq!(e.step(&view(&f, later, 1)), wake("a", Words::GoOn));
}

#[test]
fn question_gives_the_place_to_the_next_task() {
    let mut e = engine();
    let f = wide(&[("a", "in_progress")]);
    fill(&mut e, &view(&wide(&[]), t(0), 1));
    e.sessions(state("qa", State::Done), t(60));
    e.step(&view(&f, t(60), 1));
    let now = t(60) + QUIET;
    assert_eq!(e.step(&view(&f, now, 1)), Decision::ReadTalk { issue: "a".into() });
    e.talk("a", Some("синий?".into()));
    assert_eq!(e.step(&view(&f, now, 1)), launch("b"));
    e.launched("b", "qb".into(), now);
    assert_eq!(why(&e, "a"), Some(&Why::Question { text: "синий?".into() }));
    assert!(!e.retry("a", &HashSet::new()), "ей нужен ответ, а не ещё одна попытка");

    // Ответ ждёт места, а не новой задачи.
    assert!(e.answered("a", Words::Answer("да".into())) && !e.answered("a", Words::Hint));
    let f = wide(&[("a", "in_progress"), ("b", "closed")]);
    e.sessions(busy(&[]), now);
    assert_eq!(e.step(&view(&f, now, 1)), wake("a", Words::Answer("да".into())), "начатая — раньше новых");
}

#[test]
fn an_overdue_question_is_decided_once_and_the_person_may_still_step_in() {
    let mut e = engine();
    let mut rules = Rules::default();
    rules.set(Kind::Medium, Rule { answer: Some(Answer::After(10)), ..Rule::default() });
    e.call_rules(rules.clone());
    let f = wide(&[("a", "in_progress"), ("b", "closed"), ("c", "closed"), ("d", "closed"), ("e", "closed")]);
    fill(&mut e, &view(&wide(&[]), t(0), 1));
    let ask = |e: &mut Engine, now| {
        e.sessions(state("qa", State::Done), now);
        e.step(&view(&f, now, 1));
        let now = now + QUIET;
        e.sessions(state("qa", State::Done), now);
        assert_eq!(e.step(&view(&f, now, 1)), Decision::ReadTalk { issue: "a".into() });
        e.talk("a", Some("синий?".into()));
        let next = e.step(&view(&f, now, 1));
        assert!(matches!(why(e, "a"), Some(Why::Question { .. })), "{next:?} {:?}", e.queue());
        now
    };
    let now = ask(&mut e, t(60));
    let past = Past::default();
    assert_eq!(e.deadline("a", &f, &past), Some(now + SignedDuration::from_mins(10)));
    let over = now + SignedDuration::from_mins(10);
    e.sessions(busy(&[]), over);
    assert_ne!(e.step(&view(&f, over, 1)), wake("a", Words::GoOn), "сам движок срока не назначает");
    assert!(why(&e, "a").is_some());

    let due = || HashMap::from([("a".to_owned(), "синий?".to_owned())]);
    let decide = Words::Decide { question: "синий?".into(), asked: now, reserved: Kind::RISKY.to_vec() };
    // Чужой текст — другой вопрос.
    e.overdue(HashMap::from([("a".to_owned(), "красный?".to_owned())]));
    e.step(&view(&f, over, 1));
    assert!(why(&e, "a").is_some());

    let copy = |e: &Engine| {
        let mut copy = Engine::new(e.queue().clone());
        copy.sessions(busy(&[]), over);
        copy
    };
    let mut other = copy(&e);
    other.overdue(due());
    assert_eq!(other.step(&view(&f, over, 1)), wake("a", decide.clone()));
    // Ещё не сказали: человек успевает ответить, а новое правило — отменить.
    let mut ruled = copy(&other);
    assert!(other.takes_answer("a") && other.answered("a", Words::Answer("да".into())));
    assert_eq!(other.step(&view(&f, over, 1)), wake("a", Words::Answer("да".into())));
    ruled.call_rules(Rules::default());
    assert_eq!(ruled.step(&view(&f, over, 1)), Decision::ReadTalk { issue: "a".into() });

    e.overdue(due());
    assert_eq!(e.step(&view(&f, over, 1)), wake("a", decide));
    e.delegated("a", "синий?");
    e.launched("a", "qa".into(), over);
    assert!(!e.takes_answer("a"), "уже сказали: второго ответа нет");
    ask(&mut e, over + LAUNCH_GRACE);
    assert_eq!(e.deadline("a", &f, &past), None, "о том же второй раз решает человек");
}

#[test]
fn a_stop_before_the_merge_waits_for_the_person_and_their_yes_goes_to_the_check() {
    let mut e = engine();
    let f = pair("in_progress", "open");
    fill(&mut e, &view(&pair("open", "open"), t(0), 1));
    e.sessions(state("qa", State::Done), t(60));
    e.step(&view(&f, t(60), 1));
    let now = t(60) + QUIET;
    e.sessions(state("qa", State::Done), now);
    let v = view(&f, now, 1);
    assert_eq!(e.step(&v), Decision::ReadTalk { issue: "a".into() });
    e.talk("a", Some("готово".into()));
    e.step(&v);
    assert!(e.recheck("a"));
    e.step(&v);
    let later = now + LAUNCH_GRACE;
    e.sessions(state("qa", State::Done), later);
    let v = view(&f, later, 1);
    assert_eq!(e.step(&v), Decision::Check { issue: "a".into(), agreed: vec![], hold: false });

    e.checked("a", Err(Flaw::Held { mark: "c1".into(), before: Before::Merge }));
    e.step(&v);

    assert!(matches!(why(&e, "a"), Some(Why::Check { flaw: Flaw::Held { .. }, repeated: false })), "{:?}", e.queue());
    assert!(e.queue().raised.is_empty() && !e.queue().fixes.contains_key("a"), "остановка — не провал");
    assert!(e.takes_answer("a"), "можно отправить с замечанием");
    assert!(e.retry("a", &HashSet::new()));
    assert_eq!(e.queue().agreed["a"], ["c1"]);
}

/// Человек смотрит сданное, а место тем временем берёт другая; согласие на проверку слияния не разрешает.
#[test]
fn a_task_stopped_before_its_check_gives_its_place_away_and_survives_a_restart() {
    let (mut e, f) = (engine(), wide(&[("a", "open"), ("b", "open")]));
    let v = checking(&mut e, &f);
    e.checked("a", Err(Flaw::Held { mark: "c1".into(), before: Before::Check }));
    assert_eq!(step(&mut e, &v), launch("b"));

    let saved = serde_json::to_string(e.queue()).unwrap();
    let mut e = Engine::new(serde_json::from_str(&saved).unwrap());
    assert!(matches!(why(&e, "a"), Some(Why::Check { flaw: Flaw::Held { before: Before::Check, .. }, .. })));
    assert!(e.retry("a", &HashSet::new()));
    assert_eq!(why(&e, "a"), Some(&Why::Recheck), "отпущенную проверяют, а не будят её агента");
    assert_eq!(e.queue().agreed["a"], ["check c1"]);

    let old: Flaw = serde_json::from_value(json!({"flaw": "held", "mark": "c1"})).unwrap();
    assert_eq!(old, Flaw::Held { mark: "c1".into(), before: Before::Merge }, "запись прежней версии");
}

/// Проверка проекта не прошла, а проверка безопасности так и не ответила: после пробуждения агента
/// её ожидание забыто, но коммит от этого проверенным не стал.
#[test]
fn a_commit_left_unreviewed_stays_so_after_the_agent_is_woken() {
    let mut e = engine();
    let f = pair("in_progress", "open");
    fill(&mut e, &view(&pair("open", "open"), t(0), 1));
    let done = |e: &mut Engine, at: Timestamp| {
        e.sessions(state("qa", State::Done), at);
        with(view(&f, at, 1), "qa", ready(at))
    };
    let answered = |e: &mut Engine, v: &View| match e.step(v) {
        Decision::ReadTalk { .. } => {
            e.talk("a", None);
            e.step(v)
        }
        d => d,
    };

    let v = View { guarded: HashSet::from(["qa".into()]), ..done(&mut e, t(60)) };
    assert_eq!(answered(&mut e, &v), Decision::Check { issue: "a".into(), agreed: vec![], hold: true });
    e.checked("a", Err(failed("нет скидки")));
    let v = View { unreviewed: HashSet::from(["qa".into()]), ..done(&mut e, t(400)) };
    assert_eq!(e.step(&v), Decision::ListSessions);
    assert_eq!(step(&mut e, &v), wake("a", Words::Fix(failed("нет скидки"))));

    let later = t(400) + LAUNCH_GRACE;
    e.sessions(state("qa", State::Working), later);
    assert_eq!(e.step(&view(&f, later, 1)), Decision::Wait);
    let v = done(&mut e, later + QUIET);
    assert!(!matches!(answered(&mut e, &v), Decision::Check { .. }), "{:?}", e.queue());
    assert!(matches!(why(&e, "a"), Some(Why::Check { flaw: Flaw::Unreviewed, .. })), "{:?}", e.queue());

    assert!(e.retry("a", &HashSet::new()));
    assert!(e.queue().unreviewed.is_empty(), "человек согласился");
}

#[test]
fn question_after_the_commit_is_settled_by_the_checks_without_waking() {
    let mut e = engine();
    let f = pair("in_progress", "open");
    fill(&mut e, &view(&pair("open", "open"), t(0), 1));
    e.sessions(state("qa", State::Done), t(60));
    e.step(&view(&f, t(60), 1));
    let now = t(60) + QUIET;
    e.sessions(state("qa", State::Done), now);
    assert_eq!(e.step(&view(&f, now, 1)), Decision::ReadTalk { issue: "a".into() });
    e.talk("a", Some("можно поправить приёмку?".into()));
    e.step(&view(&f, now, 1));
    assert!(matches!(why(&e, "a"), Some(Why::Question { .. })));
    assert!(!e.recheck("b"), "b не отложена");
    assert!(e.recheck("a") && !e.recheck("a"), "второй раз нечего");

    e.step(&view(&f, now, 1));
    let later = now + LAUNCH_GRACE;
    e.sessions(state("qa", State::Done), later);
    let v = view(&f, later, 1);
    assert_eq!(
        e.step(&v),
        Decision::Check { issue: "a".into(), agreed: vec![], hold: false },
        "без READY и без вопроса"
    );
    e.checked("a", Err(failed("нет скидки")));
    assert_eq!(e.step(&v), Decision::ListSessions);
    // Сдавая работу, очередь записала ответ на вопрос в комментарии: вопроса больше нет.
    assert_eq!(step(&mut e, &v), wake("a", Words::Fix(failed("нет скидки"))), "не прошла — тогда будят");
    assert!(e.queue().handed.is_empty(), "дальше работу сдаёт сама сессия");
}

#[test]
fn open_dialog_is_parked_and_comes_back_when_answered() {
    let mut e = engine();
    let f = wide(&[("a", "in_progress")]);
    fill(&mut e, &view(&wide(&[]), t(0), 1));
    e.sessions(state("qa", State::Waiting), t(60));
    assert_eq!(e.step(&view(&f, t(60), 1)), Decision::Wait, "человек мог отвечать прямо сейчас");
    assert_eq!(fill(&mut e, &view(&f, t(60) + QUIET, 1)), ["b"]);
    assert_eq!(why(&e, "a"), Some(&Why::Dialog));
    e.sessions(busy(&["qa", "qb"]), t(300));
    e.step(&view(&f, t(300), 1));
    assert_eq!((jobs(&e), why(&e, "a")), (vec!["b", "a"], None), "сессия жива: её не будят, а берут обратно");
}

#[test]
fn open_dialogs_do_not_eat_the_memory() {
    let mut e = engine();
    let f = wide(&[]);
    let mut now = t(0);
    for id in ["qa", "qb", "qc"] {
        assert_eq!(fill(&mut e, &view(&f, now, 1)).len(), 1);
        now += SignedDuration::from_mins(1);
        let all = ["qa", "qb", "qc"].map(|id| Session { id: id.into(), state: State::Waiting });
        e.sessions(Some(all.to_vec()), now);
        e.step(&view(&f, now, 1));
        now += QUIET;
        assert!(why(&e, &id[1..]).is_none());
    }
    e.step(&view(&f, now, 1));
    assert_eq!((e.queue().parked.len(), jobs(&e).len()), (3, 0), "три открытые сессии — предел при одной задаче");
    assert_eq!(e.step(&view(&f, now, 1)), Decision::Wait);
}

#[test]
fn limit_holds_everybody_until_the_reset() {
    let mut e = engine();
    let f = wide(&[("a", "in_progress")]);
    fill(&mut e, &view(&wide(&[]), t(0), 1));
    let reset = t(3600);
    let cut = pulse(t(100), Some((HaltKind::Limit, Some(reset))), 0);
    e.sessions(busy(&["qa"]), t(110)); // Claude Code показывает оборванную занятой
    assert_eq!(step(&mut e, &with(view(&f, t(110), 1), "qa", cut.clone())), Decision::Wait);
    assert_eq!(step(&mut e, &with(view(&f, t(100) + QUIET, 1), "qa", cut)), Decision::Wait, "новых тоже не запускаем");
    let until = reset + SignedDuration::from_mins(1);
    assert_eq!(why(&e, "a"), Some(&Why::Limit { until }));
    assert_eq!(step(&mut e, &view(&f, until - SignedDuration::from_secs(1), 1)), Decision::Wait);
    e.sessions(busy(&[]), until);
    assert_eq!(step(&mut e, &view(&f, until, 1)), wake("a", Words::Halted), "начатая — раньше новых");
    assert!(e.queue().nudges.is_empty() && pause(&e).is_none());
}

/// Сессия прежней очереди на другом аккаунте упёрлась в его лимит: на своём запас есть.
#[test]
fn limit_of_another_account_holds_only_its_session() {
    let mut e = engine();
    let f = wide(&[("a", "in_progress"), ("b", "open")]);
    fill(&mut e, &view(&wide(&[]), t(0), 1));
    let reset = t(3600);
    let cut = pulse(t(100), Some((HaltKind::Limit, Some(reset))), 0);
    let away = |v| View { away: HashSet::from(["qa".into()]), ..v };
    e.sessions(busy(&["qa"]), t(110));
    let v = away(with(view(&f, t(100) + QUIET, 1), "qa", cut));
    assert_eq!(step(&mut e, &v), launch("b"), "новые задачи идут на своём аккаунте");
    let until = reset + SignedDuration::from_mins(1);
    assert_eq!(why(&e, "a"), Some(&Why::Limit { until }));
}

/// Лимит своего аккаунта сессию прежнего не держит: будят её на прежнем, где он уже сброшен.
#[test]
fn own_limit_does_not_hold_a_session_of_another_account() {
    let mut e = engine();
    let f = wide(&[("a", "in_progress"), ("b", "in_progress")]);
    fill(&mut e, &view(&wide(&[]), t(0), 2));
    let (soon, late) = (t(3600), t(100_000));
    let pulses = HashMap::from([
        ("qa".to_owned(), pulse(t(100), Some((HaltKind::Limit, Some(soon))), 0)),
        ("qb".to_owned(), pulse(t(100), Some((HaltKind::Limit, Some(late))), 0)),
    ]);
    let away = |v| View { away: HashSet::from(["qa".into()]), ..v };
    let cut = away(View { pulses, ..view(&f, t(100) + QUIET, 2) });
    assert_eq!(step(&mut e, &cut), Decision::Wait);
    let until = soon + SignedDuration::from_mins(1);
    assert_eq!((why(&e, "a"), e.queue().parked.len()), (Some(&Why::Limit { until }), 2));
    e.sessions(busy(&[]), until);
    assert_eq!(step(&mut e, &away(view(&f, until, 2))), wake("a", Words::Halted));
    e.launched("a", "qa".into(), until);
    assert_eq!(step(&mut e, &away(view(&f, until + QUIET, 2))), Decision::Wait, "свою держит свой лимит");
    assert_eq!(jobs(&e), ["a"]);
}

/// Возврат задачи прежнего аккаунта не снимает лимит своего: он держит задачи на нём.
#[test]
fn returning_a_session_of_another_account_keeps_own_limit() {
    let mut e = engine();
    let f = wide(&[("a", "in_progress"), ("b", "in_progress")]);
    fill(&mut e, &view(&wide(&[]), t(0), 2));
    let (soon, late) = (t(3600), t(100_000));
    let pulses = HashMap::from([
        ("qa".to_owned(), pulse(t(100), Some((HaltKind::Limit, Some(soon))), 0)),
        ("qb".to_owned(), pulse(t(100), Some((HaltKind::Limit, Some(late))), 0)),
    ]);
    let away = |v| View { away: HashSet::from(["qa".into()]), ..v };
    step(&mut e, &away(View { pulses, ..view(&f, t(100) + QUIET, 2) }));
    let own = late + SignedDuration::from_mins(1);
    assert_eq!(e.queue().limit, Some(own), "свой лимит записан в очередь");
    assert!(e.retry("a", &HashSet::from(["qa".into()])));
    assert_eq!(e.queue().limit, Some(own), "возврат чужой задачи лимит своего не снимает");
    assert!(e.retry("b", &HashSet::from(["qa".into()])));
    assert_eq!(e.queue().limit, None, "свою задачу вернули: лимит снят");
}

/// Задача a на чужом аккаунте, задачу b свой лимит отложил на сутки с лишним.
fn away_and_own_limit(e: &mut Engine, f: &Forest) {
    fill(e, &view(&wide(&[]), t(0), 2));
    let cut = pulse(t(100), Some((HaltKind::Limit, Some(t(100_000)))), 0);
    let v = View { away: HashSet::from(["qa".into()]), ..with(view(f, t(100) + QUIET, 2), "qb", cut) };
    step(e, &v);
    assert!(why(e, "b").is_some() && jobs(e) == ["a"]);
}

#[test]
fn own_limit_does_not_keep_remarks_from_a_session_of_another_account() {
    let mut e = engine();
    let f = wide(&[("a", "in_progress"), ("b", "in_progress")]);
    away_and_own_limit(&mut e, &f);
    let away = |v| View { away: HashSet::from(["qa".into()]), ..v };
    let v = away(with(view(&f, t(3600), 2), "qa", ready(t(3000))));
    e.sessions(busy(&[]), t(3600));
    assert!(matches!(step(&mut e, &v), Decision::Check { .. }));
    e.checked("a", Err(failed("нет скидки")));
    assert_eq!(step(&mut e, &v), Decision::ListSessions);
    // Новая сессия началась бы на своём аккаунте, а там лимит: поэтому будят прежнюю.
    let p = Pulse { context: 900_000, ..ready(t(3000)) };
    let v = away(View { fresh_above: Some(100_000), ..with(view(&f, t(3600), 2), "qa", p) });
    e.sessions(busy(&[]), t(3600));
    assert_eq!(step(&mut e, &v), wake("a", Words::Fix(failed("нет скидки"))));
}

#[test]
fn own_limit_does_not_keep_a_hung_session_of_another_account() {
    let mut e = engine();
    let f = wide(&[("a", "in_progress"), ("b", "in_progress")]);
    away_and_own_limit(&mut e, &f);
    let (woke, now) = (t(3600), t(3600) + AFTER_SLEEP);
    e.sessions(busy(&["qa"]), now);
    let v = View { away: HashSet::from(["qa".into()]), ..after_sleep(&f, t(10), woke, now) };
    assert_eq!(e.step(&v), wake("a", Words::Slept));
}

#[test]
fn old_halt_does_not_count_after_the_wake() {
    let mut e = engine();
    let f = wide(&[("a", "in_progress")]);
    fill(&mut e, &view(&wide(&[]), t(0), 1));
    let cut = pulse(t(100), Some((HaltKind::Limit, None)), 0);
    step(&mut e, &with(view(&f, t(200), 1), "qa", cut.clone()));
    let until = t(100) + SignedDuration::from_mins(30);
    assert_eq!(why(&e, "a"), Some(&Why::Limit { until }), "срок неизвестен: пробуем через полчаса");
    e.sessions(busy(&[]), until);
    assert_eq!(step(&mut e, &view(&f, until, 1)), wake("a", Words::Halted));
    e.launched("a", "qa".into(), until);
    assert_eq!(step(&mut e, &with(view(&f, until + QUIET, 1), "qa", cut)), Decision::Wait);
    assert_eq!(jobs(&e), ["a"]);
}

#[test]
fn server_failures_are_retried_less_and_less_often() {
    let mut e = engine();
    let f = pair("in_progress", "open");
    fill(&mut e, &view(&pair("open", "open"), t(0), 1));
    let mut now = t(0);
    let mut waits = Vec::new();
    for _ in 0..MAX_HALTS {
        now += SignedDuration::from_mins(5);
        let cut = pulse(now - QUIET, Some((HaltKind::Server, None)), 0);
        step(&mut e, &with(view(&f, now, 1), "qa", cut));
        let Some(&Why::Server { until }) = why(&e, "a") else { panic!("{:?}", e.queue()) };
        waits.push(until.duration_since(now).as_mins());
        now = until;
        e.sessions(busy(&[]), now);
        assert_eq!(step(&mut e, &view(&f, now, 1)), wake("a", Words::Halted));
        e.launched("a", "qa".into(), now);
    }
    assert_eq!(waits[..5], [1, 5, 15, 30, 30]);
    now += SignedDuration::from_mins(5);
    let cut = pulse(now - QUIET, Some((HaltKind::Server, None)), 0);
    assert_eq!(step(&mut e, &with(view(&f, now, 1), "qa", cut)), Decision::Paused);
    assert_eq!(why(&e, "a"), Some(&Why::Broken));
}

#[test]
fn lost_login_calls_the_user() {
    let mut e = engine();
    fill(&mut e, &view(&pair("open", "open"), t(0), 1));
    let cut = pulse(t(10), Some((HaltKind::Access, None)), 0);
    let f = pair("in_progress", "open");
    assert_eq!(e.step(&with(view(&f, t(100), 1), "qa", cut)), Decision::Paused);
    assert_eq!(why(&e, "a"), Some(&Why::NoAccess));
}

#[test]
fn silent_session_gives_its_place_but_not_after_sleep() {
    let mut e = engine();
    let f = wide(&[("a", "in_progress")]);
    fill(&mut e, &view(&wide(&[]), t(0), 1));
    let now = t(10) + SILENCE;
    let quiet = pulse(t(10), None, 0);
    e.sessions(busy(&["qa"]), now);
    let slept = View { awake: now - QUIET, ..with(view(&f, now, 1), "qa", quiet.clone()) };
    assert_eq!(e.step(&slept), Decision::Wait, "спал весь компьютер, а не сессия");
    assert_eq!(fill(&mut e, &with(view(&f, now, 1), "qa", quiet)), ["b"]);
    assert_eq!(why(&e, "a"), Some(&Why::Silent));
    let woke = pulse(now + QUIET, None, 0);
    e.step(&with(view(&f, now + QUIET, 1), "qa", woke));
    assert_eq!(jobs(&e), ["b", "a"], "снова пишет: взяли обратно");
    assert!(e.queue().stuck.is_empty(), "вернувшаяся не застряла: следующая застрявшая будет первой");
}

/// Сессия a писала в `last`, команд за ней нет, компьютер проснулся в `slept`.
fn after_sleep(f: &Forest, last: Timestamp, slept: Timestamp, now: Timestamp) -> View<'_> {
    let calm = HashSet::from(["qa".to_owned()]);
    View { awake: slept, slept: Some(slept), calm, ..with(view(f, now, 1), "qa", pulse(last, None, 0)) }
}

/// Движок с одной начатой задачей a, чья сессия занята.
fn one_busy() -> Engine {
    let mut e = engine();
    fill(&mut e, &view(&wide(&[]), t(0), 1));
    e.sessions(busy(&["qa"]), t(100));
    e
}

#[test]
fn session_dead_after_sleep_is_continued_once_for_each_sleep() {
    let f = wide(&[("a", "in_progress")]);
    let mut e = one_busy();
    let woke = t(3600);
    assert_eq!(e.step(&after_sleep(&f, t(10), woke, woke + AFTER_SLEEP - QUIET)), Decision::Wait);
    let now = woke + AFTER_SLEEP;
    assert_eq!(e.step(&after_sleep(&f, t(10), woke, now)), wake("a", Words::Slept));
    e.launched("a", "qa".into(), now);
    let later = now + AFTER_SLEEP + QUIET;
    e.sessions(busy(&["qa"]), later);
    assert_eq!(e.step(&after_sleep(&f, t(10), woke, later)), Decision::Wait, "за этот сон уже продолжали");

    let again = later + SignedDuration::from_secs(600);
    e.sessions(busy(&["qa"]), again + AFTER_SLEEP);
    assert_eq!(e.step(&after_sleep(&f, t(10), again, again + AFTER_SLEEP)), wake("a", Words::Slept), "новый сон");
}

#[test]
fn continuing_after_sleep_did_not_help_so_the_task_is_parked_and_others_go_on() {
    let f = wide(&[("a", "in_progress")]);
    let mut e = one_busy();
    let now = t(3600) + AFTER_SLEEP;
    assert_eq!(e.step(&after_sleep(&f, t(10), t(3600), now)), wake("a", Words::Slept));
    e.launched("a", "qa".into(), now);
    let late = now + SILENCE;
    e.sessions(busy(&["qa"]), late);
    assert_eq!(fill(&mut e, &after_sleep(&f, t(10), t(3600), late)), ["b"]);
    assert_eq!(why(&e, "a"), Some(&Why::Silent));
}

#[test]
fn session_with_a_command_or_an_unknown_one_is_left_alone_after_sleep() {
    let f = wide(&[("a", "in_progress")]);
    let mut e = one_busy();
    let now = t(600) + AFTER_SLEEP;
    let asleep = || after_sleep(&f, t(10), t(600), now);
    let command = with(asleep(), "qa", Pulse { running: true, ..pulse(t(10), None, 0) });
    assert_eq!(e.step(&command), Decision::Wait, "идёт команда");
    assert_eq!(e.step(&View { calm: HashSet::new(), ..asleep() }), Decision::Wait, "не узнали");
    assert_eq!(e.step(&View { slept: None, ..asleep() }), Decision::Wait, "компьютер не спал");
    assert_eq!(e.step(&with(asleep(), "qa", pulse(t(700), None, 0))), Decision::Wait, "после сна уже писала");
    assert_eq!(e.step(&asleep()), wake("a", Words::Slept), "а без всего этого — продолжаем");
}

#[test]
fn several_short_wakes_count_from_the_last_one() {
    let f = wide(&[("a", "in_progress")]);
    let mut e = one_busy();
    // Крышка закрыта: компьютер просыпается на минуту-другую и снова засыпает.
    for woke in [600, 900, 1200, 1500] {
        assert_eq!(e.step(&after_sleep(&f, t(10), t(woke), t(woke) + AFTER_SLEEP - QUIET)), Decision::Wait);
    }
    let now = t(1500) + AFTER_SLEEP;
    assert_eq!(e.step(&after_sleep(&f, t(10), t(1500), now)), wake("a", Words::Slept));
}

#[test]
fn network_failure_after_sleep_is_left_to_its_own_retry() {
    let f = wide(&[("a", "in_progress")]);
    let mut e = one_busy();
    let now = t(600) + AFTER_SLEEP;
    let cut = pulse(t(601), Some((HaltKind::Server, None)), 0);
    assert_ne!(e.step(&with(after_sleep(&f, t(10), t(600), now), "qa", cut)), wake("a", Words::Slept));
    assert!(matches!(why(&e, "a"), Some(Why::Server { .. })), "{:?}", why(&e, "a"));
}

#[test]
fn expensive_task_is_parked_until_the_user_allows_as_much_again() {
    let mut e = engine();
    let f = pair("in_progress", "open");
    fill(&mut e, &view(&pair("open", "open"), t(0), 1));
    e.sessions(busy(&["qa"]), t(60));
    let spent = |micros| pulse(t(60), None, micros);
    assert_eq!(step(&mut e, &with(view(&f, t(60), 1), "qa", spent(40_000_000))), Decision::Wait);
    assert_eq!(step(&mut e, &with(view(&f, t(60), 1), "qa", spent(41_000_000))), Decision::Paused);
    assert_eq!(why(&e, "a"), Some(&dear(41)));
    e.resume();
    assert_eq!(why(&e, "a"), Some(&dear(41)), "новый потолок — только своим словом");
    assert!(e.retry("a", &HashSet::new()) && pause(&e).is_none());
    e.sessions(busy(&[]), t(90));
    assert_eq!(step(&mut e, &view(&f, t(90), 1)), wake("a", Words::GoOn));
    e.launched("a", "qa".into(), t(90));
    assert_eq!(step(&mut e, &with(view(&f, t(91), 1), "qa", spent(80_000_000))), Decision::Wait);
    step(&mut e, &with(view(&f, t(92), 1), "qa", spent(82_000_000)));
    assert_eq!(why(&e, "a"), Some(&dear(82)));
}

#[test]
fn tokens_of_all_sessions_of_a_task_have_their_own_limit() {
    let mut e = engine();
    let f = pair("in_progress", "open");
    fill(&mut e, &view(&pair("open", "open"), t(0), 1));
    e.sessions(busy(&["qa"]), t(60));
    let at = |past, tokens| View {
        past: HashMap::from([("a".to_owned(), Cost { micros: 1, tokens: past })]),
        ..with(view(&f, t(60), 1), "qa", Pulse { tokens, ..pulse(t(60), None, 1) })
    };
    let spent = |tokens| Why::Cost { micros: 2, tokens, by_tokens: true };
    assert_eq!(step(&mut e, &at(15_000_000, 5_000_000)), Decision::Wait, "ровно потолок");
    step(&mut e, &at(15_000_000, 6_000_000));
    assert_eq!(why(&e, "a"), Some(&spent(21_000_000)));
    assert!(words::trouble(why(&e, "a").unwrap()).contains("потрачено 21,0 млн токенов, больше потолка"));
    // Разрешили ещё столько же, и очередь помнит это после перезапуска.
    assert!(e.retry("a", &HashSet::new()));
    let mut e = Engine::new(serde_json::from_str(&serde_json::to_string(e.queue()).unwrap()).unwrap());
    e.sessions(busy(&[]), t(90));
    assert_eq!(step(&mut e, &at(15_000_000, 6_000_000)), wake("a", Words::GoOn));
    e.launched("a", "qa".into(), t(90));
    assert_eq!(step(&mut e, &at(15_000_000, 26_000_000)), Decision::Wait);
    step(&mut e, &at(15_000_000, 27_000_000));
    assert_eq!(why(&e, "a"), Some(&spent(42_000_000)));
}

#[test]
fn a_bug_has_a_lower_token_limit_of_its_own() {
    let f = |kind: &str| {
        let task = |id: &str| {
            json!({"id": id, "title": id, "status": "open", "issue_type": kind, "acceptance_criteria": "готово",
                "labels": ["group:rel"], "created_at": "2026-12-20T00:00:00Z"})
        };
        Forest::new(serde_json::from_value(json!([task("a"), task("b")])).unwrap())
    };
    let past = |tokens| HashMap::from([("a".to_owned(), Cost { micros: 0, tokens })]);
    let run = |kind, tokens, cap_bug_tokens| {
        let (mut e, f) = (engine(), f(kind));
        step(&mut e, &View { past: past(tokens), cap_bug_tokens, ..view(&f, t(0), 1) });
        why(&e, "a").cloned()
    };
    let spent = |tokens| Some(Why::Cost { micros: 0, tokens, by_tokens: true });
    assert_eq!(run("bug", 3_000_000, 3_000_000), None, "ровно потолок");
    assert_eq!(run("bug", 3_000_001, 3_000_000), spent(3_000_001));
    assert_eq!(run("task", 3_000_001, 3_000_000), None, "задаче — обычный потолок");
    assert_eq!(run("bug", 20_000_001, 50_000_000), spent(20_000_001), "действует меньший");
}

#[test]
fn ready_work_is_merged_over_the_limit_but_a_returned_one_waits_for_a_person() {
    let (mut e, f) = (engine(), pair("open", "open"));
    fill(&mut e, &view(&f, t(0), 1));
    e.sessions(state("qa", State::Done), t(100));
    let v = with(view(&f, t(100), 1), "qa", Pulse { tokens: 30_000_000, ..ready(t(99)) });
    assert!(matches!(step(&mut e, &v), Decision::Check { .. }), "готовое вливается и сверх потолка");
    let flaw = failed("нет скидки");
    e.checked("a", Err(flaw.clone()));
    assert_eq!(step(&mut e, &v), Decision::ListSessions);
    e.sessions(state("qa", State::Done), t(100));
    step(&mut e, &v);
    assert!(matches!(why(&e, "a"), Some(Why::Cost { by_tokens: true, .. })), "побудка стоила бы ещё");
    assert!(e.retry("a", &HashSet::new()));
    assert_eq!(step(&mut e, &v), wake("a", Words::Fix(flaw)), "сказать, что не так, не забыли");
}

#[test]
fn a_task_over_the_limit_in_the_former_queue_is_not_started_again() {
    let (mut e, f) = (engine(), pair("open", "open"));
    let past = HashMap::from([("a".to_owned(), Cost { micros: 0, tokens: 21_000_000 })]);
    let v = || View { past: past.clone(), ..view(&f, t(0), 1) };
    assert_eq!(step(&mut e, &v()), Decision::Wait);
    assert!(matches!(why(&e, "a"), Some(Why::Cost { by_tokens: true, .. })));
    assert!(e.retry("a", &HashSet::new()));
    assert_eq!(step(&mut e, &v()), launch("a"));
}

#[test]
fn two_stuck_tasks_in_a_row_stop_the_queue() {
    let mut e = engine();
    let f = wide(&[]);
    for id in ["a", "b"] {
        assert_eq!(step(&mut e, &view(&f, t(0), 1)), launch(id));
        e.launch_failed(id, "нет claude".into(), t(0));
    }
    assert_eq!(step(&mut e, &view(&f, t(0), 1)), Decision::Paused);
    assert_eq!(pause(&e), Some(&Pause::Stuck { issues: vec!["a".into(), "b".into()] }));
    e.resume();
    assert_eq!(step(&mut e, &view(&f, t(1), 1)), launch("a"));
}

#[test]
fn finished_task_between_stuck_ones_clears_the_count() {
    let mut e = engine();
    e.step(&view(&wide(&[]), t(0), 1));
    e.launch_failed("a", "сбой".into(), t(0));
    assert_eq!(fill(&mut e, &view(&wide(&[]), t(0), 1)), ["b"]);
    let f = wide(&[("b", "closed")]);
    e.step(&view(&f, t(60), 1));
    e.sessions(busy(&[]), t(61));
    assert_eq!(e.step(&view(&f, t(61), 1)), launch("c"));
    e.launch_failed("c", "сбой".into(), t(61));
    assert_eq!(e.step(&view(&f, t(61), 1)), launch("d"), "застряли не подряд");
}

#[test]
fn session_that_came_back_is_not_ended() {
    let mut e = engine();
    let f = pair("in_progress", "open");
    fill(&mut e, &view(&pair("open", "open"), t(0), 1));
    let stale = |now| View { listed: t(0), ..view(&f, now, 1) };
    e.sessions(busy(&[]), t(60));
    assert_eq!(e.step(&stale(t(60))), Decision::ReloadTasks);
    e.sessions(busy(&["qa"]), t(61));
    assert_eq!(e.step(&stale(t(61))), Decision::Wait);
    e.sessions(busy(&[]), t(62));
    assert_eq!(e.step(&stale(t(62))), Decision::ReloadTasks, "отсчёт начат заново");
}

#[test]
fn stopped_agent_is_continued_in_the_same_session() {
    let mut e = engine();
    let f = pair("in_progress", "open");
    fill(&mut e, &view(&pair("open", "open"), t(0), 1));
    e.halted("a");
    assert_eq!(pause(&e), Some(&Pause::Stopped));
    e.resume();
    assert_eq!(step(&mut e, &view(&f, t(60), 1)), Decision::ListSessions, "её могли уже продолжить в терминале");
    e.sessions(busy(&[]), t(61));
    assert_eq!(step(&mut e, &view(&f, t(61), 1)), wake("a", Words::GoOn));
    e.launched("a", "qa".into(), t(62));
    e.sessions(busy(&[]), t(63));
    assert_eq!(step(&mut e, &view(&f, t(63), 1)), Decision::Wait, "список ещё без неё");
}

#[test]
fn session_continued_elsewhere_is_not_woken_twice() {
    let mut e = engine();
    let f = pair("in_progress", "open");
    fill(&mut e, &view(&pair("open", "open"), t(0), 1));
    e.halted("a");
    e.resume();
    e.step(&view(&f, t(60), 1));
    e.sessions(busy(&["qa"]), t(61));
    assert_eq!(e.step(&view(&f, t(61), 1)), Decision::Wait);
    assert!(!e.queue().jobs[0].stopped);
}

#[test]
fn session_that_cannot_be_woken_is_replaced() {
    let mut e = engine();
    let f = pair("in_progress", "open");
    fill(&mut e, &view(&pair("open", "open"), t(0), 1));
    e.halted("a");
    e.resume();
    e.sessions(busy(&[]), t(61));
    assert!(matches!(step(&mut e, &view(&f, t(61), 1)), Decision::Wake { .. }));
    e.launch_failed("a", "журнала нет".into(), t(61));
    assert_eq!(why(&e, "a"), Some(&Why::NotLaunched { error: "журнала нет".into() }));
    assert_eq!(step(&mut e, &view(&f, t(61), 1)), Decision::Paused);
    e.resume();
    assert_eq!(step(&mut e, &view(&f, t(62), 1)), launch("a"));
}

#[test]
fn the_person_sets_how_many_times_to_try() {
    let few = Patience { launches: 1, fixes: 0, silence: 10, stronger: true, ..Patience::default() };
    let mut q = Queue::new(Target::Group("rel".into()), t(0));
    q.launches.insert("a".into(), 1);
    let mut e = Engine::new(q);
    let f = pair("open", "open");
    assert_eq!(step(&mut e, &View { patience: few, ..view(&f, t(0), 1) }), Decision::Wait);
    assert_eq!(why(&e, "a"), Some(&Why::Launches), "один запуск — и больше не пробуем");

    let (mut e, f) = (engine(), pair("open", "open"));
    let v = View { patience: few, ..checking(&mut e, &f) };
    e.checked("a", Err(failed("нет скидки")));
    assert_ne!(step(&mut e, &v), Decision::ListSessions, "без исправлений — сразу человеку");
    assert_eq!(why(&e, "a").cloned(), stopped(failed("нет скидки"), false));

    let mut e = engine();
    let f = wide(&[("a", "in_progress")]);
    fill(&mut e, &view(&wide(&[]), t(0), 1));
    let now = t(10) + SignedDuration::from_mins(10);
    e.sessions(busy(&["qa"]), now);
    let quiet = with(view(&f, now, 1), "qa", pulse(t(10), None, 0));
    assert_eq!(e.step(&quiet), Decision::Wait, "по умолчанию ждём час");
    assert_eq!(fill(&mut e, &View { patience: few, ..quiet }), ["b"]);
    assert_eq!(why(&e, "a"), Some(&Why::Silent));
}

#[test]
fn task_is_not_launched_forever() {
    let f = pair("in_progress", "open");
    let mut q = Queue::new(Target::Group("rel".into()), t(0));
    q.launches.insert("a".into(), MAX_LAUNCHES);
    let mut e = Engine::new(q);
    assert_eq!(step(&mut e, &view(&pair("open", "open"), t(0), 1)), Decision::Wait);
    assert_eq!(why(&e, "a"), Some(&Why::Launches));
    e.resume();
    assert_eq!(step(&mut e, &view(&f, t(0), 1)), launch("a"), "человек разрешил ещё");
}

#[test]
fn crash_during_launch_is_noticed() {
    let mut e = engine();
    e.step(&view(&pair("open", "open"), t(0), 1)); // запуск ушёл, ответа нет
    let saved = serde_json::to_string(e.queue()).unwrap();
    let mut e = Engine::new(serde_json::from_str(&saved).unwrap());
    assert_eq!(pause(&e), Some(&Pause::LaunchLost { issue: "a".into() }));
    e.resume();
    assert_eq!(e.step(&view(&pair("open", "open"), t(9), 1)), launch("a"));
}

#[test]
fn running_queue_goes_on_after_restart() {
    let mut e = engine();
    fill(&mut e, &view(&wide(&[]), t(0), 2));
    let saved = serde_json::to_string(e.queue()).unwrap();
    let e = Engine::new(serde_json::from_str(&saved).unwrap());
    assert_eq!((pause(&e), jobs(&e)), (None, vec!["a", "b"]));
}

#[test]
fn nothing_ready_waits_for_the_user() {
    let mut e = engine();
    assert_eq!(e.step(&view(&pair("in_progress", "open"), t(0), 1)), Decision::Paused);
    assert_eq!(pause(&e), Some(&Pause::NothingReady));
    let free = pair("closed", "open");
    assert_eq!(e.step(&view(&free, t(1), 1)), Decision::Wait, "сама не продолжается");
    e.resume();
    assert_eq!(e.step(&view(&free, t(2), 1)), launch("b"));
}

#[test]
fn finishes_when_all_is_closed_even_paused() {
    let mut e = engine();
    e.pause();
    assert_eq!(e.step(&view(&pair("closed", "open"), t(0), 1)), Decision::Wait);
    assert_eq!(e.step(&view(&pair("closed", "closed"), t(0), 1)), Decision::Finished);
    e.resume();
    assert_eq!(e.step(&view(&pair("closed", "closed"), t(0), 1)), Decision::Finished);
}

/// Строка — одно сочетание условий: повтор на паузе влил бы и то, что пришло после согласия.
#[test]
fn a_pause_lets_only_the_very_first_final_run_start() {
    let closed = pair("closed", "closed");
    for (whole, ask, paused, starts) in [
        (WholeRun::Never, false, true, true),
        (WholeRun::Never, true, true, false),
        (WholeRun::Goes, false, true, false),
        (WholeRun::Goes, true, true, false),
        (WholeRun::Ran, false, true, false),
        (WholeRun::Ran, true, true, false),
        (WholeRun::Goes, false, false, true),
        (WholeRun::Ran, true, false, true),
    ] {
        let mut e = engine();
        e.whole(whole);
        if paused {
            e.pause();
        }
        let finished = e.step(&View { ask, ..view(&closed, t(0), 1) }) == Decision::Finished;
        assert_eq!(finished, starts, "{whole:?} {ask} {paused}");
        assert_eq!(
            pause(&e),
            (!starts).then_some(&Pause::Closed).or(paused.then_some(&Pause::User)),
            "{whole:?} {ask}"
        );
    }
}

#[test]
fn a_new_task_ends_the_stop_on_everything_closed() {
    for by_run in [true, false] {
        let mut e = engine();
        e.whole(WholeRun::Goes);
        e.pause();
        e.step(&view(&pair("closed", "closed"), t(0), 1));
        assert_eq!(pause(&e), Some(&Pause::Closed));
        if by_run {
            e.more();
        } else {
            assert_eq!(e.step(&view(&pair("closed", "open"), t(1), 1)), Decision::Wait, "пауза остаётся");
        }
        assert_eq!(pause(&e), Some(&Pause::User), "{by_run}");
        e.resume();
        assert_eq!(e.step(&view(&pair("closed", "open"), t(2), 1)), launch("b"), "{by_run}");
    }
}

#[test]
fn missing_target_pauses() {
    let mut e = engine();
    e.step(&view(&Forest::default(), t(0), 1));
    assert_eq!(pause(&e), Some(&Pause::TargetGone));
}

#[test]
fn places_are_filled_and_refilled() {
    let mut e = engine();
    assert_eq!(fill(&mut e, &view(&wide(&[]), t(0), 3)), ["a", "b", "c"]);
    let f = wide(&[("a", "in_progress"), ("b", "closed"), ("c", "in_progress")]);
    assert_eq!(e.step(&view(&f, t(60), 3)), Decision::ListSessions);
    e.sessions(busy(&["qa", "qc"]), t(61));
    assert_eq!(fill(&mut e, &view(&f, t(61), 3)), ["d"]);
    assert_eq!(jobs(&e), ["a", "c", "d"]);
    // e ждёт a, брать нечего — но работа идёт: не пауза.
    let f = wide(&[("a", "in_progress"), ("b", "closed"), ("c", "closed"), ("d", "in_progress")]);
    e.step(&view(&f, t(70), 3));
    e.sessions(busy(&["qa", "qd"]), t(71));
    assert_eq!(e.step(&view(&f, t(71), 3)), Decision::Wait);
    assert_eq!((jobs(&e), pause(&e)), (vec!["a", "d"], None));
}

#[test]
fn parallel_can_change_on_the_go() {
    let mut e = engine();
    fill(&mut e, &view(&wide(&[]), t(0), 1));
    assert_eq!(fill(&mut e, &view(&wide(&[]), t(0), 2)), ["b"]);
    assert_eq!(e.step(&view(&wide(&[]), t(0), 1)), Decision::Wait);
    assert_eq!(jobs(&e), ["a", "b"], "работающих не трогает");
}

#[test]
fn without_a_branch_tasks_go_one_by_one() {
    let mut e = engine();
    let f = wide(&[]);
    assert_eq!(fill(&mut e, &View { alone: true, ..view(&f, t(0), 3) }), ["a"]);
}

#[test]
fn nested_tasks_do_not_run_side_by_side() {
    let f = Forest::new(
        serde_json::from_value(json!([
            {"id": "a", "status": "open", "acceptance_criteria": "готово", "labels": ["group:rel"]},
            {"id": "a.1", "status": "open", "acceptance_criteria": "готово", "labels": ["group:rel"], "parent": "a"},
        ]))
        .unwrap(),
    );
    let mut e = engine();
    assert_eq!(fill(&mut e, &view(&f, t(0), 3)).len(), 1);
    assert_eq!(pause(&e), None);
}

#[test]
fn task_of_the_user_is_never_given_to_an_agent() {
    let f = Forest::new(
        serde_json::from_value(json!([
            {"id": "a", "status": "open", "acceptance_criteria": "готово", "labels": ["group:rel", "ready-for-human"], "created_at": t(0)},
            {"id": "b", "status": "open", "acceptance_criteria": "готово", "labels": ["group:rel"], "created_at": t(1)},
        ]))
        .unwrap(),
    );
    let mut e = engine();
    assert_eq!(e.startable(&view(&f, t(0), 3)), ["b"]);
    assert_eq!(fill(&mut e, &view(&f, t(0), 3)), ["b"]);
}

#[test]
fn only_the_user_drops_and_not_under_a_live_agent() {
    let mut e = engine();
    fill(&mut e, &view(&pair("open", "open"), t(0), 1));
    assert!(!e.toggle_drop("a"));
    e.halted("a");
    assert!(e.toggle_drop("a") && e.queue().jobs.is_empty());
    assert!(e.toggle_drop("a") && e.queue().dropped.is_empty(), "вернули");
    assert!(e.toggle_drop("b"));
    e.resume();
    assert_eq!(e.step(&view(&pair("closed", "open"), t(1), 1)), Decision::Finished, "убранная конец не держит");
}

#[test]
fn other_agents_are_not_doubled() {
    let f = wide(&[]);
    let mut e = engine();
    let v = View { later: HashSet::from(["a".into()]), ..view(&f, t(0), 1) };
    assert_eq!(step(&mut e, &v), launch("b"), "над a работает чужой агент");

    let f = pair("open", "open");
    let mut e = engine();
    let v = View { later: HashSet::from(["a".into()]), ..view(&f, t(0), 1) };
    assert_eq!((step(&mut e, &v), pause(&e)), (Decision::Wait, None), "он закончит: ждём");

    let mut e = engine();
    let v = View { idle: HashSet::from(["a".into()]), ..view(&f, t(0), 1) };
    step(&mut e, &v);
    assert_eq!(why(&e, "a"), Some(&Why::HasSession));
    assert_eq!(step(&mut e, &v), Decision::Paused);
    e.resume();
    assert_eq!(step(&mut e, &v), launch("a"), "человек разрешил новую");
}

/// Сессия qa задачи a, запущенная прежней очередью в t(-600).
fn former<'a>(v: View<'a>, p: Pulse) -> View<'a> {
    View { former: HashMap::from([("a".into(), ("qa".into(), t(-600)))]), ..with(v, "qa", p) }
}

#[test]
fn work_handed_over_to_a_former_queue_is_checked_without_a_new_session() {
    let f = pair("open", "open");
    let adopt = Decision::Adopt { issue: "a".into(), session: "qa".into() };
    let check = Decision::Check { issue: "a".into(), agreed: vec![], hold: false };
    let (working, idle) = (HashSet::from(["a".to_owned()]), HashSet::new());
    // Список держит её занятой, свободной или уже забыл.
    for (later, idle, listed) in [
        (working.clone(), idle.clone(), state("qa", State::Working)),
        (HashSet::new(), working, state("qa", State::Done)),
        (HashSet::new(), idle, busy(&[])),
    ] {
        let mut e = engine();
        let ended = Pulse { ended: true, ..ready(t(-300)) };
        let v = View { later, idle, ..former(view(&f, t(0), 1), ended) };
        assert_eq!(e.step(&v), adopt);
        e.sessions(listed, t(0));
        assert_eq!(step(&mut e, &v), check);
        assert!(e.queue().launches.is_empty());
    }
}

#[test]
fn former_session_is_left_alone_until_it_hands_over() {
    let f = pair("open", "open");
    let set = || HashSet::from(["a".to_owned()]);
    let mut e = engine();
    let v = View { later: set(), ..former(view(&f, t(0), 1), pulse(t(0), None, 0)) };
    assert_eq!((e.step(&v), jobs(&e).len()), (Decision::Wait, 0), "ещё работает");

    // Ход кончился, а READY в журнал ещё не попало.
    let v = View { idle: set(), ..former(view(&f, t(5), 1), pulse(t(4), None, 0)) };
    assert_eq!((e.step(&v), pause(&e)), (Decision::Wait, None));
    let v = View { idle: set(), ..former(view(&f, t(4) + QUIET, 1), pulse(t(4), None, 0)) };
    e.step(&v);
    assert_eq!(why(&e, "a"), Some(&Why::HasSession), "кончила, не сдав: решает человек");
    // Человек договорил с ней сам: и после его «дальше» новая не нужна.
    e.resume();
    let v = View { idle: set(), ..former(view(&f, t(600), 1), ready(t(599))) };
    assert_eq!(e.step(&v), Decision::Adopt { issue: "a".into(), session: "qa".into() });
    assert!(e.queue().parked.is_empty());
}

#[test]
fn former_work_waits_for_a_place_and_not_for_what_is_blocked() {
    let mut e = engine();
    let f = wide(&[]);
    let v = View { later: HashSet::from(["a".into()]), ..view(&f, t(0), 1) };
    assert_eq!(fill(&mut e, &v), ["b"]);
    let v = former(view(&f, t(1), 1), ready(t(0)));
    assert_eq!(e.step(&v), Decision::Wait, "место занято");
    assert_eq!(e.step(&View { parallel: 2, ..v }), Decision::Adopt { issue: "a".into(), session: "qa".into() });

    let f = pair("deferred", "open");
    let mut e = engine();
    e.step(&former(view(&f, t(1), 1), ready(t(0))));
    assert!(jobs(&e).is_empty(), "человек отложил её");
}

/// `bdvr merge` прячет задачу на время записи: это не конец работы и не причина звать человека.
#[test]
fn a_task_being_merged_is_waited_for() {
    let f = |status: &str, label: &str| {
        let tasks = json!([
            {"id": "a", "status": status, "acceptance_criteria": "готово", "labels": ["group:rel", label]},
            {"id": "b", "status": "closed", "labels": ["group:rel"]},
        ]);
        Forest::new(serde_json::from_value(tasks).unwrap())
    };
    let mut e = engine();
    assert_eq!(e.step(&view(&f("deferred", "merging:c"), t(0), 1)), Decision::Wait);
    assert_eq!(e.step(&view(&f("open", "x"), t(1), 1)), launch("a"));
    assert_eq!(engine().step(&view(&f("deferred", "x"), t(0), 1)), Decision::Finished, "отложил человек");
}

#[test]
fn pace_and_limits_hold_only_new_tasks() {
    let f = wide(&[]);
    let all = || ["a", "b", "c", "d", "e"].map(str::to_owned).into();
    let check = Decision::Check { issue: "a".into(), agreed: vec![], hold: false };

    // Начатая этой очередью.
    let mut e = engine();
    fill(&mut e, &view(&f, t(0), 1));
    e.sessions(state("qa", State::Done), t(60));
    let v = View { later: all(), ..with(view(&f, t(60), 2), "qa", ready(t(59))) };
    assert_eq!(step(&mut e, &v), check);
    assert_eq!((step(&mut e, &v), jobs(&e)), (Decision::Wait, vec!["a"]), "новых не берёт");

    // Начатая прежней: не держат её и расходы, и перегрузка.
    let mut e = engine();
    e.set_budget(Some(1), None);
    let v = View { later: all(), hold: true, spent: 2, ..former(view(&f, t(60), 1), ready(t(0))) };
    assert!(matches!(e.step(&v), Decision::Adopt { .. }));
    e.sessions(state("qa", State::Done), t(60));
    assert_eq!(step(&mut e, &v), check);
}

#[test]
fn a_paused_queue_still_hears_a_former_session() {
    let f = wide(&[]);
    let working = || HashSet::from(["a".to_owned()]);
    let adopt = Decision::Adopt { issue: "a".into(), session: "qa".into() };
    let handed = |ask| View { ask, later: working(), spent: 2, ..former(view(&f, t(300), 1), ready(t(299))) };

    // Предел расходов, слово человека и вопрос перед другой задачей.
    let mut spent = engine();
    spent.set_budget(Some(1), None);
    let v = View { later: working(), spent: 2, ..former(view(&f, t(0), 1), pulse(t(0), None, 0)) };
    assert_eq!(spent.step(&v), Decision::Paused);
    let mut paused = engine();
    paused.pause();
    let mut asks = engine();
    let v = View { ask: true, later: ["a", "b", "c", "d", "e"].map(str::to_owned).into(), ..view(&f, t(0), 1) };
    asks.step(&v);
    let v = View { ask: true, later: working(), ..view(&f, t(1), 1) };
    assert_eq!(asks.step(&v), Decision::Paused);
    assert_eq!(pause(&asks), Some(&Pause::Ask { issue: "b".into() }));

    for (mut e, ask) in [(spent, false), (paused, false), (asks, true)] {
        let why = pause(&e).cloned();
        assert_eq!(e.step(&handed(ask)), adopt, "{why:?}");
        e.sessions(state("qa", State::Done), t(300));
        assert_eq!(step(&mut e, &handed(ask)), Decision::Check { issue: "a".into(), agreed: vec![], hold: false });
        assert_eq!((pause(&e), jobs(&e)), (why.as_ref(), vec!["a"]), "новых не берёт");
    }
}

#[test]
fn a_stopped_task_on_the_only_place_does_not_keep_the_queue_waiting() {
    let f = wide(&[]);
    let mut e = engine();
    fill(&mut e, &View { later: HashSet::from(["a".into()]), ..view(&f, t(0), 1) });
    e.halted("b");
    let v = former(view(&f, t(60), 1), ready(t(59)));
    assert_eq!((e.step(&v), e.awaits(&v)), (Decision::Wait, false), "взять готовое некуда");
    assert!(e.awaits(&View { parallel: 2, ..v }));
}

#[test]
fn begun_task_keeps_the_project_folder() {
    let mut e = engine();
    let f = wide(&[("a", "in_progress")]);
    fill(&mut e, &View { alone: true, ..view(&wide(&[]), t(0), 1) });
    e.sessions(state("qa", State::Waiting), t(60));
    e.step(&View { alone: true, ..view(&f, t(60), 1) });
    let v = View { alone: true, ..view(&f, t(60) + QUIET, 1) };
    assert_eq!((e.step(&v), jobs(&e).len()), (Decision::Wait, 0), "две задачи смешались бы в одной папке");
}

#[test]
fn overloaded_computer_only_delays() {
    let f = pair("open", "open");
    let mut e = engine();
    assert_eq!(e.step(&View { hold: true, ..view(&f, t(0), 1) }), Decision::Wait);
    assert_eq!((jobs(&e), pause(&e)), (vec![], None));
    assert_eq!(e.step(&view(&f, t(1), 1)), launch("a"));
}

#[test]
fn asks_only_when_a_place_frees_later() {
    let mut e = engine();
    let f = wide(&[]);
    assert_eq!(fill(&mut e, &View { ask: true, ..view(&f, t(0), 2) }), ["a", "b"], "старт — ответ обо всех местах");
    let f = wide(&[("a", "in_progress"), ("b", "closed")]);
    let v = View { ask: true, ..view(&f, t(60), 2) };
    e.step(&v);
    e.sessions(busy(&["qa"]), t(61));
    assert_eq!(e.step(&v), Decision::Paused);
    assert_eq!(pause(&e), Some(&Pause::Ask { issue: "c".into() }));
    e.resume();
    e.sessions(busy(&["qa"]), t(62));
    assert_eq!(e.step(&v), launch("c"));
}

#[test]
fn one_stopped_session_does_not_touch_the_others() {
    let mut e = engine();
    fill(&mut e, &view(&wide(&[]), t(0), 2));
    let f = wide(&[("a", "in_progress"), ("b", "in_progress")]);
    e.halted("b");
    assert!(e.toggle_drop("b"));
    e.resume();
    e.sessions(busy(&["qa"]), t(61));
    assert_eq!(fill(&mut e, &view(&f, t(61), 2)), ["c"]);
    assert_eq!(jobs(&e), ["a", "c"]);
}

#[test]
fn cut_off_session_with_an_open_question_waits_for_the_answer() {
    let mut e = engine();
    let f = pair("in_progress", "open");
    fill(&mut e, &view(&pair("open", "open"), t(0), 1));
    // Вопрос записан, а последние слова хода оборвал лимит.
    let cut = pulse(t(100), Some((HaltKind::Limit, Some(t(3600)))), 0);
    e.step(&with(view(&f, t(200), 1), "qa", cut));
    let now = t(3700);
    e.sessions(busy(&[]), now);
    assert_eq!(e.step(&view(&f, now, 1)), Decision::ReadTalk { issue: "a".into() });
    e.talk("a", Some("удалить данные?".into()));
    assert_eq!(e.step(&view(&f, now, 1)), Decision::Wait);
    assert_eq!(why(&e, "a"), Some(&Why::Question { text: "удалить данные?".into() }));
    assert!(e.answered("a", Words::Answer("нет".into())));
    assert_eq!(e.step(&view(&f, now, 1)), wake("a", Words::Answer("нет".into())), "ответ есть: не переспрашиваем");
}

#[test]
fn yes_to_one_task_is_not_a_yes_to_the_next() {
    let mut e = engine();
    let f = wide(&[]);
    let v = View { ask: true, ..view(&f, t(0), 1) };
    assert_eq!(e.step(&v), launch("a"));
    e.launch_failed("a", "сбой".into(), t(0));
    assert_eq!(e.step(&v), Decision::Paused);
    assert_eq!(pause(&e), Some(&Pause::Ask { issue: "b".into() }));
}

#[test]
fn tasks_closed_by_hand_do_not_start_the_end_without_a_yes() {
    let mut e = engine();
    let open = wide(&[]);
    let v = View { ask: true, ..view(&open, t(0), 1) };
    assert_eq!(e.step(&v), launch("a"));
    e.launch_failed("a", "сбой".into(), t(0));
    assert_eq!(e.step(&v), Decision::Paused);
    assert_eq!(pause(&e), Some(&Pause::Ask { issue: "b".into() }));
    let closed = wide(&[("a", "closed"), ("b", "closed"), ("c", "closed"), ("d", "closed"), ("e", "closed")]);
    let v = View { ask: true, ..view(&closed, t(60), 1) };
    assert_ne!(e.step(&v), Decision::Finished, "конец эпика — это полный прогон: на него тоже нужно «да»");
    assert_eq!(pause(&e), Some(&Pause::Closed));
    e.resume();
    assert_eq!(e.step(&v), Decision::Finished);
}

#[test]
fn yes_to_one_task_does_not_start_another_after_it_was_closed() {
    let mut e = engine();
    fill(&mut e, &View { ask: true, ..view(&wide(&[]), t(0), 2) });
    let f = wide(&[("a", "in_progress"), ("b", "closed")]);
    let v = View { ask: true, ..view(&f, t(60), 2) };
    e.step(&v);
    e.sessions(busy(&["qa"]), t(61));
    assert_eq!(e.step(&v), Decision::Paused);
    assert_eq!(pause(&e), Some(&Pause::Ask { issue: "c".into() }));
    e.resume();
    e.sessions(busy(&["qa"]), t(62));
    let c_closed = wide(&[("a", "in_progress"), ("b", "closed"), ("c", "closed")]);
    let v = View { ask: true, ..view(&c_closed, t(62), 2) };
    assert_eq!(e.step(&v), Decision::Paused, "«да» было о c, а не о d");
    assert_eq!(pause(&e), Some(&Pause::Ask { issue: "d".into() }));
    e.resume();
    e.sessions(busy(&["qa"]), t(63));
    assert_eq!(e.step(&View { ask: true, ..view(&c_closed, t(63), 2) }), launch("d"));
}

#[test]
fn queue_paused_for_another_reason_also_waits_for_a_yes() {
    let mut e = engine();
    let open = wide(&[]);
    e.step(&View { ask: true, ..view(&open, t(0), 1) });
    e.pause();
    let closed = wide(&[("a", "closed"), ("b", "closed"), ("c", "closed"), ("d", "closed"), ("e", "closed")]);
    assert_ne!(e.step(&View { ask: true, ..view(&closed, t(60), 1) }), Decision::Finished);
    assert_eq!(pause(&e), Some(&Pause::Closed));
    let mut e = engine();
    e.step(&view(&open, t(0), 1));
    e.pause();
    assert_eq!(e.step(&view(&closed, t(60), 1)), Decision::Finished, "без --ask закрытое руками и есть конец");
}

#[test]
fn yes_survives_the_trouble_of_a_neighbour() {
    let mut e = engine();
    fill(&mut e, &view(&wide(&[]), t(0), 2));
    let f = wide(&[("a", "in_progress"), ("b", "closed")]);
    let v = View { ask: true, ..view(&f, t(60), 2) };
    e.step(&v);
    e.sessions(busy(&["qa"]), t(61));
    e.step(&v);
    assert_eq!(pause(&e), Some(&Pause::Ask { issue: "c".into() }));
    e.resume();
    // Пока очередь стояла, соседнюю задачу оборвал сервер.
    e.sessions(busy(&["qa"]), t(300));
    let cut = pulse(t(100), Some((HaltKind::Server, None)), 0);
    let v = View { ask: true, ..with(view(&f, t(300), 2), "qa", cut) };
    assert_eq!(e.step(&v), launch("c"), "о ней уже сказали «да»");
    assert!(matches!(why(&e, "a"), Some(Why::Server { .. })));
}

#[test]
fn paused_queue_leads_what_it_began_to_the_end() {
    let mut e = engine();
    fill(&mut e, &view(&wide(&[]), t(0), 1));
    e.pause();
    let f = wide(&[("a", "in_progress")]);
    let until = t(3600);
    let cut = pulse(t(100), Some((HaltKind::Limit, Some(until))), 0);
    e.sessions(busy(&[]), t(300));
    assert_eq!(e.step(&with(view(&f, t(300), 1), "qa", cut)), Decision::Wait);
    assert!(matches!(why(&e, "a"), Some(Why::Limit { .. })) && e.queue().moving(), "лимит сбросится: ждём");
    let later = t(3700);
    e.sessions(busy(&[]), later);
    assert_eq!(step(&mut e, &view(&f, later, 1)), wake("a", Words::Halted));
    e.launched("a", "qa".into(), later);
    let f = wide(&[("a", "closed")]);
    e.step(&view(&f, t(3800), 1));
    e.sessions(busy(&[]), t(3801));
    assert_eq!(e.step(&view(&f, t(3801), 1)), Decision::Wait, "новых на паузе не берёт");
    assert_eq!((e.queue().done.clone(), jobs(&e), pause(&e)), (vec!["a".to_owned()], vec![], Some(&Pause::User)));
    assert!(!e.queue().moving());
}

#[test]
fn pause_keeps_the_cost_limit_and_starts_no_session() {
    let mut e = engine();
    fill(&mut e, &view(&wide(&[]), t(0), 1));
    e.pause();
    let f = wide(&[("a", "in_progress")]);
    e.sessions(busy(&["qa"]), t(60));
    e.step(&with(view(&f, t(60), 1), "qa", pulse(t(59), None, 41_000_000)));
    assert!(matches!(why(&e, "a"), Some(Why::Cost { .. })));
    assert!(!e.queue().moving(), "дальше решает человек");

    // Ответ на запуск потерян: второй сессии быть не должно.
    let mut e = engine();
    e.step(&view(&wide(&[]), t(0), 1));
    let mut e = Engine::new(e.queue().clone());
    assert_eq!(e.step(&view(&wide(&[]), t(9), 1)), Decision::Wait);
    assert!(!e.queue().moving());
}

#[test]
fn stopped_agent_stays_stopped_while_the_others_go_on() {
    let mut e = engine();
    fill(&mut e, &view(&wide(&[]), t(0), 2));
    e.halted("a");
    let f = wide(&[("a", "in_progress"), ("b", "closed")]);
    e.step(&view(&f, t(60), 2));
    e.sessions(busy(&[]), t(61));
    assert_eq!(step(&mut e, &view(&f, t(61), 2)), Decision::Wait);
    assert_eq!((e.queue().done.clone(), jobs(&e)), (vec!["b".to_owned()], vec!["a"]));
    assert!(!e.queue().moving());
}

/// Задача a сделана, её сессия закончила: движок просит проверить работу.
fn checking<'a>(e: &mut Engine, f: &'a Forest) -> View<'a> {
    fill(e, &view(f, t(0), 1));
    e.sessions(state("qa", State::Done), t(100));
    let v = with(view(f, t(100), 1), "qa", ready(t(99)));
    assert_eq!(step(e, &v), Decision::Check { issue: "a".into(), agreed: vec![], hold: false });
    assert_eq!(step(e, &v), Decision::Wait, "второй раз не просят");
    v
}

/// Та же минута, а коммит сессии ещё проверяют на безопасность.
fn guarded(v: View) -> View {
    View { guarded: HashSet::from(["qa".to_owned()]), ..v }
}

/// Проверка работы a началась, хотя проверка безопасности ещё идёт.
fn checking_early(e: &mut Engine, f: &Forest) {
    fill(e, &view(f, t(0), 1));
    e.sessions(state("qa", State::Done), t(100));
    let v = guarded(with(view(f, t(100), 1), "qa", ready(t(99))));
    assert_eq!(step(e, &v), Decision::Check { issue: "a".into(), agreed: vec![], hold: true });
    assert_eq!(step(e, &v), Decision::Wait, "вливать рано");
}

/// То же без проверки безопасности: ход сдан, а список ещё показывает сессию занятой.
fn checking_while_busy(e: &mut Engine, f: &Forest) {
    fill(e, &view(f, t(0), 1));
    let now = t(99) + SETTLED;
    e.sessions(busy(&["qa"]), now);
    let v = with(view(f, now, 1), "qa", over(t(99)));
    assert_eq!(step(e, &v), Decision::Check { issue: "a".into(), agreed: vec![], hold: true });
    assert_eq!(step(e, &v), Decision::Wait, "вливать рано");
}

/// Ход с `READY` закончен по журналу.
fn over(last: Timestamp) -> Pulse {
    Pulse { ended: true, ..ready(last) }
}

fn merge(stirred: bool) -> Decision {
    Decision::Merge { issue: "a".into(), stirred }
}

#[test]
fn early_check_merges_once_the_security_review_ends_with_nothing_found() {
    let (mut e, f) = (engine(), pair("open", "open"));
    checking_early(&mut e, &f);
    let v = with(view(&f, t(160), 1), "qa", ready(t(99)));
    assert_eq!(step(&mut e, &v), merge(false));
    assert_eq!(step(&mut e, &v), Decision::Wait, "разрешают один раз");
    e.checked("a", Err(failed("нет скидки")));
    assert_eq!(step(&mut e, &v), Decision::ListSessions);
    e.sessions(state("qa", State::Done), v.now);
    assert_eq!(step(&mut e, &v), wake("a", Words::Fix(failed("нет скидки"))));
}

#[test]
fn finding_during_the_check_throws_its_result_away() {
    for start in [checking_early, checking_while_busy] {
        let (mut e, f) = (engine(), pair("open", "open"));
        start(&mut e, &f);
        // Агент проснулся и ещё ничего не изменил: проверяемое в силе.
        e.sessions(busy(&["qa"]), t(120));
        let woken = |now| with(view(&f, now, 1), "qa", pulse(t(119), None, 0));
        assert_eq!(step(&mut e, &woken(t(120))), Decision::Wait);
        let fixed = View { changed: HashSet::from(["a".to_owned()]), ..woken(t(125)) };
        assert_eq!(step(&mut e, &fixed), Decision::Drop { issue: "a".into() });
        assert_eq!(step(&mut e, &fixed), Decision::Wait, "отбрасывают один раз");
        // Сдал снова раньше, чем прежняя проверка остановилась: её ответ новой не засчитан.
        e.sessions(state("qa", State::Done), t(140));
        let again = guarded(with(view(&f, t(140), 1), "qa", ready(t(139))));
        assert_eq!(step(&mut e, &again), Decision::Wait);
        e.checked("a", Ok(()));
        assert_eq!(step(&mut e, &again), Decision::Check { issue: "a".into(), agreed: vec![], hold: true });
        assert_eq!(step(&mut e, &with(view(&f, t(150), 1), "qa", ready(t(139)))), merge(false));
    }
}

/// Провал проверки тоже ждёт: возврат закрыл бы сессию вместе с проверкой безопасности.
#[test]
fn finding_after_the_check_is_answered_without_changes_or_checked_anew() {
    let starts = [checking_early, checking_while_busy];
    for (changes, start) in starts.into_iter().flat_map(|start| [(false, start), (true, start)]) {
        let (mut e, f) = (engine(), pair("open", "open"));
        start(&mut e, &f);
        // Проверка давно прошла и ждёт разрешения; замечание пришло только теперь.
        e.sessions(busy(&["qa"]), t(300));
        let changed = if changes { HashSet::from(["a".to_owned()]) } else { HashSet::new() };
        let woken = View { changed, ..with(view(&f, t(300), 1), "qa", pulse(t(299), None, 0)) };
        let first = step(&mut e, &woken);
        e.sessions(state("qa", State::Done), t(320));
        let done = with(view(&f, t(320), 1), "qa", ready(t(319)));
        if changes {
            assert_eq!(first, Decision::Drop { issue: "a".into() });
            e.checked("a", Err(failed("остановлена")));
            assert_eq!(step(&mut e, &done), Decision::Check { issue: "a".into(), agreed: vec![], hold: false });
        } else {
            assert_eq!((first, step(&mut e, &done)), (Decision::Wait, merge(true)));
        }
    }
}

#[test]
fn early_check_of_a_task_that_left_is_dropped() {
    let (mut e, f) = (engine(), pair("open", "open"));
    checking_early(&mut e, &f);
    let closed = pair("closed", "open");
    assert_eq!(step(&mut e, &view(&closed, t(110), 1)), Decision::Drop { issue: "a".into() });
    let (mut e, f) = (engine(), pair("open", "open"));
    checking_early(&mut e, &f);
    e.halted("a");
    assert_eq!(step(&mut e, &view(&f, t(110), 1)), Decision::Drop { issue: "a".into() });
}

fn failed(tail: &str) -> Flaw {
    Flaw::Check { code: Some(1), tail: tail.into(), minutes: 20, both: String::new() }
}

#[test]
fn stopped_queue_counts_what_the_check_has_merged() {
    let (mut e, f) = (engine(), pair("open", "open"));
    checking(&mut e, &f);
    assert_eq!(e.settle(), [], "пока не влита, она не сделана");
    e.checked("a", Ok(()));
    assert_eq!(e.settle(), [("a".to_owned(), Some("qa".to_owned()))]);
    assert_eq!((jobs(&e), e.queue().done.as_slice()), (vec![], &["a".to_owned()][..]));
    assert_eq!(e.settle(), [], "второй раз не называет");

    // Открыта снова и влита ещё раз: вторую сессию тоже надо остановить.
    checking(&mut e, &f);
    e.checked("a", Ok(()));
    assert_eq!(e.settle(), [("a".to_owned(), Some("qa".to_owned()))]);
    assert_eq!(e.queue().done, ["a"]);
}

#[test]
fn ready_work_is_checked_at_once_and_the_task_closes() {
    let (mut e, f) = (engine(), pair("open", "open"));
    let v = checking(&mut e, &f);
    e.checked("a", Ok(()));
    assert_eq!(step(&mut e, &v), Decision::Wait, "задачи перечитает цикл");
    let f = pair("closed", "open");
    assert_eq!(step(&mut e, &view(&f, t(105), 1)), Decision::ListSessions);
    e.sessions(busy(&[]), t(106));
    assert_eq!(step(&mut e, &view(&f, t(107), 1)), launch("b"));
}

#[test]
fn quick_session_is_checked_without_waiting_for_the_list_to_settle() {
    let (mut e, f) = (engine(), pair("open", "open"));
    fill(&mut e, &view(&f, t(0), 1));
    e.sessions(state("qa", State::Done), t(3));
    let v = |last| with(view(&f, t(3), 1), "qa", ready(t(last)));
    assert_eq!(step(&mut e, &v(-5)), Decision::Wait, "это слова до продолжения");
    assert!(matches!(step(&mut e, &v(2)), Decision::Check { .. }));
}

/// Claude Code бывает час держит законченный ход занятым: в `jobs/<id>/timeline.jsonl` за ходом
/// нет «done», пока сессию не спишут за простой (`bg retire … idle 60m` в daemon.log, 2.1.353).
#[test]
fn finished_turn_is_checked_though_the_list_still_says_busy() {
    let (mut e, f) = (engine(), pair("open", "open"));
    fill(&mut e, &view(&f, t(0), 1));
    e.sessions(busy(&["qa"]), t(100));
    let settled = t(99) + SETTLED;
    let at = |now, p| with(view(&f, now, 1), "qa", p);
    assert_eq!(step(&mut e, &at(t(100), over(t(99)))), Decision::Wait, "журнал хода ещё дописывают");
    assert_eq!(step(&mut e, &at(settled, ready(t(99)))), Decision::Wait, "ход не кончен");
    let check = Decision::Check { issue: "a".into(), agreed: vec![], hold: true };
    assert_eq!(step(&mut e, &at(settled, over(t(99)))), check);
    // Так и не освободилась: вливают в прежний срок, не раньше.
    let minute = t(99) + QUIET;
    assert_eq!(step(&mut e, &at(minute - SignedDuration::from_secs(1), over(t(99)))), Decision::Wait);
    assert_eq!(step(&mut e, &at(minute, over(t(99)))), merge(false));
}

#[test]
fn freed_session_lets_the_early_check_merge_before_the_minute() {
    let (mut e, f) = (engine(), pair("open", "open"));
    checking_while_busy(&mut e, &f);
    e.sessions(state("qa", State::Done), t(110));
    // Освободилась, но её коммит ещё проверяют на безопасность.
    let v = || with(view(&f, t(110), 1), "qa", over(t(99)));
    assert_eq!(step(&mut e, &guarded(v())), Decision::Wait);
    assert_eq!(step(&mut e, &v()), merge(false));
}

/// Продолженная сессия первые секунды не пишет ничего, и в журнале стоит её прошлое «готово».
#[test]
fn ready_from_before_the_continuation_starts_no_check() {
    let (mut e, f) = (engine(), pair("open", "open"));
    fill(&mut e, &view(&f, t(0), 1));
    e.launched("a", "qa".into(), t(200));
    e.sessions(busy(&["qa"]), t(200) + LAUNCH_GRACE);
    let v = |last| with(view(&f, t(200) + LAUNCH_GRACE + SETTLED, 1), "qa", over(last));
    assert_eq!(step(&mut e, &v(t(190))), Decision::Wait);
    assert!(matches!(step(&mut e, &v(t(210))), Decision::Check { .. }));
}

/// Ход закончен по журналу, а список всё ещё показывает сессию занятой: движок просит проверить работу.
fn checking_busy<'a>(e: &mut Engine, f: &'a Forest) -> View<'a> {
    fill(e, &view(f, t(0), 1));
    let now = t(99) + QUIET;
    e.sessions(busy(&["qa"]), now);
    let v = with(view(f, now, 1), "qa", Pulse { ended: true, ..ready(t(99)) });
    assert!(matches!(step(e, &v), Decision::Check { .. }));
    v
}

#[test]
fn flaw_reaches_the_agent_though_the_list_still_says_busy() {
    let (mut e, f) = (engine(), pair("open", "open"));
    let v = checking_busy(&mut e, &f);
    e.checked("a", Err(failed("нет скидки")));
    assert_eq!(step(&mut e, &v), Decision::ListSessions);
    e.sessions(busy(&["qa"]), v.now);
    assert_eq!(step(&mut e, &v), wake("a", Words::Fix(failed("нет скидки"))));
}

#[test]
fn answer_reaches_the_agent_though_the_list_still_says_busy() {
    let (mut e, f) = (engine(), pair("open", "open"));
    let v = checking_busy(&mut e, &f);
    e.checked("a", Err(Flaw::TestsCut { tests: vec!["price".into()], free: true }));
    step(&mut e, &v);
    let answer = Words::Answer("верни как было".into());
    assert!(e.answered("a", answer.clone()), "{:?}", why(&e, "a"));
    assert_eq!(step(&mut e, &v), wake("a", answer));
}

/// Список был свежим на старте проверки, а к её провалу снова показывает законченную сессию занятой.
fn failed_quickly<'a>(e: &mut Engine, f: &'a Forest) -> View<'a> {
    fill(e, &view(f, t(0), 1));
    e.sessions(state("qa", State::Done), t(100));
    let v = with(view(f, t(100), 1), "qa", Pulse { ended: true, ..ready(t(99)) });
    assert!(matches!(step(e, &v), Decision::Check { .. }));
    e.checked("a", Err(failed("нет скидки")));
    assert_eq!(step(e, &v), Decision::ListSessions);
    e.sessions(busy(&["qa"]), t(102));
    View { now: t(102), listed: t(102), ..v }
}

#[test]
fn flaw_of_a_quick_check_is_not_lost_while_the_list_lags() {
    let (mut e, f) = (engine(), pair("open", "open"));
    let v = failed_quickly(&mut e, &f);
    assert_eq!(step(&mut e, &v), Decision::Wait, "конец хода ещё свежий");
    let later = View { now: t(200), listed: t(200), ..v };
    assert_eq!(step(&mut e, &later), wake("a", Words::Fix(failed("нет скидки"))));
}

#[test]
fn returned_work_continued_in_a_terminal_is_not_woken_twice() {
    let (mut e, f) = (engine(), pair("open", "open"));
    let v = failed_quickly(&mut e, &f);
    // Продолженная сессия теряет в журнале и READY, и конец хода.
    let v = with(v, "qa", pulse(t(101), None, 0));
    assert_eq!(step(&mut e, &v), Decision::Wait);
    assert!(!e.queue().jobs[0].stopped);
}

/// Проваливает проверку задачи, которую вернули сессии, и доводит до следующей проверки.
fn fixed<'a>(e: &mut Engine, f: &'a Forest, v: &View<'a>, flaw: Flaw) -> View<'a> {
    assert_eq!(step(e, v), wake("a", Words::Fix(flaw)));
    let at = v.now + SignedDuration::from_mins(5);
    e.launched("a", "qa".into(), at);
    e.sessions(state("qa", State::Done), at + LAUNCH_GRACE);
    let v = with(view(f, at + LAUNCH_GRACE, 1), "qa", ready(at));
    assert!(matches!(step(e, &v), Decision::Check { .. }), "исправленное проверяют снова");
    v
}

/// Отдаёт задаче провалы по порядку: все, кроме последнего, возвращаются сессии.
fn parked_after(flaws: &[Flaw]) -> Option<Why> {
    let (mut e, f) = (engine(), pair("open", "open"));
    let mut v = checking(&mut e, &f);
    let (last, returned) = flaws.split_last().unwrap();
    for flaw in returned {
        e.checked("a", Err(flaw.clone()));
        assert_eq!(step(&mut e, &v), Decision::ListSessions, "{flaw:?} — агенту");
        v = fixed(&mut e, &f, &v, flaw.clone());
    }
    e.checked("a", Err(last.clone()));
    assert_ne!(step(&mut e, &v), Decision::ListSessions, "{last:?} — человеку");
    why(&e, "a").cloned()
}

/// Проваливает проверки по порядку, пока движок не откажется вернуть работу той же сессии; модель
/// задачи — `model`.
fn failing<'a>(e: &mut Engine, f: &'a Forest, model: &str, flaws: &[Flaw]) -> View<'a> {
    let on = |v: View<'a>| View { models: HashMap::from([("a".to_owned(), model.to_owned())]), ..v };
    let mut v = on(checking(e, f));
    let (last, returned) = flaws.split_last().unwrap();
    for flaw in returned {
        e.checked("a", Err(flaw.clone()));
        assert_eq!(step(e, &v), Decision::ListSessions, "{flaw:?} — агенту");
        v = on(fixed(e, f, &v, flaw.clone()));
    }
    e.checked("a", Err(last.clone()));
    v
}

fn restarted(e: &Engine) -> Engine {
    Engine::new(serde_json::from_str(&serde_json::to_string(e.queue()).unwrap()).unwrap())
}

#[test]
fn a_stronger_model_takes_the_task_once_after_the_last_fix() {
    let flaws: Vec<_> = ["нет скидки", "нет налога", "нет доставки", "нет итога"].map(failed).into();
    let same = vec![failed("нет скидки"), failed("нет скидки")];
    for (model, level, flaws) in
        [("haiku", Level::Medium, &flaws), ("sonnet", Level::Hard, &flaws), ("sonnet", Level::Hard, &same)]
    {
        let (mut e, f) = (engine(), pair("open", "open"));
        let v = failing(&mut e, &f, model, flaws);
        assert_eq!(step(&mut e, &v), Decision::ListSessions, "{model}");
        let (last, tried) = flaws.split_last().unwrap();
        let raise = Raise { level, from: "qa".into(), tried: tried.to_vec() };
        assert_eq!(e.queue().raised["a"], raise);
        assert!(!e.queue().fixes.contains_key("a") && e.queue().failed.is_empty(), "счёт — заново");
        // Контекст мал, порог не задан, а сессия всё равно новая.
        assert_eq!(step(&mut e, &v), renew(Words::Fix(last.clone()), None, 0), "{model}");
        e.launched("a", "qb".into(), v.now);

        // Новая ошибается так же: у неё свой счёт, а второй раз не поднимают, хоть модель и не opus.
        for _ in 0..2 {
            assert_eq!(why(&e, "a"), None);
            let at = e.queue().job("a").unwrap().since + LAUNCH_GRACE;
            e.sessions(state("qb", State::Done), at);
            let v = View { models: v.models.clone(), ..with(view(&f, at, 1), "qb", ready(at)) };
            assert!(matches!(step(&mut e, &v), Decision::Check { .. }));
            e.checked("a", Err(last.clone()));
            if step(&mut e, &v) == Decision::ListSessions {
                let words = Words::Fix(last.clone());
                assert_eq!(step(&mut e, &v), Decision::Wake { issue: "a".into(), session: "qb".into(), words });
                e.launched("a", "qb".into(), at);
            }
        }
        assert_eq!(why(&e, "a").cloned(), stopped(last.clone(), true), "{model}");
    }
}

#[test]
fn by_their_word_the_person_gives_a_failing_task_to_a_stronger_model() {
    let flaws = [failed("нет скидки"), failed("нет налога")];
    let (mut e, f) = (engine(), pair("open", "open"));
    let off: fn(View) -> View = |v| View { patience: Patience { fixes: 1, ..Patience::default() }, ..v };
    assert!(!Patience::default().stronger, "сама очередь сильнее не берёт, пока не попросят");
    let v = off(failing(&mut e, &f, "sonnet", &flaws));
    assert_ne!(step(&mut e, &v), Decision::ListSessions, "сама не поднимает");
    assert!(e.takes_raise("a") && !e.takes_raise("b"));

    assert!(e.raise("a", Level::Hard));
    assert!(!e.raise("a", Level::Hard), "второй раз на тот же уровень не поднять");
    let raise = Raise { level: Level::Hard, from: "qa".into(), tried: vec![flaws[0].clone()] };
    assert_eq!(e.queue().raised["a"], raise);
    assert_eq!(why(&e, "a"), Some(&Why::Ready));
    assert_eq!(step(&mut e, &v), renew(Words::Fix(flaws[1].clone()), None, 0), "та же ветка, новая сессия");
}

#[test]
fn a_question_is_not_answered_by_a_stronger_model() {
    let (mut e, f) = (engine(), pair("open", "open"));
    let v = checking(&mut e, &f);
    e.checked("a", Err(Flaw::Held { mark: "x".into(), before: Before::Merge }));
    step(&mut e, &v);
    assert!(!e.takes_raise("a") && !e.raise("a", Level::Hard), "остановка перед слиянием — не провал");
}

#[test]
fn the_person_is_called_at_once_when_no_stronger_model_may_help() {
    let same = [failed("нет скидки"), failed("нет скидки")];
    let killed = Flaw::Check { code: Some(137), tail: "Killed".into(), minutes: 20, both: String::new() };
    let run = |model: &str, flaws: &[Flaw], change: fn(View) -> View| {
        let (mut e, f) = (engine(), pair("open", "open"));
        let v = change(failing(&mut e, &f, model, flaws));
        assert_ne!(step(&mut e, &v), Decision::ListSessions, "{model}");
        assert!(e.queue().raised.is_empty());
        why(&e, "a").cloned()
    };
    let repeated = stopped(same[1].clone(), true);
    for model in ["opus", "fable", "claude-sonnet-5-6"] {
        assert_eq!(run(model, &same, |v| v), repeated, "{model}");
    }
    assert_eq!(run("sonnet", &same, |v| View { models: HashMap::new(), ..v }), repeated, "модель выбрал человек");
    let dear: fn(View) -> View =
        |v| View { past: HashMap::from([("a".to_owned(), Cost { micros: 41_000_000, tokens: 0 })]), ..v };
    assert_eq!(run("sonnet", &same, dear), repeated, "потолок цены");
    let long: fn(View) -> View =
        |v| View { past: HashMap::from([("a".to_owned(), Cost { micros: 0, tokens: 21_000_000 })]), ..v };
    assert_eq!(run("sonnet", &same, long), repeated, "потолок токенов");
    assert_eq!(run("sonnet", std::slice::from_ref(&killed), |v| v), stopped(killed, false), "ошибка не для агента");
    let none: fn(View) -> View = |v| View { patience: Patience { fixes: 0, ..Patience::default() }, ..v };
    assert_eq!(run("sonnet", &same[..1], none), stopped(same[0].clone(), false), "исправлений не просили");
    let off: fn(View) -> View = |v| View { patience: Patience { stronger: false, ..Patience::default() }, ..v };
    assert_eq!(run("sonnet", &same, off), repeated, "подъём выключен");
}

#[test]
fn the_change_of_models_survives_stop_and_resume_and_happens_once() {
    let same = [failed("нет скидки"), failed("нет скидки")];
    let (mut e, f) = (engine(), pair("open", "open"));
    let v = failing(&mut e, &f, "haiku", &same);
    assert_eq!(step(&mut e, &v), Decision::ListSessions);
    // Остановили раньше, чем началась новая сессия.
    let mut e = restarted(&e);
    e.resume();
    e.sessions(busy(&[]), v.now);
    let next = renew(Words::Fix(same[1].clone()), None, 0);
    assert_eq!(step(&mut e, &v), next);
    // Не запустилась — прежнюю, слабую, всё равно не будят.
    e.launch_failed("a", "claude не ответил".into(), v.now);
    let mut e = restarted(&e);
    e.resume();
    e.sessions(busy(&[]), v.now);
    assert_eq!(step(&mut e, &v), next);
    e.launched("a", "qb".into(), v.now);

    let mut e = restarted(&e);
    e.resume();
    assert_eq!(e.queue().raised("a"), Some(Level::Medium));
    let mut now = v.now;
    for returned in [true, false] {
        now += LAUNCH_GRACE;
        e.sessions(state("qb", State::Done), now);
        let v = View { models: v.models.clone(), ..with(view(&f, now, 1), "qb", ready(now)) };
        assert!(matches!(step(&mut e, &v), Decision::Check { .. }));
        e.checked("a", Err(same[0].clone()));
        assert_eq!(step(&mut e, &v) == Decision::ListSessions, returned);
        if returned {
            assert!(matches!(step(&mut e, &v), Decision::Wake { .. }));
            e.launched("a", "qb".into(), now);
        }
    }
    assert_eq!(why(&e, "a").cloned(), stopped(same[0].clone(), true));
    // И возврат человеком права на второй подъём не даёт.
    assert!(e.retry("a", &HashSet::new()));
    assert!(e.queue().raised.contains_key("a"));
}

/// Очередь останавливают, когда поднятую задачу уже влили: открытую снова начинают заново.
#[test]
fn a_raised_task_merged_as_the_queue_stops_loses_its_raise() {
    let (mut e, f) = (engine(), pair("open", "open"));
    let v = failing(&mut e, &f, "haiku", &[failed("нет скидки"), failed("нет скидки")]);
    assert_eq!(step(&mut e, &v), Decision::ListSessions);
    assert_eq!(e.queue().raised("a"), Some(Level::Medium));
    e.checked("a", Ok(()));
    assert_eq!(e.settle().len(), 1);
    assert_eq!(e.queue().raised("a"), None);
}

/// `bdvr stop` забывает очередь, а новая берёт подъёмы прежней.
#[test]
fn a_new_queue_remembers_the_raise_of_a_task_still_open() {
    let same = [failed("нет скидки"), failed("нет скидки")];
    let (mut e, f) = (engine(), pair("open", "open"));
    let v = failing(&mut e, &f, "haiku", &same);
    assert_eq!(step(&mut e, &v), Decision::ListSessions);
    let former = e.queue().raised.clone();

    let next = |f: &Forest| {
        let mut q = Queue::new(Target::Project, t(0));
        q.inherit(former.clone(), ["a".to_owned()].into(), f);
        q
    };
    assert!(next(&f).unreviewed.contains("a"));
    assert!(next(&pair("closed", "open")).unreviewed.is_empty());
    assert_eq!(next(&f).raised("a"), Some(Level::Medium));
    assert_eq!(next(&pair("closed", "open")).raised("a"), None, "закрытая начнёт заново");
    assert_eq!(next(&Forest::new(Vec::new())).raised("a"), None, "удалённая — тоже");
}

#[test]
fn a_limit_is_waited_out_instead_of_waking_the_weaker_session() {
    let same = [failed("нет скидки"), failed("нет скидки")];
    let (mut e, f) = (engine(), pair("open", "open"));
    let v = failing(&mut e, &f, "sonnet", &same);
    assert_eq!(step(&mut e, &v), Decision::ListSessions);
    let mut q = e.queue().clone();
    q.limit = Some(v.now + SignedDuration::from_mins(30));
    let mut e = Engine::new(q);
    e.sessions(state("qa", State::Done), v.now);
    // Прежняя — на другом аккаунте: её лимит не держит, а новой начинаться на своём.
    let v = View { away: ["qa".to_owned()].into(), ..v };
    assert_eq!(step(&mut e, &v), Decision::Wait);
    let v = View { now: v.now + SignedDuration::from_mins(31), ..v };
    assert_eq!(step(&mut e, &v), renew(Words::Fix(same[1].clone()), None, 0));
}

fn stopped(flaw: Flaw, repeated: bool) -> Option<Why> {
    Some(Why::Check { flaw, repeated })
}

#[test]
fn failed_check_goes_back_to_the_same_session() {
    let flaws: Vec<_> = ["нет скидки", "нет налога", "нет доставки", "нет итога"].map(failed).into();
    assert_eq!(flaws.len(), MAX_FIXES as usize + 1);
    assert_eq!(parked_after(&flaws), stopped(failed("нет итога"), false), "дальше решает человек");
}

#[test]
fn same_error_twice_in_a_row_waits_for_the_person() {
    let flaws = [failed("test a ... 9.8s FAILED at 12:59"), failed("test a ... 10.25s FAILED at 13:00")];
    assert_eq!(parked_after(&flaws), stopped(flaws[1].clone(), true));
}

#[test]
fn shifted_cut_of_a_long_output_is_the_same_error() {
    let flaws = [failed("…ng 9s\ntest a FAILED"), failed("…g 10s\ntest a FAILED")];
    assert_eq!(parked_after(&flaws), stopped(flaws[1].clone(), true));
}

#[test]
fn other_exit_code_is_another_error() {
    let other = Flaw::Check { code: Some(2), tail: "нет скидки".into(), minutes: 20, both: String::new() };
    let flaws = [failed("нет скидки"), other.clone(), failed("нет скидки"), other.clone()];
    assert_eq!(parked_after(&flaws), stopped(other, false));
}

#[test]
fn another_flaw_between_breaks_the_row() {
    let accept = Flaw::Accept { what: "нет скидки".into(), both: String::new() };
    let flaws = [failed("нет скидки"), accept, failed("нет скидки"), failed("нет скидки")];
    assert_eq!(parked_after(&flaws), stopped(failed("нет скидки"), true));
}

#[test]
fn other_flaws_are_counted_as_before() {
    let accept = Flaw::Accept { what: "нет скидки".into(), both: String::new() };
    let flaws = vec![accept.clone(); MAX_FIXES as usize + 1];
    assert_eq!(parked_after(&flaws), stopped(accept, false));
}

#[test]
fn retried_task_forgets_the_last_error_and_a_restart_does_not() {
    let (mut e, f) = (engine(), pair("open", "open"));
    let v = checking(&mut e, &f);
    e.checked("a", Err(failed("нет скидки")));
    step(&mut e, &v);
    let saved = serde_json::to_string(e.queue()).unwrap();
    let mut e = Engine::new(serde_json::from_str(&saved).unwrap());
    e.sessions(state("qa", State::Done), v.now);
    let v = fixed(&mut e, &f, &v, failed("нет скидки"));
    e.checked("a", Err(failed("нет скидки")));
    step(&mut e, &v);
    assert_eq!(why(&e, "a"), stopped(failed("нет скидки"), true).as_ref());
    assert!(e.retry("a", &HashSet::new()));
    assert!(e.queue().failed.is_empty());
}

#[test]
fn new_code_of_others_is_not_counted_as_a_mistake() {
    let (mut e, f) = (engine(), pair("open", "open"));
    let v = checking(&mut e, &f);
    e.checked("a", Err(Flaw::NewCode { files: "a".into() }));
    step(&mut e, &v);
    assert_eq!(step(&mut e, &v), wake("a", Words::Fix(Flaw::NewCode { files: "a".into() })));
    assert_eq!(e.queue().fixes["a"], 0);
}

#[test]
fn person_decides_what_the_agent_may_not() {
    let (mut e, f) = (engine(), pair("open", "open"));
    let v = checking(&mut e, &f);
    let flaw = Flaw::TestsCut { tests: vec!["tests/a: файл удалён".into()], free: true };
    e.checked("a", Err(flaw.clone()));
    step(&mut e, &v);
    assert_eq!(why(&e, "a"), Some(&Why::Check { flaw, repeated: false }));
    e.resume();
    assert!(why(&e, "a").is_some_and(Why::consent), "«дальше» всей очереди — не согласие");
    // Согласие — не новая работа агента: ту же работу проверяют ещё раз.
    assert!(e.retry("a", &HashSet::new()));
    step(&mut e, &v);
    let at = t(100) + LAUNCH_GRACE;
    e.sessions(state("qa", State::Done), at);
    let v = with(view(&f, at, 1), "qa", ready(t(99)));
    assert_eq!(
        step(&mut e, &v),
        Decision::Check { issue: "a".into(), agreed: vec!["tests/a: файл удалён".into()], hold: false }
    );
}

/// Настройка теперь разрешает принять: ту же работу проверяют ещё раз, но согласия это не даёт —
/// что принять нельзя, проверка остановит снова.
#[test]
fn work_held_for_cut_tests_is_checked_again_once_the_queue_may_accept_them() {
    let (mut e, f) = (engine(), pair("open", "open"));
    let v = checking(&mut e, &f);
    let flaw = Flaw::TestsCut { tests: vec!["tests/a: файл удалён".into()], free: true };
    e.checked("a", Err(flaw));
    step(&mut e, &v);
    e.resume();
    e.accept_cuts();
    assert_eq!(why(&e, "a"), Some(&Why::Recheck));
    step(&mut e, &v);
    let at = t(100) + LAUNCH_GRACE;
    e.sessions(state("qa", State::Done), at);
    let v = with(view(&f, at, 1), "qa", ready(t(99)));
    assert_eq!(step(&mut e, &v), Decision::Check { issue: "a".into(), agreed: Vec::new(), hold: false });
}

/// Прежняя версия не записывала, может ли очередь принять строки сама: такую работу проверяют ещё раз.
#[test]
fn work_held_by_an_older_version_is_checked_again_too() {
    let flaw = Flaw::TestsCut { tests: vec!["tests/a: файл удалён".into()], free: false };
    let mut old = serde_json::to_string(&flaw).unwrap();
    old = old.replace(",\"free\":false", "");
    assert!(!old.contains("free"), "{old}");
    assert!(matches!(serde_json::from_str(&old).unwrap(), Flaw::TestsCut { free: true, .. }));
}

/// Хуки и файлы сборки очередь принять не может: проверять такую работу заново незачем, а
/// вернувшись, две такие снова остановили бы очередь до того, как она возьмёт новую.
#[test]
fn work_the_queue_cannot_accept_does_not_come_back_on_resume() {
    let (mut e, f) = (engine(), wide(&[]));
    assert_eq!(fill(&mut e, &view(&f, t(0), 1)), ["a"]);
    let check = |e: &mut Engine, id: &str, at| {
        let session = format!("q{id}");
        e.sessions(state(&session, State::Done), at);
        let v = with(view(&f, at, 1), &session, ready(at));
        assert!(matches!(step(e, &v), Decision::Check { .. }));
        e.checked(id, Err(Flaw::TestsCut { tests: vec![".claude/settings.json: изменён".into()], free: false }));
        step(e, &v)
    };
    assert_eq!(check(&mut e, "a", t(100)), launch("b"));
    e.launched("b", "qb".into(), t(100));
    check(&mut e, "b", t(200));
    assert_eq!(pause(&e), Some(&Pause::Stuck { issues: vec!["a".into(), "b".into()] }));
    let v = view(&f, t(200), 1);
    e.resume();
    e.accept_cuts();
    assert_eq!(fill(&mut e, &v), ["c"]);
    assert!(["a", "b"].iter().all(|id| why(&e, id).is_some_and(Why::consent)), "{:?}", e.queue().parked);
}

#[test]
fn touched_checks_are_accepted_only_by_retry() {
    let (mut e, f) = (engine(), pair("open", "open"));
    let v = checking(&mut e, &f);
    let flaw = Flaw::ChecksChanged { names: vec!["price".into()], mark: "проверки abc".into() };
    e.checked("a", Err(flaw));
    step(&mut e, &v);
    e.resume();
    assert!(why(&e, "a").is_some_and(Why::consent), "«дальше» всей очереди — не согласие");
    assert!(e.retry("a", &HashSet::new()) && why(&e, "a") == Some(&Why::Recheck));
    assert_eq!(e.queue().agreed["a"], ["проверки abc"]);
}

#[test]
fn changed_hooks_are_accepted_only_by_retry() {
    let (mut e, f) = (engine(), pair("open", "open"));
    let v = checking(&mut e, &f);
    let flaw = Flaw::GitChanged { names: vec![".git/config".into()], mark: "git abc".into(), keys: Default::default() };
    e.checked("a", Err(flaw));
    step(&mut e, &v);
    e.resume();
    assert!(why(&e, "a").is_some_and(Why::consent), "«дальше» всей очереди — не согласие");
    assert!(e.retry("a", &HashSet::new()) && why(&e, "a") == Some(&Why::Recheck));
    assert_eq!(e.queue().agreed["a"], ["git abc"]);
}

#[test]
fn persons_word_about_unmerged_work_reaches_the_agent() {
    let (mut e, f) = (engine(), pair("open", "open"));
    let v = checking(&mut e, &f);
    e.checked("a", Err(Flaw::CheckChanged));
    step(&mut e, &v);
    let words = Words::Answer("верни .bdv/check".into());
    assert!(e.answered("a", words.clone()));
    let mut d = step(&mut e, &v);
    for _ in 0..3 {
        if d == Decision::Wait || d == Decision::ListSessions {
            d = step(&mut e, &v);
        }
    }
    assert_eq!(d, wake("a", words));
}

#[test]
fn ready_work_is_merged_even_when_it_cost_too_much() {
    let (mut e, f) = (engine(), pair("open", "open"));
    fill(&mut e, &view(&f, t(0), 1));
    e.sessions(state("qa", State::Done), t(100));
    let v = with(view(&f, t(100), 1), "qa", Pulse { micros: 90_000_000, ..ready(t(99)) });
    assert!(matches!(step(&mut e, &v), Decision::Check { .. }));
}

#[test]
fn task_closed_past_the_queue_stops_it() {
    for (b, goes_on) in [("open", launch("b")), ("closed", Decision::Finished)] {
        let mut e = engine();
        fill(&mut e, &view(&pair("open", "open"), t(0), 1));
        let f = pair("closed", b);
        let v = View { unmerged: HashSet::from(["a".to_owned()]), ..view(&f, t(30), 1) };
        assert_eq!(e.step(&v), Decision::ListSessions);
        e.sessions(busy(&[]), t(31));
        assert_eq!(e.step(&v), Decision::Paused);
        assert_eq!(pause(&e), Some(&Pause::Unmerged { issue: "a".into() }));
        assert_eq!(e.step(&v), Decision::Wait, "без человека дальше не идёт");
        e.resume();
        assert_eq!(e.step(&v), goes_on, "сказано один раз");
    }
}

#[test]
fn own_merge_is_remembered_and_its_cleanup_is_waited_for() {
    let (mut e, f) = (engine(), pair("open", "open"));
    checking(&mut e, &f);
    let f = pair("closed", "open");
    // Ветку уже убрали: по git не видно, куда делся код.
    let v = |at| View { unmerged: HashSet::from(["a".to_owned()]), ..view(&f, t(at), 1) };
    e.sessions(busy(&[]), t(104));
    assert_eq!(e.step(&v(105)), Decision::Wait, "задача закрыта, но проверка ещё убирает за ней");
    e.checked("a", Ok(()));
    assert_eq!(e.step(&v(106)), Decision::ListSessions);
    e.sessions(busy(&[]), t(107));
    assert_eq!(e.step(&v(108)), launch("b"));
    assert!(e.queue().merged.contains("a"));

    // Задачу открыли снова: о новой работе прежняя запись ничего не говорит.
    e.launched("b", "qb".into(), t(109));
    assert_eq!(e.step(&view(&pair("open", "open"), t(110), 2)), launch("a"));
    assert!(!e.queue().merged.contains("a"));
}

#[test]
fn a_spent_budget_takes_no_new_tasks_and_finishes_the_started_ones() {
    let mut q = Queue::new(Target::Group("rel".into()), t(0));
    q.budget = Some(10_000_000);
    let mut e = Engine::new(q);
    let f = wide(&[]);
    let v = view(&f, t(0), 2);
    assert_eq!(e.step(&v), launch("a"));
    e.launched("a", "qa".into(), t(0));

    // Дошли ровно до предела: второе место свободно, но новую задачу не берут.
    let v = View { spent: 10_000_000, ..view(&f, t(10), 2) };
    assert_eq!(e.step(&v), Decision::Paused);
    assert_eq!(e.queue().pause, Some(Pause::Budget { spent: 10_000_000, limit: 10_000_000, day: false }));
    assert!(e.queue().moving(), "начатую доводят");

    // Без нового предела resume тут же встаёт снова, с новым — берёт дальше.
    e.resume();
    assert_eq!(e.step(&v), Decision::Paused);
    e.set_budget(Some(20_000_000), None);
    e.resume();
    assert_eq!(e.step(&v), launch("b"));
}

#[test]
fn the_day_budget_counts_what_was_spent_today() {
    let mut q = Queue::new(Target::Group("rel".into()), t(0));
    q.day_budget = Some(5_000_000);
    let mut e = Engine::new(q);
    let f = wide(&[]);
    let v = View { spent: 100_000_000, spent_today: 6_000_000, ..view(&f, t(0), 1) };
    assert_eq!(e.step(&v), Decision::Paused);
    assert_eq!(e.queue().pause, Some(Pause::Budget { spent: 6_000_000, limit: 5_000_000, day: true }));
}

#[test]
fn a_spent_budget_does_not_hold_the_end_of_the_queue() {
    let mut q = Queue::new(Target::Group("rel".into()), t(0));
    q.budget = Some(1);
    let mut e = Engine::new(q);
    let f = wide(&[("a", "closed"), ("b", "closed"), ("c", "closed"), ("d", "closed"), ("e", "closed")]);
    let v = View { spent: 2, ..view(&f, t(0), 1) };
    assert_eq!(e.step(&v), Decision::Finished);
}

/// Вид с порогом 100 тыс. токенов, где у сессии задачи a такой контекст и такая цена.
fn sized<'a>(v: View<'a>, session: &str, context: u64, micros: u64) -> View<'a> {
    let p = Pulse { context, micros, ..ready(t(99)) };
    View { fresh_above: Some(100_000), ..with(v, session, p) }
}

fn renew(words: Words, flaw: Option<Flaw>, context: u64) -> Decision {
    Decision::Renew { issue: "a".into(), session: "qa".into(), words, flaw, context }
}

/// Работа задачи a не прошла проверку; сессия закончила ход.
fn returned<'a>(e: &mut Engine, f: &'a Forest) -> View<'a> {
    let v = checking(e, f);
    e.checked("a", Err(failed("нет скидки")));
    assert_eq!(step(e, &v), Decision::ListSessions);
    v
}

#[test]
fn returned_work_goes_to_a_new_session_only_above_the_threshold() {
    let f = pair("open", "open");
    let fix = || Words::Fix(failed("нет скидки"));
    for (context, expected) in [(100_000, wake("a", fix())), (100_001, renew(fix(), None, 100_001))] {
        let mut e = engine();
        let v = returned(&mut e, &f);
        assert_eq!(step(&mut e, &sized(v, "qa", context, 0)), expected);
    }
    let mut e = engine();
    let v = returned(&mut e, &f);
    let v = View { fresh_above: None, ..sized(v, "qa", 900_000, 0) };
    assert_eq!(step(&mut e, &v), wake("a", fix()), "без флага — прежняя");
}

#[test]
fn second_session_waits_until_nobody_can_write_to_the_worktree() {
    let (mut e, f) = (engine(), pair("open", "open"));
    returned(&mut e, &f);
    let v = || sized(view(&f, t(101), 1), "qa", 157_000, 0);
    // Очередь упала, начав новую сессию и не успев её записать.
    assert_eq!(step(&mut e, &View { busy: ["a".to_owned()].into(), ..v() }), Decision::Wait);
    // Прежнюю продолжили в терминале.
    e.sessions(busy(&["qa"]), t(101));
    assert_eq!(step(&mut e, &v()), Decision::Wait);
    assert_eq!(e.queue().job("a").unwrap().session.as_deref(), Some("qa"));
}

#[test]
fn answer_goes_to_a_new_session_with_what_the_last_check_found() {
    let (mut e, f) = (engine(), pair("open", "open"));
    let v = returned(&mut e, &f);
    let v = fixed(&mut e, &f, &v, failed("нет скидки"));
    e.checked("a", Err(failed("нет скидки")));
    step(&mut e, &v);
    assert_eq!(why(&e, "a").cloned(), stopped(failed("нет скидки"), true));
    assert!(e.answered("a", Words::Answer("скидка 5%".into())));
    e.resume();
    e.sessions(busy(&[]), t(900));
    let v = sized(view(&f, t(901), 1), "qa", 157_000, 0);
    let words = Words::Answer("скидка 5%".into());
    assert_eq!(step(&mut e, &v), renew(words, Some(failed("нет скидки")), 157_000));
}

#[test]
fn silent_and_cut_off_sessions_are_continued_whatever_their_context() {
    let (mut e, f) = (engine(), pair("in_progress", "open"));
    fill(&mut e, &view(&pair("open", "open"), t(0), 1));
    e.halted("a");
    e.resume();
    e.sessions(busy(&[]), t(61));
    assert_eq!(step(&mut e, &sized(view(&f, t(61), 1), "qa", 157_000, 0)), wake("a", Words::GoOn));
}

#[test]
fn both_sessions_share_the_count_of_fixes_and_the_cost_limit() {
    let (mut e, f) = (engine(), pair("open", "open"));
    let v = returned(&mut e, &f);
    let v = sized(v, "qa", 157_000, 30_000_000);
    assert!(matches!(step(&mut e, &v), Decision::Renew { .. }));
    let fixes = e.queue().fixes.clone();
    e.launched("a", "qa2".into(), t(101));
    assert_eq!((&e.queue().fixes, fixes["a"]), (&fixes, 1));
    assert_eq!(e.queue().job("a").unwrap().session.as_deref(), Some("qa2"), "ведём новую");
    // После перезапуска счёт тот же.
    let mut e = Engine::new(serde_json::from_str(&serde_json::to_string(e.queue()).unwrap()).unwrap());
    e.sessions(busy(&["qa2"]), t(160));
    // Прежнюю, как и любую другую сессию задачи, помнит доска.
    let past = HashMap::from([("a".to_owned(), Cost { micros: 30_000_000, tokens: 0 })]);
    let v = |micros| View { past: past.clone(), ..with(view(&f, t(160), 1), "qa2", pulse(t(160), None, micros)) };
    assert_eq!(step(&mut e, &v(10_000_000)), Decision::Wait);
    step(&mut e, &v(11_000_000));
    assert_eq!(why(&e, "a"), Some(&dear(41)));
}

#[test]
fn failed_change_of_sessions_keeps_the_old_one_and_its_errand() {
    let (mut e, f) = (engine(), pair("open", "open"));
    let v = returned(&mut e, &f);
    let v = sized(v, "qa", 157_000, 0);
    let first = step(&mut e, &v);
    assert!(matches!(first, Decision::Renew { .. }));
    e.launch_failed("a", "сессия qa не остановилась".into(), t(101));
    assert!(matches!(why(&e, "a"), Some(Why::NotLaunched { .. })));
    e.resume();
    e.sessions(busy(&[]), t(110));
    assert_eq!(step(&mut e, &sized(view(&f, t(111), 1), "qa", 157_000, 0)), first);
}

/// a, b, c независимы; в «Where to look» у каждой — своё.
fn looking(a: &str, b: &str, c: &str) -> Forest {
    let all: Vec<_> = [("a", a), ("b", b), ("c", c)]
        .iter()
        .enumerate()
        .map(|(i, (id, at))| {
            json!({"id": id, "title": id, "status": "open", "labels": ["group:rel"], "created_at": t(i as i64), "acceptance_criteria": "готово",
                   "description": format!("## What to build\n\n`src/all.rs`\n\n## Where to look\n\n- {at}\n")})
        })
        .collect();
    Forest::new(serde_json::from_value(json!(all)).unwrap())
}

#[test]
fn tasks_naming_the_same_file_do_not_run_together() {
    let f = looking("`src/x.rs:10`, `src/a.rs`", "Start with: `./src/x.rs`", "`src/c.rs`");
    let mut e = engine();
    assert_eq!(fill(&mut e, &view(&f, t(1), 3)), ["a", "c"]);
    let held = e.clashes(&view(&f, t(2), 3));
    assert_eq!(held, [("b".to_owned(), Hold::SharedFile("a".into(), "src/x.rs".into()))]);
    assert_eq!(bdvr::words::hold(&held[0].1), "ждёт a: общий файл src/x.rs");
    // Убранную из очереди файл не держит: её и так не начнут.
    assert!(e.toggle_drop("b"));
    assert!(e.clashes(&view(&f, t(2), 3)).is_empty());
}

#[test]
fn folders_and_names_are_not_files_and_one_place_ignores_files() {
    let f = looking("`src/`, `Queue`, `Queue::take`", "`src/`, `Queue`, `Queue::take`", "`src/c.rs`");
    assert_eq!(fill(&mut engine(), &view(&f, t(1), 3)), ["a", "b", "c"]);
    let f = looking("`x.rs`", "`x.rs`", "`x.rs`");
    let mut e = engine();
    assert_eq!(fill(&mut e, &view(&f, t(1), 1)), ["a"]);
    assert!(e.clashes(&view(&f, t(2), 1)).is_empty());
    // Управляющие знаки из описания в терминал не попадают: это не путь.
    let esc = looking("`\u{1b}[2J.rs`", "`\u{1b}[2J.rs`", "`c.rs`");
    assert_eq!(fill(&mut engine(), &view(&esc, t(1), 3)), ["a", "b", "c"]);
    // Показ без очереди: идёт первая, остальные ждут её.
    let set = f.set(&Target::Group("rel".into())).unwrap();
    assert_eq!(f.clashes(&set).get("c"), Some(&Hold::SharedFile("a".into(), "x.rs".into())));
}

/// Работу a проверяют, а `queue.ahead` включена.
fn ahead<'a>(e: &mut Engine, f: &'a Forest) -> View<'a> {
    View { ahead: true, ..checking(e, f) }
}

#[test]
fn the_next_task_starts_while_the_handed_over_one_is_checked() {
    let (mut e, f) = (engine(), wide(&[]));
    let v = checking(&mut e, &f);
    assert!(e.startable(&v).is_empty(), "без настройки место занято до слияния");
    let alone = View { ahead: true, alone: true, ..checking(&mut engine(), &f) };
    assert_eq!(step(&mut e, &alone), Decision::Wait, "папка одна на всех");
    let v = View { ahead: true, ..v };
    assert_eq!(e.startable(&v), ["b", "c", "d"], "e ждёт a");
    assert_eq!(fill(&mut e, &v), ["b"], "место одно, и его занял b");
    assert_eq!(jobs(&e), ["a", "b"]);
}

#[test]
fn a_task_at_work_keeps_its_place_with_ahead_too() {
    let (mut e, f) = (engine(), wide(&[]));
    let v = View { ahead: true, ..view(&f, t(0), 1) };
    assert_eq!(fill(&mut e, &v), ["a"]);
    e.sessions(busy(&["qa"]), t(100));
    assert_eq!(step(&mut e, &View { ahead: true, ..view(&f, t(100), 1) }), Decision::Wait);
}

#[test]
fn yes_survives_a_task_that_comes_back_to_the_only_place() {
    let (mut e, f) = (engine(), wide(&[]));
    let v = View { ask: true, ..ahead(&mut e, &f) };
    assert_eq!(step(&mut e, &v), Decision::Paused);
    assert_eq!(pause(&e), Some(&Pause::Ask { issue: "b".into() }));
    // Проверка не прошла, и a снова занимает единственное место.
    e.checked("a", Err(failed("нет скидки")));
    assert_eq!(step(&mut e, &v), Decision::ListSessions);
    e.sessions(state("qa", State::Done), t(100));
    assert!(matches!(step(&mut e, &v), Decision::Wake { .. }));
    e.launched("a", "qa".into(), t(101));
    e.resume();
    e.sessions(busy(&["qa"]), t(102));
    assert_eq!(step(&mut e, &View { ask: true, ahead: true, ..view(&f, t(102), 1) }), Decision::Wait, "b некуда");
    e.sessions(state("qa", State::Done), t(200));
    let v = View { ask: true, ahead: true, ..with(view(&f, t(200), 1), "qa", ready(t(199))) };
    assert!(matches!(step(&mut e, &v), Decision::Check { .. }));
    assert_eq!(step(&mut e, &v), launch("b"), "о ней уже сказали «да»");
}

#[test]
fn an_early_check_frees_the_place_until_the_work_changes() {
    let (mut e, f) = (engine(), wide(&[]));
    checking_early(&mut e, &f);
    let v = View { ahead: true, ..guarded(with(view(&f, t(100), 1), "qa", ready(t(99)))) };
    assert_eq!(e.startable(&v), ["b", "c", "d"]);
    let v = View { changed: HashSet::from(["a".to_owned()]), ..v };
    assert_eq!(step(&mut e, &v), Decision::Drop { issue: "a".into() });
    assert!(e.startable(&v).is_empty(), "проверку отбросили: a снова в работе");
}

#[test]
fn what_waits_for_the_handed_over_task_or_shares_its_file_starts_after_the_merge() {
    let (mut e, f) = (engine(), pair("open", "open"));
    let v = ahead(&mut e, &f);
    assert_eq!(step(&mut e, &v), Decision::Wait, "b ждёт a");
    e.checked("a", Ok(()));
    assert_eq!(step(&mut e, &v), Decision::Wait, "влита, но ещё не закрыта");
    let f = pair("closed", "open");
    let v = View { ahead: true, ..view(&f, t(160), 1) };
    assert_eq!(step(&mut e, &v), Decision::ListSessions);
    e.sessions(state("qa", State::Done), t(160));
    assert_eq!(step(&mut e, &v), launch("b"));

    let (mut e, f) = (engine(), looking("`src/x.rs`", "`src/x.rs`", "`src/c.rs`"));
    let v = ahead(&mut e, &f);
    assert_eq!(e.clashes(&v), [("b".to_owned(), Hold::SharedFile("a".into(), "src/x.rs".into()))]);
    assert_eq!(fill(&mut e, &v), ["c"], "b правит тот же файл, что и a");
}

#[test]
fn returned_work_goes_on_beside_the_next_task_and_nothing_new_starts() {
    let (mut e, f) = (engine(), wide(&[]));
    let v = ahead(&mut e, &f);
    assert_eq!(fill(&mut e, &v), ["b"]);
    e.checked("a", Err(failed("нет скидки")));
    assert_eq!(step(&mut e, &v), Decision::ListSessions);
    e.sessions(state("qa", State::Done), v.now);
    assert_eq!(step(&mut e, &v), wake("a", Words::Fix(failed("нет скидки"))));
    e.launched("a", "qa".into(), v.now);
    e.sessions(busy(&["qa", "qb"]), t(200));
    assert_eq!(step(&mut e, &View { ahead: true, ..view(&f, t(200), 1) }), Decision::Wait, "работают двое");
}

#[test]
fn handed_over_tasks_do_not_pile_up() {
    let (mut e, f) = (engine(), wide(&[]));
    let mut v = ahead(&mut e, &f);
    for (id, session) in [("b", "qb"), ("c", "qc")] {
        assert_eq!(fill(&mut e, &v), [id]);
        v.now += SignedDuration::from_secs(100);
        v.listed = v.now;
        v.pulses.insert(session.into(), ready(v.now - SignedDuration::from_secs(1)));
        let done = ["qa", "qb", "qc"].map(|id| Session { id: id.into(), state: State::Done });
        e.sessions(Some(done.into()), v.now);
        assert_eq!(step(&mut e, &v), Decision::Check { issue: id.into(), agreed: vec![], hold: false });
    }
    assert_eq!(step(&mut e, &v), Decision::Wait, "три открытые сессии — предел памяти");
    v.former.insert("d".into(), ("qd".into(), t(0)));
    v.pulses.insert("qd".into(), ready(t(1)));
    assert_eq!(step(&mut e, &v), Decision::Wait, "и для работы, сданной прежней очереди");
}

#[test]
fn a_yes_during_the_check_starts_the_next_task_and_not_the_check_again() {
    let (mut e, f) = (engine(), wide(&[]));
    let v = View { ask: true, ..ahead(&mut e, &f) };
    assert_eq!(step(&mut e, &v), Decision::Paused);
    assert_eq!(pause(&e), Some(&Pause::Ask { issue: "b".into() }));
    e.resume();
    assert_eq!(fill(&mut e, &v), ["b"]);
    e.sessions(state("qa", State::Done), t(100));
    assert_eq!(step(&mut e, &v), Decision::Wait, "проверка a ещё идёт");
}

#[test]
fn startable_are_only_those_the_queue_would_begin_right_now() {
    let f = wide(&[]);
    let mut e = engine();
    assert_eq!(e.startable(&view(&f, t(0), 2)), ["a", "b", "c", "d"], "e ждёт a");
    assert_eq!(fill(&mut e, &view(&f, t(0), 2)), ["a", "b"]);
    assert!(e.startable(&view(&f, t(1), 2)).is_empty(), "места нет");
    assert_eq!(e.startable(&view(&f, t(1), 3)), ["c", "d"]);
    // У одной занят её агент, у другой уже есть сессия, которую надо продолжить.
    let of = |id: &str| HashSet::from([id.to_owned()]);
    assert_eq!(e.startable(&View { later: of("c"), ..view(&f, t(1), 3) }), ["d"]);
    assert_eq!(e.startable(&View { idle: of("d"), ..view(&f, t(1), 3) }), ["c"]);
    assert!(e.startable(&View { alone: true, ..view(&f, t(1), 3) }).is_empty(), "папка одна на всех");
    e.pause();
    assert!(e.startable(&view(&f, t(1), 3)).is_empty(), "на паузе");

    // Общий файл с начатой задачей.
    let f = looking("`src/x.rs`", "`src/x.rs`", "`src/c.rs`");
    let mut e = engine();
    assert_eq!(step(&mut e, &view(&f, t(1), 3)), launch("a"));
    e.launched("a", "qa".into(), t(1));
    assert_eq!(e.startable(&view(&f, t(2), 3)), ["c"]);

    // Задачу без критериев очередь отложит, а возвращённую человеком начнёт и на перегруженном компьютере:
    // ни ту ни другую он не держит.
    let (mut e, f) = (engine(), unclear(&["a", "b"]));
    let strained = View { strain: Some(Strain::Memory), ..view(&f, t(0), 1) };
    assert_eq!(e.strained(&strained), ["c"]);
    (0..2).for_each(|_| assert_eq!(step(&mut e, &strained), Decision::Wait));
    assert!(e.retry("a", &HashSet::new()));
    assert_eq!(e.strained(&strained), ["c"]);
    assert_eq!(step(&mut e, &strained), launch("a"));
}

#[test]
fn a_busy_processor_holds_a_task_only_beside_a_working_session() {
    let f = wide(&[]);
    let mut e = engine();
    let loaded = |v| View { strain: Some(Strain::Load), ..v };
    let v = loaded(view(&f, t(0), 2));
    assert!(e.strained(&v).is_empty(), "не работает ни одна: ждать некого");
    assert_eq!(fill(&mut e, &v), ["a"], "вторая отняла бы процессор у первой");
    assert_eq!(e.strained(&v), ["b", "c", "d"], "e ждёт a");

    // Работу a сдали: её сессия стоит, а идёт проверка.
    let mut e = engine();
    let v = View { parallel: 2, ..loaded(checking(&mut e, &f)) };
    assert!(e.strained(&v).is_empty());
    assert_eq!(fill(&mut e, &v), ["b"]);

    let short = View { strain: Some(Strain::Memory), ..view(&f, t(0), 2) };
    assert_eq!(engine().strained(&short), ["a", "b", "c", "d"], "без памяти не начать и первую");
    assert_eq!(engine().step(&short), Decision::Wait);
}

/// a, b, c независимы; критериев нет у тех, кто в `bare`.
fn unclear(bare: &[&str]) -> Forest {
    let task = |id: &&str| {
        let criteria = if bare.contains(id) { "" } else { "готово" };
        json!({"id": id, "status": "open", "labels": ["group:rel"], "created_at": t(0), "acceptance_criteria": criteria})
    };
    let all: Vec<_> = ["a", "b", "c"].iter().map(task).collect();
    Forest::new(serde_json::from_value(json!(all)).unwrap())
}

#[test]
fn a_task_without_criteria_waits_and_the_others_go_on() {
    let (mut e, f) = (engine(), unclear(&["a", "b"]));
    let v = view(&f, t(0), 1);
    assert_eq!([step(&mut e, &v), step(&mut e, &v)], [Decision::Wait, Decision::Wait]);
    assert_eq!((why(&e, "a"), why(&e, "b")), (Some(&Why::NoCriteria), Some(&Why::NoCriteria)));
    assert_eq!(step(&mut e, &v), launch("c"), "две подряд — не «застряли»");
    let said = words::parked(e.queue().parked("a").unwrap());
    assert!(said.contains("нет критериев приёмки: допишите их или верните как есть — bdvr retry a"), "{said}");
}

#[test]
fn criteria_or_a_person_bring_the_task_back() {
    let (mut e, f) = (engine(), unclear(&["a", "b", "c"]));
    let v = view(&f, t(0), 3);
    (0..3).for_each(|_| assert_eq!(step(&mut e, &v), Decision::Wait));
    assert_eq!(step(&mut e, &v), Decision::Wait);
    assert!(pause(&e).is_none(), "очередь жива и заметит дописанное");
    // «Дальше» всей очереди — не согласие делать задачу вслепую.
    e.resume();
    assert_eq!(why(&e, "a"), Some(&Why::NoCriteria));
    assert!(e.retry("a", &HashSet::new()));
    assert_eq!(step(&mut e, &v), launch("a"));
    e.launched("a", "qa".into(), t(1));
    // Критерии дописали без всякой команды.
    let f = unclear(&["a", "c"]);
    assert_eq!(step(&mut e, &view(&f, t(2), 3)), launch("b"));
    assert_eq!(why(&e, "c"), Some(&Why::NoCriteria));
}

#[test]
fn a_task_allowed_without_criteria_is_not_asked_about_again() {
    let (mut e, f) = (engine(), unclear(&["a"]));
    let v = view(&f, t(0), 1);
    step(&mut e, &v);
    assert!(e.retry("a", &HashSet::new()));
    assert_eq!(step(&mut e, &v), launch("a"));
    // Ответ на запуск потерян: задача снова ждёт очереди.
    let mut e = Engine::new(serde_json::from_str(&serde_json::to_string(e.queue()).unwrap()).unwrap());
    e.resume();
    assert_eq!(step(&mut e, &v), launch("a"));
}

#[test]
fn waiting_person_is_called_only_for_what_does_not_move_by_itself() {
    let mut queue = Queue::new(Target::Group("rel".into()), t(0));
    let parked = |issue: &str, why| Parked { issue: issue.into(), session: None, since: t(0), why, words: Words::GoOn };
    queue.parked = vec![
        parked("a", Why::Limit { until: t(60) }),
        parked("b", Why::Server { until: t(60) }),
        parked("c", Why::Question { text: "цвет?".into() }),
        parked("d", Why::Ended),
    ];
    let asked = |q: &Queue, led, told: &[&str]| {
        let needs = q.needs(led, &told.iter().copied().collect());
        (needs.tasks.iter().map(|p| p.issue.clone()).collect::<Vec<_>>(), needs.stands)
    };
    assert_eq!(asked(&queue, true, &[]), (vec!["c".to_owned(), "d".to_owned()], false));
    // Ответ уже дан, а очередь его ещё не прочла.
    assert_eq!(asked(&queue, true, &["c"]).0, vec!["d".to_owned()]);
    queue.pause = Some(Pause::User);
    assert!(asked(&queue, true, &[]).1, "на паузе и без начатой сессии вести нечего");
    assert!(asked(&queue, false, &[]).1, "никто не ведёт");
    // Очередь ещё не прочла `retry`, а он снимет паузу.
    queue.pause = Some(Pause::NothingReady);
    assert!(!asked(&queue, true, &["d"]).1);
    assert!(asked(&queue, false, &["d"]).1, "читать поручение некому");
}

#[test]
fn paused_queue_with_a_task_in_hand_does_not_stand_yet() {
    let mut e = engine();
    fill(&mut e, &view(&wide(&[]), t(0), 1));
    e.pause();
    assert!(!e.queue().needs(true, &HashSet::new()).stands);
    assert!(e.queue().needs(false, &HashSet::new()).stands);
}

/// Приёмка в конце эпика открывает закрытую задачу снова: прежние запуски ей не в счёт.
#[test]
fn a_task_opened_again_after_the_end_is_launched_with_a_new_count() {
    let (open, closed) = (pair("open", "closed"), pair("closed", "closed"));
    let mut q = Queue::new(Target::Group("rel".into()), t(0));
    q.launches.insert("a".into(), MAX_LAUNCHES - 1);
    q.fixes.insert("a".into(), MAX_FIXES);
    let mut e = Engine::new(q);
    assert_eq!(step(&mut e, &view(&open, t(0), 1)), launch("a"));
    e.launched("a", "qa".into(), t(1));
    assert_eq!(e.step(&view(&closed, t(3), 1)), Decision::ListSessions);
    e.sessions(busy(&[]), t(100));
    step(&mut e, &view(&closed, t(101), 1));
    assert_eq!(e.queue().done, ["a"]);
    assert_eq!(step(&mut e, &view(&open, t(102), 1)), launch("a"), "{:?}", e.queue());
    assert!(e.queue().fixes.is_empty());
}

#[test]
fn only_files_to_change_keep_tasks_apart() {
    // Общий файл «прочитать» не мешает, общий «менять» — мешает; список может идти вложенными строками.
    let f = looking(
        "Change: `src/a.rs`\n- Read: `src/x.rs`",
        "Change:\n  - `src/b.rs`\n- Read: `src/x.rs`, `src/a.rs`",
        "Менять: `new:src/b.rs`\n- Example: `src/a.rs`",
    );
    let mut e = engine();
    assert_eq!(fill(&mut e, &view(&f, t(1), 3)), ["a", "b"]);
    let held = e.clashes(&view(&f, t(2), 3));
    assert_eq!(held, [("c".to_owned(), Hold::SharedFile("b".into(), "src/b.rs".into()))]);
    // Старый раздел без списков сверяется целиком.
    let f = looking("Change: `src/a.rs`\n- Read: `src/x.rs`", "`src/a.rs`", "`src/x.rs`");
    assert_eq!(fill(&mut engine(), &view(&f, t(1), 3)), ["a", "c"]);
}

#[test]
fn the_order_the_person_chose_is_the_order_of_launches() {
    let mut e = engine();
    e.reorder(vec!["d".into(), "c".into(), "e".into(), "a".into()]);
    let f = wide(&[]);

    // b не переставляли: она остаётся на своей третьей строке (после a идёт e). e названа раньше a, но ждёт
    // её, и очередь не берёт e, пока a не готова.
    assert_eq!(fill(&mut e, &view(&f, t(0), 4)), ["d", "c", "b", "a"]);
}

#[test]
fn a_task_nobody_named_keeps_its_place_and_an_unknown_name_is_ignored() {
    let mut e = engine();
    e.reorder(vec!["нет".into(), "c".into(), "b".into()]);
    let f = wide(&[]);

    assert_eq!(fill(&mut e, &view(&f, t(0), 3)), ["a", "c", "b"]);
}

#[test]
fn the_next_model_is_one_step_above_the_current_and_the_past_raise() {
    use bdvr::rate::next;
    assert_eq!(next("haiku", None), Some(Level::Medium));
    assert_eq!(next("sonnet", Some(Level::Medium)), Some(Level::Hard));
    assert_eq!(next("haiku", Some(Level::Medium)), Some(Level::Hard), "подъём сильнее настройки уровня");
    for (model, raised) in [("opus", None), ("sonnet", Some(Level::Hard)), ("fable", None)] {
        assert_eq!(next(model, raised), None, "{model}");
    }
}

#[test]
fn a_queue_set_for_later_takes_nothing_before_its_time() {
    let mut e = engine();
    e = Engine::new(Queue { begin: Some(t(3600)), ..e.queue().clone() });
    let f = pair("open", "open");
    assert_eq!(e.step(&view(&f, t(10), 1)), Decision::Wait);
    assert_eq!(e.step(&view(&f, t(3599), 1)), Decision::Wait);
    assert!(jobs(&e).is_empty(), "до срока очередь никого не запускает");
    assert_eq!(e.step(&view(&f, t(3600), 1)), launch("a"));
}

/// Вне часов очереди новая задача не берётся, начатая доводится, а сделанная очередь кончается.
#[test]
fn outside_its_hours_a_queue_takes_nothing_new_and_finishes_what_it_began() {
    let day = "2027-01-02T12:00:00Z".parse::<Timestamp>().unwrap();
    let night = "2027-01-02T23:00:00Z".parse::<Timestamp>().unwrap();
    let hours: Week = "23-9".parse().unwrap();
    let f = pair("open", "open");
    let at = |now| View { hours, ..view(&f, now, 1) };

    let mut e = engine();
    assert_eq!(e.step(&at(day)), Decision::Wait);
    assert!(jobs(&e).is_empty() && e.queue().pause.is_none());
    assert_eq!(e.startable(&at(day)), Vec::<String>::new());
    assert_eq!(e.step(&at(night)), launch("a"));

    // Начатую вне часов доводят: сданную работу проверяют, как всегда.
    let mut begun = engine();
    assert_eq!(begun.step(&at(night)), launch("a"));
    begun.launched("a", "q1".into(), night);
    let later = day + SignedDuration::from_hours(24);
    begun.sessions(busy(&["q1"]), later);
    assert_eq!(begun.step(&at(later)), Decision::Wait);
    assert_eq!(jobs(&begun), ["a"], "идущую задачу конец часов не трогает");

    let done = pair("closed", "closed");
    assert_eq!(engine().step(&View { hours, ..view(&done, day, 1) }), Decision::Finished);
}

/// Назначенное начало ждёт и часов очереди: срок снимается, когда она и правда начала.
#[test]
fn a_time_set_outside_the_hours_waits_for_them() {
    let day = "2027-01-02T12:00:00Z".parse::<Timestamp>().unwrap();
    let mut e = engine();
    e = Engine::new(Queue { begin: Some(day), ..e.queue().clone() });
    let f = pair("open", "open");
    let at = |now| View { hours: "23-9".parse().unwrap(), ..view(&f, now, 1) };
    assert_eq!(e.step(&at(day)), Decision::Wait);
    assert_eq!(e.queue().begin, Some(day));
    assert_eq!(e.step(&at("2027-01-02T23:00:00Z".parse().unwrap())), launch("a"));
    assert_eq!(e.queue().begin, None);
}

/// Без розетки новая задача не берётся, начатая идёт; розетку вернули — берётся в той же очереди.
#[test]
fn without_a_socket_a_queue_takes_nothing_new() {
    let f = wide(&[("a", "open"), ("b", "open")]);
    let at = |secs, unplugged| View { unplugged, ..view(&f, t(secs), 2) };
    let mut e = engine();
    assert_eq!(e.step(&at(0, true)), Decision::Wait);
    assert_eq!(e.startable(&at(0, true)), Vec::<String>::new());
    assert!(jobs(&e).is_empty() && e.queue().pause.is_none());
    assert_eq!(e.step(&at(10, false)), launch("a"));
    e.launched("a", "qa".into(), t(10));
    e.sessions(busy(&["qa"]), t(20));
    assert_eq!(e.step(&at(20, true)), Decision::Wait);
    assert_eq!(jobs(&e), ["a"], "начатое доводят");

    let done = pair("closed", "closed");
    assert_eq!(engine().step(&View { unplugged: true, ..view(&done, t(0), 1) }), Decision::Finished);
}

/// Пока человека нет, первыми идут задачи, что до него дойдут сами; остальные — после них, а не никогда.
#[test]
fn while_the_person_is_gone_tasks_without_stops_go_first() {
    let gone = |f: &Forest| engine().step(&View { gone: true, ..view(f, t(0), 1) });
    let f = stepped(&["a", "b"], &["a"]);
    assert_eq!(gone(&f), launch("b"));
    assert_eq!(engine().step(&view(&f, t(0), 1)), plan("a"), "при человеке порядок обычный");
    assert_eq!(gone(&stepped(&["a"], &["a"])), plan("a"), "других нет — идёт и эта");

    // Вид, чью приёмку ведёт человек, остановит её так же.
    let mut ruled = engine();
    let mut rules = Rules::default();
    rules.set(Kind::Bug, Rule { accept: true, ..Rule::default() });
    ruled.call_rules(rules);
    let task = |id: &str, kind: &str, n| {
        json!({"id": id, "title": id, "status": "open", "issue_type": kind, "acceptance_criteria": "готово",
               "labels": ["group:rel"], "created_at": t(n)})
    };
    let f = Forest::new(serde_json::from_value(json!([task("a", "bug", 0), task("b", "task", 1)])).unwrap());
    assert_eq!(ruled.step(&View { gone: true, ..view(&f, t(0), 1) }), launch("b"));
}

/// Группа, где названные задачи идут «По шагам».
fn stepped(ids: &[&str], modes: &[&str]) -> Forest {
    let all: Vec<_> = ids
        .iter()
        .enumerate()
        .map(|(i, id)| {
            let labels = if modes.contains(id) { json!(["group:rel", "mode:steps"]) } else { json!(["group:rel"]) };
            json!({"id": id, "title": id, "status": "open", "acceptance_criteria": "готово", "labels": labels,
                   "created_at": t(i as i64 * 3600)})
        })
        .collect();
    Forest::new(serde_json::from_value(json!(all)).unwrap())
}

fn plan(issue: &str) -> Decision {
    Decision::Plan { issue: issue.into() }
}

fn three() -> Vec<String> {
    ["раз", "два", "три"].map(String::from).to_vec()
}

fn answer(text: &str) -> Words {
    Words::Answer(text.into())
}

#[test]
fn a_task_by_steps_waits_with_its_plan_and_holds_no_place() {
    let mut e = engine();
    let f = stepped(&["a", "b"], &["a"]);
    let v = view(&f, t(0), 1);

    assert_eq!(e.step(&v), plan("a"));
    assert_eq!(why(&e, "a"), Some(&Why::Planning));
    assert_eq!(e.step(&v), launch("b"), "единственное место свободно, пока план составляют");
    e.launched("b", "qb".into(), t(0));
    assert_eq!(e.step(&v), Decision::Wait, "второй раз план не просят");

    e.planned("a", Ok(three()), t(60));
    assert_eq!(why(&e, "a"), Some(&Why::Plan { steps: three(), left: 3 }));
    e.sessions(busy(&["qb"]), t(3600));
    assert_eq!(e.step(&view(&f, t(3600), 5)), Decision::Wait, "без согласия код не начнут и при свободных местах");
    assert_eq!(jobs(&e), ["b"]);
    assert!(!e.queue().launches.contains_key("a") && e.queue().stuck.is_empty());
    e.resume();
    assert!(matches!(why(&e, "a"), Some(Why::Plan { .. })), "«дальше» всей очереди — не согласие с планом");
}

#[test]
fn a_yes_to_the_plan_starts_the_code_and_the_plan_stays_with_the_task() {
    let mut e = engine();
    let f = stepped(&["a"], &["a"]);
    let v = View { ask: true, ..view(&f, t(0), 1) };
    assert_eq!(e.step(&v), plan("a"));
    assert!(!e.retry("a", &HashSet::new()), "соглашаться ещё не с чем");
    e.planned("a", Ok(three()), t(60));

    assert!(e.retry("a", &HashSet::new()));

    let v = View { ask: true, ..view(&f, t(61), 1) };
    assert_eq!(step(&mut e, &v), launch("a"), "второй раз не спрашивают");
    assert_eq!(e.queue().plans["a"].agreed_steps(), Some(&three()[..]));
    e.start_over("a");
    assert!(e.queue().plans.is_empty(), "с нуля — значит и план новый");
}

#[test]
fn a_remark_makes_a_new_plan_and_the_third_is_the_last() {
    let mut e = engine();
    let f = stepped(&["a"], &["a"]);
    e.step(&view(&f, t(0), 1));
    e.planned("a", Ok(three()), t(1));
    for (n, left) in [(1, 2), (2, 1), (3, 0)] {
        assert!(e.answered("a", answer(&format!("не так {n}"))));
        assert_eq!(why(&e, "a"), Some(&Why::Planning));
        assert_eq!(e.queue().plans["a"].steps, three(), "прежний план нужен, чтобы поправить его");
        assert_eq!(e.queue().plans["a"].remarks.len(), n);
        assert_eq!(e.step(&view(&f, t(n as i64 * 10), 1)), plan("a"));
        e.planned("a", Ok(three()), t(n as i64 * 10 + 1));
        assert!(matches!(why(&e, "a"), Some(Why::Plan { left: l, .. }) if *l == left));
    }
    assert!(!e.takes_answer("a") && !e.answered("a", answer("ещё")), "три раза — предел");
    assert!(e.takes_retry("a"), "согласиться всё ещё можно");
}

#[test]
fn a_plan_that_failed_waits_for_the_person_and_retry_asks_again() {
    let mut e = engine();
    let f = stepped(&["a"], &["a"]);
    e.step(&view(&f, t(0), 1));
    e.planned("a", Err("нет связи".into()), t(1));
    assert_eq!(why(&e, "a"), Some(&Why::NoPlan { error: "нет связи".into() }));
    assert_eq!(e.step(&view(&f, t(2), 1)), Decision::Paused, "других задач нет");

    assert!(e.retry("a", &HashSet::new()));

    assert_eq!(step(&mut e, &view(&f, t(3), 1)), plan("a"), "и теперь сначала план, а не код");
}

#[test]
fn plans_are_made_one_at_a_time_after_a_restart_too_and_not_on_a_pause() {
    let mut e = engine();
    let f = stepped(&["a", "b", "c"], &["a", "b"]);
    let v = view(&f, t(0), 2);
    assert_eq!(e.step(&v), plan("a"));
    assert_eq!(e.step(&v), launch("c"), "b ждёт, пока составят план a");
    e.launched("c", "qc".into(), t(0));

    // Программу перезапустили: ответа на прежний вопрос уже не будет.
    let mut e = Engine::new(e.queue().clone());
    e.pause();
    assert_eq!(e.step(&v), Decision::Wait);
    e.resume();
    e.sessions(busy(&["qc"]), t(1));
    assert_eq!(e.step(&view(&f, t(1), 2)), plan("a"));
    e.planned("a", Ok(three()), t(2));
    assert_eq!(e.step(&view(&f, t(2), 2)), plan("b"));
}

#[test]
fn a_task_taken_off_the_mode_goes_as_usual() {
    let mut e = engine();
    e.step(&view(&stepped(&["a"], &["a"]), t(0), 1));
    e.planned("a", Ok(three()), t(1));
    let v = stepped(&["a"], &[]);
    assert_eq!(e.step(&view(&v, t(2), 1)), launch("a"));
    e.planned("b", Ok(three()), t(3));
    assert!(e.queue().parked.is_empty(), "ответ о задаче, что плана не ждёт, ничего не меняет");
}

/// Человек взял задачу, и её копия готова.
fn mine(e: &mut Engine, f: &Forest, issue: &str, session: Option<&str>, at: Timestamp) {
    e.take_over(issue, f, false, at).unwrap();
    let session = session.map(String::from);
    assert_eq!(e.step(&view(f, at, 1)), Decision::Prepare { issue: issue.into(), session: session.clone() });
    e.prepared(issue, session, Ok(()), at);
}

fn check_of(issue: &str) -> Decision {
    Decision::Check { issue: issue.into(), agreed: Vec::new(), hold: false }
}

fn broken() -> Flaw {
    Flaw::Check { code: Some(1), tail: "упал тест".into(), minutes: 20, both: String::new() }
}

#[test]
fn a_task_taken_by_the_person_gets_its_copy_and_neither_a_session_nor_a_place() {
    let mut e = engine();
    let f = wide(&[]);

    mine(&mut e, &f, "a", None, t(0));

    assert_eq!(why(&e, "a"), Some(&Why::Mine { flaw: None }));
    assert_eq!(e.step(&view(&f, t(1), 1)), launch("b"), "единственное место свободно");
    e.launched("b", "qb".into(), t(1));
    e.sessions(busy(&["qb"]), t(3600));
    assert_eq!(e.step(&view(&f, t(3600), 1)), Decision::Wait);
    assert!(!e.queue().launches.contains_key("a") && e.queue().stuck.is_empty());
    assert!(e.queue().needs(true, &HashSet::new()).tasks.is_empty(), "человек занят делом, звать его незачем");
    e.resume();
    assert_eq!(why(&e, "a"), Some(&Why::Mine { flaw: None }), "«дальше» всей очереди задачу не отбирает");
    assert!(!e.retry("a", &HashSet::new()) && !e.takes_answer("a"));
}

#[test]
fn a_task_is_prepared_for_the_person_on_a_pause_and_after_a_restart() {
    let mut e = engine();
    let f = wide(&[]);
    e.pause();
    e.take_over("a", &f, false, t(0)).unwrap();
    assert!(e.queue().moving(), "очередь на паузе ещё не выходит: копию надо подготовить");

    let mut e = Engine::new(e.queue().clone());

    assert_eq!(e.step(&view(&f, t(1), 1)), Decision::Prepare { issue: "a".into(), session: None });
    e.prepared("a", None, Err("нет места".into()), t(2));
    assert_eq!(why(&e, "a"), Some(&Why::Mine { flaw: Some(Flaw::Failed { error: "нет места".into() }) }));
    assert_eq!(e.queue().needs(true, &HashSet::new()).tasks.len(), 1, "о неудаче человеку говорят");
    assert_eq!(e.takes_over("a", &f, false), Ok(()), "подготовить можно ещё раз");
}

#[test]
fn a_task_the_person_cannot_write_is_not_taken() {
    let mut e = engine();
    let f = wide(&[("b", "closed")]);
    assert_eq!(e.takes_over("a", &f, true), Err(NotTaken::Alone));
    assert_eq!(e.takes_over("нет", &f, false), Err(NotTaken::Unknown));
    assert_eq!(e.takes_over("b", &f, false), Err(NotTaken::Held(Hold::Closed)));
    assert_eq!(e.takes_over("e", &f, false), Err(NotTaken::Held(Hold::Waits("a".into()))));

    mine(&mut e, &f, "a", None, t(0));
    assert_eq!(e.takes_over("a", &f, false), Err(NotTaken::Yours));
    assert!(e.recheck("a"));
    assert_eq!(e.step(&view(&f, t(1), 1)), check_of("a"));
    assert_eq!(e.takes_over("a", &f, false), Err(NotTaken::Yours));

    fill(&mut e, &view(&f, t(1), 1));
    let mut e = engine();
    checking(&mut e, &f);
    assert_eq!(e.takes_over("a", &f, false), Err(NotTaken::Checked), "работу агента уже вливают");
}

#[test]
fn work_of_the_person_goes_the_way_of_the_agents_ready_without_a_session() {
    let mut e = engine();
    let f = wide(&[]);
    mine(&mut e, &f, "a", None, t(0));
    e.step(&view(&f, t(1), 1));
    e.launched("b", "qb".into(), t(1));
    e.sessions(busy(&["qb"]), t(2));
    e.pause();

    assert!(e.recheck("a"));

    assert_eq!(e.step(&view(&f, t(2), 1)), check_of("a"), "ни места, ни конца паузы сданное не ждёт");
    assert_eq!(e.step(&view(&f, t(3), 1)), Decision::Wait);
    e.checked("a", Ok(()));
    e.step(&view(&wide(&[("a", "closed")]), t(4), 1));
    assert_eq!(e.queue().done, ["a"]);
    assert!(e.queue().mine.is_empty());
}

#[test]
fn a_flaw_in_the_work_of_the_person_comes_back_to_them_and_never_to_a_session() {
    let mut e = engine();
    let f = wide(&[]);
    fill(&mut e, &view(&f, t(0), 1));
    mine(&mut e, &f, "a", Some("qa"), t(10));
    for n in 0..MAX_FIXES as i64 + 2 {
        let at = t(20 + n * 10);
        assert!(e.recheck("a"), "сдавать можно сколько угодно раз");
        assert_eq!(e.step(&view(&f, at, 1)), check_of("a"));
        e.checked("a", Err(broken()));
        while !matches!(e.step(&view(&f, at, 1)), Decision::Wait | Decision::Launch { .. }) {}
        assert_eq!(why(&e, "a"), Some(&Why::Mine { flaw: Some(broken()) }));
        assert!(e.queue().stuck.is_empty() && e.queue().raised.is_empty());
        assert!(!e.takes_answer("a") && !e.takes_raise("a"));
    }
    assert_eq!(e.queue().needs(true, &HashSet::new()).tasks.len(), 1, "теперь человека зовут");
}

#[test]
fn the_person_agrees_to_what_needs_a_yes_in_their_own_work_too() {
    let mut e = engine();
    let f = wide(&[]);
    mine(&mut e, &f, "a", None, t(0));
    e.recheck("a");
    e.step(&view(&f, t(1), 1));
    let flaw = Flaw::Held { mark: "abc".into(), before: Before::Merge };
    e.checked("a", Err(flaw.clone()));
    e.step(&view(&f, t(2), 1));
    assert_eq!(why(&e, "a"), Some(&Why::Check { flaw, repeated: false }));

    assert!(e.retry("a", &HashSet::new()));

    assert_eq!(
        e.step(&view(&f, t(3), 1)),
        Decision::Check { issue: "a".into(), agreed: vec!["abc".into()], hold: false }
    );
}

#[test]
fn an_agent_goes_on_from_where_the_person_stopped() {
    let mut e = engine();
    let f = wide(&[]);
    fill(&mut e, &view(&f, t(0), 1));
    mine(&mut e, &f, "a", Some("qa"), t(10));
    e.recheck("a");
    e.step(&view(&f, t(11), 1));
    assert!(!e.give("a"), "пока работу проверяют, писать в копии некому");
    e.checked("a", Err(broken()));
    e.pause();
    e.step(&view(&f, t(12), 1));
    e.resume();

    assert!(e.give("a"));

    e.sessions(state("qa", State::Done), t(13));
    assert_eq!(e.step(&view(&f, t(13), 1)), wake("a", Words::Given(Some(broken()))));
    assert!(e.queue().mine.is_empty() && !e.give("a"));

    // Сессии не было — новая начнёт в той же копии.
    let mut e = engine();
    mine(&mut e, &f, "a", None, t(0));
    assert!(e.give("a"));
    assert_eq!(step(&mut e, &view(&f, t(1), 1)), launch("a"));
}

#[test]
fn a_working_session_is_stopped_before_the_person_writes() {
    let mut e = engine();
    let f = wide(&[]);
    fill(&mut e, &view(&f, t(0), 1));
    e.sessions(busy(&["qa"]), t(60));

    e.take_over("a", &f, false, t(60)).unwrap();

    assert!(jobs(&e).is_empty());
    assert_eq!(e.step(&view(&f, t(60), 1)), Decision::Prepare { issue: "a".into(), session: Some("qa".into()) });
    // Не остановилась: двое в одной копии мешали бы друг другу.
    e.kept("a", "qa".into(), t(61));
    assert_eq!(jobs(&e), ["a"]);
    assert!(e.queue().mine.is_empty() && e.queue().parked.is_empty());
}

#[test]
fn what_the_person_saves_is_checked_once_when_it_settles() {
    let mut e = engine();
    let f = wide(&[]);
    mine(&mut e, &f, "a", None, t(0));
    e.pause();
    // Отпечатки 1 и 4 — всё закоммичено.
    let saved = |mark: u64, since: i64, now: i64| View {
        saved: HashMap::from([("a".into(), Saved { mark, clean: [1, 4].contains(&mark), since: t(since) })]),
        ..view(&f, t(now), 1)
    };
    let settled = SAVED.as_secs();
    let tried = Decision::Try { issue: "a".into() };
    assert_eq!(e.step(&saved(1, 1, 100)), Decision::Wait, "человек ещё ничего не сохранил");
    assert_eq!(e.step(&saved(2, 101, 101)), Decision::Wait, "файлы ещё пишутся");
    assert_eq!(e.step(&saved(2, 101, 101 + settled)), tried);
    assert_eq!(e.step(&saved(3, 105, 200)), Decision::Wait, "две проверки сразу не идут");
    e.tried("a", Some((Some(false), "упал тест".into())), t(201));
    assert_eq!(e.queue().trials["a"].passed, Some(false));
    assert_eq!(why(&e, "a"), Some(&Why::Mine { flaw: None }), "проверка на ходу человека не зовёт");
    assert_eq!(e.step(&saved(3, 105, 210)), Decision::Wait, "не чаще раза в 10 секунд");
    assert_eq!(e.step(&saved(3, 105, 211)), tried, "сохранённое за это время тоже проверят");
    e.tried("a", None, t(212));
    assert_eq!(e.step(&saved(3, 105, 213)), tried, "оборванную повторят");
    e.tried("a", Some((Some(true), String::new())), t(214));
    assert_eq!(e.step(&saved(3, 105, 215)), Decision::Wait);

    // Сданное проверяют целиком, а коммит очереди — не новое сохранение.
    e.recheck("a");
    assert_eq!(e.step(&saved(4, 300, 310)), check_of("a"));
    e.checked("a", Err(broken()));
    e.step(&saved(4, 300, 320));
    assert_eq!(e.step(&saved(4, 300, 330)), Decision::Wait);
    e.recheck("a");
    assert_eq!(e.step(&saved(4, 300, 331)), check_of("a"));
    e.checked("a", Err(broken()));
    e.step(&saved(5, 332, 340));
    assert_eq!(e.step(&saved(5, 332, 341)), tried, "сохранённое, пока проверяли сданное, — новое");
}

#[test]
fn a_rule_of_the_kind_asks_for_a_plan_first_only_from_tasks_of_that_kind() {
    let f = Forest::new(
        serde_json::from_value(json!([
            {"id": "a", "title": "a", "status": "open", "acceptance_criteria": "готово", "labels": ["group:rel", "complexity:hard"], "created_at": t(0)},
            {"id": "b", "title": "b", "status": "open", "acceptance_criteria": "готово", "labels": ["group:rel", "complexity:simple"], "created_at": t(1)},
        ]))
        .unwrap(),
    );
    let mut rules = bdvr::kinds::Rules::default();
    rules.set(bdvr::kinds::Kind::Hard, bdvr::kinds::Rule { code: true, ..Default::default() });
    let mut e = engine();
    e.call_rules(rules);

    assert_eq!(e.step(&view(&f, t(0), 2)), plan("a"));
    assert_eq!(e.step(&view(&f, t(0), 2)), launch("b"));
}

#[test]
fn when_the_person_is_always_called_a_task_without_its_own_mode_shows_a_plan_first() {
    let f = Forest::new(
        serde_json::from_value(json!([
            {"id": "a", "title": "a", "status": "open", "acceptance_criteria": "готово", "labels": ["group:rel"], "created_at": t(0)},
            {"id": "b", "title": "b", "status": "open", "acceptance_criteria": "готово", "labels": ["group:rel", "mode:auto"], "created_at": t(1)},
        ]))
        .unwrap(),
    );
    let mut e = engine();
    e.call_always(true);

    assert_eq!(e.step(&view(&f, t(0), 2)), plan("a"));
    assert_eq!(e.step(&view(&f, t(0), 2)), launch("b"), "«сама» выбрана самой задаче");
    e.launched("b", "qb".into(), t(0));

    e.call_always(false);
    assert_eq!(e.step(&view(&f, t(60), 2)), launch("a"), "уровень сняли — ждать согласия незачем");
}

#[test]
fn a_task_that_already_has_code_is_not_asked_for_a_plan_when_the_level_rises() {
    let f = stepped(&["a"], &[]);
    let mut e = engine();
    assert_eq!(fill(&mut e, &view(&f, t(0), 1)), ["a"]);

    e.call_always(true);
    e.sessions(state("qa", State::Done), t(60));
    let again = e.step(&view(&f, t(120), 1));
    assert_ne!(again, plan("a"));
    assert!(e.queue().plans.is_empty() && why(&e, "a") != Some(&Why::Planning));
}

#[test]
fn a_task_marked_as_the_persons_own_is_handed_to_them_when_the_queue_reaches_it() {
    let f = Forest::new(
        serde_json::from_value(json!([
            {"id": "a", "title": "a", "status": "open", "acceptance_criteria": "готово", "labels": ["group:rel", "mode:mine"], "created_at": t(0)},
        ]))
        .unwrap(),
    );
    let mut e = engine();
    e.call_always(true);

    assert_eq!(e.step(&view(&f, t(0), 1)), Decision::Prepare { issue: "a".into(), session: None });
    assert!(e.queue().mine.contains("a") && e.queue().plans.is_empty(), "план человеку не нужен");
}

/// «Ночью решать самой»: без человека план по правилу вида не спрашивают, а у базы данных спрашивают.
#[test]
fn deciding_alone_skips_the_rule_stops_only_while_the_person_is_away_and_never_for_the_database() {
    let task = |file: &str| {
        let t = json!({"id": "a", "title": "a", "status": "open", "labels": ["group:rel"], "created_at": t(0),
            "description": format!("- [ ] готово\n## Where to look\n- Change: `{file}`\n")});
        Forest::new(serde_json::from_value(json!([t])).unwrap())
    };
    let first = |file: &str, absent| {
        let mut e = engine();
        let mut rules = Rules::default();
        rules.set(Kind::Medium, Rule { code: true, ..Rule::default() });
        e.call_rules(rules);
        e.begin(None, true);
        let f = task(file);
        e.step(&View { absent, ..view(&f, t(0), 1) })
    };

    assert_eq!(first("src/pay.rs", true), launch("a"));
    assert_eq!(first("src/pay.rs", false), plan("a"), "при человеке остановка стоит");
    assert_eq!(first("db/migrations/1.sql", true), plan("a"));
}
