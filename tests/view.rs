//! Снимок очереди для окна: что в нём есть и что он повторяет за `bdvr list`.

use bdvr::board::{Board, Delay, Event, Reason};
use bdvr::claude::Agent;
use bdvr::engine::{Job, Parked, Queue, Why, Words};
use bdvr::forest::{Forest, Target};
use bdvr::list::{self, Known};
use bdvr::pace::{Limits, Span, Window};
use bdvr::screen::Shot;
use bdvr::spans::{Mark, Phase};
use bdvr::view::View;
use bdvr::watch::{self, BoardWatch};
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};

fn t(mins: i64) -> Timestamp {
    "2026-12-20T09:00:00Z".parse::<Timestamp>().unwrap() + SignedDuration::from_mins(mins)
}

fn after(mins: i64, secs: i64) -> Timestamp {
    t(mins) + SignedDuration::from_secs(secs)
}

fn forest(titles: &[(&str, &str, &str)]) -> Forest {
    let all: Vec<Value> = titles
        .iter()
        .map(|(id, status, title)| json!({"id": id, "title": title, "status": status, "created_at": t(0)}))
        .collect();
    Forest::new(serde_json::from_value(json!(all)).unwrap())
}

/// a делает агент, b спрашивает, c отложена лимитом, d убрана, g сделана.
fn shot() -> Shot {
    let mut q = Queue::new(Target::Project, t(0));
    q.jobs.push(Job { issue: "a".into(), session: Some("sa".into()), since: t(1), stopped: false, words: Words::GoOn });
    let why = Why::Question { text: "Синий или зелёный?".into() };
    q.parked.push(Parked { issue: "b".into(), session: Some("sb".into()), since: t(16), why, words: Words::GoOn });
    q.dropped.insert("d".into());
    Shot {
        project: "shop".into(),
        running: true,
        forest: Some(forest(&[
            ("a", "in_progress", "Первая"),
            ("b", "in_progress", "Вторая"),
            ("c", "open", "Третья"),
            ("d", "open", "Убранная"),
            ("g", "closed", "Сделанная"),
        ])),
        agents: vec![Agent { id: "sa".into(), state: "working".into(), ..Agent::default() }],
        delays: vec![Delay {
            tasks: vec!["c".into()],
            why: Reason::Spent {
                window: Window { span: Span::Session, model: None, used: 100.0, resets: t(90) },
                until: t(90),
            },
        }],
        marks: [("a".into(), vec![Mark { at: t(10), phase: Phase::Checks }])].into(),
        sleeps: vec![(t(20), t(25))],
        events: (0..25).map(|i| Event { at: t(i), issue: Some("a".into()), text: format!("событие {i}") }).collect(),
        limits: Some((
            t(29),
            Limits(vec![
                Window { span: Span::Week, model: Some("fable".into()), used: 90.0, resets: t(6000) },
                Window { span: Span::Week, model: None, used: 30.4, resets: t(6000) },
                Window { span: Span::Session, model: None, used: 41.6, resets: t(200) },
            ]),
        )),
        queue: Some(q),
        ..Shot::default()
    }
}

#[test]
fn a_view_is_json_with_the_queue_its_tasks_limits_and_last_events() {
    let said = serde_json::to_value(View::of(&shot(), t(30))).unwrap();

    assert_eq!(said["project"], "shop");
    assert_eq!(said["running"], true);
    let now: Vec<_> = said["now"].as_array().unwrap().iter().map(|n| (n["id"].clone(), n["mark"].clone())).collect();
    assert_eq!(now, [(json!("a"), json!("works")), (json!("b"), json!("yours"))]);
    // b ждёт с 16-й минуты, a проверяют с 10-й; пять минут из них компьютер спал.
    assert_eq!(said["now"][0]["minutes"], 15);
    assert_eq!(said["now"][1]["minutes"], 9);
    assert_eq!(said["now"][0]["title"], "Первая");
    assert_eq!(said["five_hours"], json!({"used": 42, "resets": t(200)}));
    assert_eq!(said["week"], json!({"used": 30, "resets": t(6000)}));
    let events = said["events"].as_array().unwrap();
    assert_eq!(events.len(), 20);
    assert_eq!(events[0], json!({"at": t(5), "issue": "a", "text": "событие 5"}));
    assert_eq!(events[19]["text"], "событие 24");
}

#[test]
fn marks_words_and_order_are_those_of_the_list() {
    let shot = shot();
    let known = Known {
        queue: shot.queue.as_ref(),
        agents: &shot.agents,
        journals: &shot.journals,
        delays: &shot.delays,
        sleeps: &shot.sleeps,
        now: t(30),
    };
    let listed = list::flat(shot.forest.as_ref().unwrap(), &known);
    let listed: Vec<_> = listed.iter().map(|l| (l.id.clone(), l.mark, l.words.clone())).collect();

    let view = View::of(&shot, t(30));
    let rows: Vec<_> = view.tasks.iter().map(|r| (r.id.clone(), r.mark, r.words.clone())).collect();

    assert_eq!(rows, listed);
    assert_eq!(rows.len(), 4);
}

