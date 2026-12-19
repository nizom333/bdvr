//! Движок очереди. Сценарии перенесены из bdv (internal/queue), где они выросли из
//! настоящих сбоев.

use std::collections::{HashMap, HashSet};

use bdvr::engine::{
    CLOSED_HOLD, Decision, Engine, LAUNCH_GRACE, MAX_LAUNCHES, MAX_NUDGES, Pause, QUIET, Queue, Session, State, View,
};
use bdvr::forest::{Forest, Target};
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
            json!({"id": id, "title": id, "status": status.get(id).unwrap_or(&"open"), "labels": ["group:rel"],
                   "created_at": t(i as i64 * 3600), "dependencies": deps})
        })
        .collect();
    Forest::new(serde_json::from_value(json!(all)).unwrap())
}

/// a, затем b, который ждёт a.
fn pair(a: &str, b: &str) -> Forest {
    Forest::new(
        serde_json::from_value(json!([
            {"id": "a", "status": a, "labels": ["group:rel"], "created_at": t(0)},
            {"id": "b", "status": b, "labels": ["group:rel"], "created_at": t(1),
             "dependencies": [{"issue_id": "b", "depends_on_id": "a", "type": "blocks"}]},
        ]))
        .unwrap(),
    )
}

fn view(f: &Forest, now: Timestamp, parallel: usize) -> View<'_> {
    View {
        forest: f,
        listed: now,
        now,
        parallel,
        ask: false,
        hold: false,
        busy: HashMap::new(),
        idle: HashSet::new(),
        alone: false,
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
            {"id": "b", "status": "open", "labels": ["group:rel"]},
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
    let f =
        Forest::new(serde_json::from_value(json!([{"id": "b", "status": "open", "labels": ["group:rel"]}])).unwrap());
    assert_eq!(e.step(&view(&f, t(60), 1)), launch("b"));
    assert!(e.queue().done.is_empty());
}

#[test]
fn ended_session_of_an_open_task_calls_the_user() {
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
    let wake = Decision::Wake { issue: "a".into(), session: "qa".into() };
    let mut now = gone;
    for _ in 0..MAX_NUDGES {
        now += SignedDuration::from_secs(1);
        e.sessions(busy(&[]), now);
        assert_eq!(e.step(&view(&f, now, 1)), wake);
        e.launched("a", "qa".into(), now);
        now += LAUNCH_GRACE;
    }
    e.sessions(busy(&[]), now);
    assert_eq!(e.step(&view(&f, now, 1)), Decision::Paused);
    assert_eq!(pause(&e), Some(&Pause::SessionEnded { issue: "a".into() }));
    e.resume();
    e.sessions(busy(&[]), now);
    assert_eq!(e.step(&view(&f, now, 1)), wake, "человек разрешил ещё");
}

#[test]
fn finished_turn_is_continued_after_a_quiet_minute() {
    let mut e = engine();
    let f = pair("in_progress", "open");
    fill(&mut e, &view(&pair("open", "open"), t(0), 1));
    let done = || Some(vec![Session { id: "qa".into(), state: State::Done }]);
    e.sessions(done(), t(60));
    assert_eq!(e.step(&view(&f, t(60), 1)), Decision::Wait, "с ней мог говорить человек");
    let later = t(60) + QUIET;
    e.sessions(done(), later);
    assert_eq!(e.step(&view(&f, later, 1)), Decision::Wake { issue: "a".into(), session: "qa".into() });
}

#[test]
fn question_to_the_user_is_not_an_end() {
    let mut e = engine();
    let f = pair("in_progress", "open");
    fill(&mut e, &view(&pair("open", "open"), t(0), 1));
    for now in [t(60), t(7200)] {
        e.sessions(Some(vec![Session { id: "qa".into(), state: State::Waiting }]), now);
        assert_eq!(e.step(&view(&f, now, 1)), Decision::Wait);
    }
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
    assert_eq!(e.step(&view(&f, t(60), 1)), Decision::ListSessions, "её могли уже продолжить в терминале");
    e.sessions(busy(&[]), t(61));
    assert_eq!(e.step(&view(&f, t(61), 1)), Decision::Wake { issue: "a".into(), session: "qa".into() });
    e.launched("a", "qa".into(), t(62));
    e.sessions(busy(&[]), t(63));
    assert_eq!(e.step(&view(&f, t(63), 1)), Decision::Wait, "список ещё без неё");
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
    assert!(matches!(e.step(&view(&f, t(61), 1)), Decision::Wake { .. }));
    e.launch_failed("a", "журнала нет".into());
    assert_eq!(pause(&e), Some(&Pause::LaunchFailed { issue: "a".into(), error: "журнала нет".into() }));
    e.resume();
    assert_eq!(e.step(&view(&f, t(62), 1)), launch("a"));
}

#[test]
fn task_is_not_launched_forever() {
    let mut e = engine();
    let f = pair("open", "open");
    for _ in 0..MAX_LAUNCHES {
        assert_eq!(e.step(&view(&f, t(0), 1)), launch("a"));
        e.launch_failed("a", "нет claude".into());
        e.resume();
    }
    assert_eq!(e.step(&view(&f, t(0), 1)), Decision::Paused);
    assert_eq!(pause(&e), Some(&Pause::TooManyLaunches { issue: "a".into() }));
    e.resume();
    assert_eq!(e.step(&view(&f, t(0), 1)), launch("a"), "человек разрешил ещё");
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
            {"id": "a", "status": "open", "labels": ["group:rel"]},
            {"id": "a.1", "status": "open", "labels": ["group:rel"], "parent": "a"},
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
            {"id": "a", "status": "open", "labels": ["group:rel", "ready-for-human"], "created_at": t(0)},
            {"id": "b", "status": "open", "labels": ["group:rel"], "created_at": t(1)},
        ]))
        .unwrap(),
    );
    let mut e = engine();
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
    let f = pair("open", "open");
    let mut e = engine();
    let v = View { busy: HashMap::from([("a".into(), "x1".into())]), ..view(&f, t(0), 1) };
    assert_eq!(e.step(&v), Decision::Paused);
    assert_eq!(pause(&e), Some(&Pause::Busy { issue: "a".into(), by: "x1".into() }));

    let mut e = engine();
    let v = View { idle: HashSet::from(["a".into()]), ..view(&f, t(0), 1) };
    assert_eq!(e.step(&v), Decision::Paused);
    assert_eq!(pause(&e), Some(&Pause::HasSession { issue: "a".into() }));
    e.resume();
    assert_eq!(e.step(&v), launch("a"), "человек разрешил новую");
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