#[test]
fn without_a_queue_the_tasks_are_listed() {
    let view = View::of(&Shot { queue: None, running: false, ..shot() }, t(30));

    assert!(!view.running);
    assert!(view.now.is_empty());
    assert_eq!(view.tasks.len(), 4);
}

#[test]
fn unread_tasks_are_said_in_words_and_the_rest_stays() {
    let mut broken = shot();
    broken.forest = None;
    broken.troubles.insert(watch::TASKS, "задачи: bd не отвечает".into());

    let view = View::of(&broken, t(30));

    assert_eq!(view.troubles, ["задачи: bd не отвечает"]);
    assert!(view.tasks.is_empty());
    assert!(view.running);
    assert_eq!((view.events.len(), view.week.map(|w| w.used)), (20, Some(30)));
}

#[test]
fn a_view_changes_with_time_once_a_minute_at_most() {
    let mut shot = shot();
    shot.marks.insert("a".into(), vec![Mark { at: after(10, 30), phase: Phase::Checks }]);

    assert_eq!(View::of(&shot, after(30, 1)), View::of(&shot, after(30, 59)));
    assert_ne!(View::of(&shot, after(30, 59)), View::of(&shot, after(31, 0)));
}

#[test]
fn time_stands_for_a_queue_that_nobody_leads() {
    let left = Shot { running: false, seen: Some(t(19)), ..shot() };

    assert_eq!(View::of(&left, t(30)).now, View::of(&left, t(300)).now);
    assert_eq!(View::of(&left, t(300)).now.iter().map(|n| n.minutes).collect::<Vec<_>>(), [9, 3]);
}

#[test]
fn control_characters_do_not_reach_the_view() {
    let mut dirty = shot();
    dirty.project = "sh\x1bop".into();
    dirty.forest = Some(forest(&[("c", "open", "Красная\x1b[31m\tстрока\nдальше\u{9b}")]));
    dirty.events = vec![Event { at: t(1), issue: None, text: "звонок\x07\r\nподробности".into() }];
    dirty.troubles.insert(watch::TASKS, "задачи:\x1b]0;x\x07\nнет".into());

    let view = View::of(&dirty, t(30));

    assert_eq!(view.project, "shop");
    assert_eq!(view.tasks[0].title, "Красная[31m строка дальше");
    assert_eq!(view.events[0].text, "звонок");
    assert_eq!(view.troubles, ["задачи:]0;x нет"]);
}

#[test]
fn a_board_read_by_the_library_becomes_a_view() {
    let dir = tempfile::tempdir().unwrap();
    let (home, project, root) = (dir.path().join("home"), dir.path().join("shop"), dir.path().join("boards"));
    std::fs::create_dir_all(&project).unwrap();
    let board = Board::open(&root, &project).unwrap();
    board.save(&Queue::new(Target::Project, t(0))).unwrap();
    board.tell(t(1), None, "очередь начата").unwrap();

    let shot = watch::shot(&project);
    BoardWatch::new(&home, &project, &root).unwrap().step(&shot);
    let view = View::of(&watch::see(&shot), t(30));

    assert_eq!((view.project.as_str(), view.running), ("shop", false));
    assert_eq!(view.events.iter().map(|e| e.text.as_str()).collect::<Vec<_>>(), ["очередь начата"]);
    assert!(view.troubles.is_empty(), "{:?}", view.troubles);
}

#[test]
fn the_view_says_how_much_of_the_queue_is_done_and_who_works() {
    let view = View::of(&shot(), t(30));

    let progress = view.progress.unwrap();
    // Из пяти задач одна убрана из очереди: сделана g, спрашивает b, идёт a, впереди c.
    assert_eq!(progress.title, None);
    assert_eq!(progress.parts, [1, 0, 1, 1, 1]);
    // a проверяют, а b ждёт человека: агент не занят проверками.
    assert_eq!(view.now.iter().map(|n| n.program).collect::<Vec<_>>(), [true, false]);
    assert!(!view.reading);
}

#[test]
fn a_queue_over_an_epic_is_named_by_it() {
    let mut epic = shot();
    let all = json!([
        {"id": "e", "title": "Оплата\nкартой", "status": "open", "issue_type": "epic", "created_at": t(0)},
        {"id": "e.1", "title": "Банк", "status": "closed", "created_at": t(0), "parent": "e"},
        {"id": "e.2", "title": "Форма", "status": "open", "created_at": t(0), "parent": "e"},
    ]);
    epic.forest = Some(Forest::new(serde_json::from_value(all).unwrap()));
    epic.queue = Some(Queue::new(Target::Epic("e".into()), t(0)));

    let progress = View::of(&epic, t(30)).progress.unwrap();

    assert_eq!(progress.title.as_deref(), Some("Оплата картой"));
    assert_eq!(progress.parts, [1, 0, 0, 0, 1]);
}

#[test]
fn without_a_queue_or_tasks_there_is_nothing_to_count() {
    assert_eq!(View::of(&Shot { queue: None, ..shot() }, t(30)).progress, None);

    let unread = View::of(&Shot { forest: None, ..shot() }, t(30));
    assert_eq!(unread.progress, None);
    assert!(unread.reading);
}
