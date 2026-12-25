//! Снимок очереди для окна: что в нём есть и что он повторяет за `bdvr list`.

use bdvr::board::{Board, Delay, Demand, Event, Reason, Run, Total};
use bdvr::claude::Agent;
use bdvr::engine::{Job, Parked, Queue, Why, Words};
use bdvr::forest::{Forest, Target};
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

fn run(issue: &str, started: Timestamp) -> Run {
    Run { session: format!("s{issue}"), issue: issue.into(), started, ended: None, total: Total::default() }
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

fn rows(view: &View) -> Vec<&bdvr::view::Row> {
    view.sections.iter().flat_map(|s| &s.rows).collect()
}

#[test]
fn tasks_stand_in_the_sections_of_the_list_with_its_words() {
    let view = View::of(&shot(), t(30));

    let said: Vec<_> = view
        .sections
        .iter()
        .map(|s| (s.name, s.count, s.rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>()))
        .collect();
    assert_eq!(
        said,
        [
            ("Нужно от вас", 1, vec!["b"]),
            ("Идёт", 1, vec!["a"]),
            ("Можно начать", 1, vec!["c"]),
            ("Отложены", 1, vec!["d"])
        ]
    );
    // Название раздела уже всё сказало об убранной, а о лимите — нет.
    assert!(rows(&view)[2].words.contains("лимит"), "{}", rows(&view)[2].words);
}

#[test]
fn a_held_task_stands_under_its_holder_and_the_row_has_number_title_and_complexity() {
    let mut held = shot();
    let all = json!([
        {"id": "shop-1", "title": "1. Банк", "status": "open", "created_at": t(0), "labels": ["complexity:hard"]},
        {"id": "shop-2", "title": "Форма", "status": "open", "created_at": t(0),
         "dependencies": [{"issue_id": "shop-2", "depends_on_id": "shop-1", "type": "blocks"}]},
    ]);
    held.forest = Some(Forest::new(serde_json::from_value(all).unwrap()));
    held.queue = None;

    let view = View::of(&held, t(30));

    assert_eq!(view.sections.len(), 1);
    assert_eq!(view.sections[0].count, 1);
    let said = serde_json::to_value(&view.sections[0].rows).unwrap();
    assert_eq!(
        (&said[0]["number"], &said[0]["title"], &said[0]["complexity"]),
        (&json!("1"), &json!("Банк"), &json!("hard"))
    );
    assert_eq!((&said[1]["number"], &said[1]["depth"], &said[1]["complexity"]), (&json!("2"), &json!(1), &json!(null)));
    assert!(view.queue.is_empty());
}

#[test]
fn the_queue_lists_its_tasks_in_order_with_their_steps() {
    let mut epic = shot();
    let waits = |id: &str, on: &str| json!([{"issue_id": id, "depends_on_id": on, "type": "blocks"}]);
    let all = json!([
        {"id": "s-e", "title": "Оплата", "status": "open", "issue_type": "epic", "created_at": t(0)},
        {"id": "s-e.1", "title": "Банк", "status": "closed", "created_at": t(0), "parent": "s-e"},
        {"id": "s-e.2", "title": "Форма", "status": "in_progress", "created_at": t(0), "parent": "s-e"},
        {"id": "s-e.3", "title": "Чек", "status": "open", "created_at": t(0), "parent": "s-e",
         "dependencies": waits("s-e.3", "s-e.2")},
        {"id": "s-9", "title": "Чужая", "status": "open", "created_at": t(0)},
    ]);
    epic.forest = Some(Forest::new(serde_json::from_value(all).unwrap()));
    let mut q = Queue::new(Target::Epic("s-e".into()), t(0));
    q.jobs.push(Job {
        issue: "s-e.2".into(),
        session: Some("sa".into()),
        since: t(1),
        stopped: false,
        words: Words::GoOn,
    });
    epic.queue = Some(q);
    epic.marks = [("s-e.2".into(), vec![Mark { at: t(10), phase: Phase::Accept }])].into();

    let view = View::of(&epic, t(30));

    let said: Vec<_> = view.queue.iter().map(|r| (r.number.as_str(), r.step, r.words.as_str())).collect();
    assert_eq!(said[0], ("e.1", Some(4), "сделана"));
    assert_eq!((said[1].0, said[1].1), ("e.2", Some(2)));
    assert_eq!(said[2], ("e.3", None, "ждёт e.2"));
    assert_eq!(said.len(), 3);
}

#[test]
fn a_queue_over_the_project_leaves_out_what_was_closed_before_it_and_the_dropped() {
    let view = View::of(&shot(), t(30));

    let said: Vec<_> = view.queue.iter().map(|r| (r.id.as_str(), r.step, r.program)).collect();
    assert_eq!(said, [("a", Some(1), true), ("b", Some(0), false), ("c", None, false)]);
}

#[test]
fn without_a_queue_the_tasks_are_listed() {
    let view = View::of(&Shot { queue: None, running: false, ..shot() }, t(30));

    assert!(!view.running);
    assert!(view.now.is_empty());
    assert!(view.queue.is_empty());
    assert_eq!(rows(&view).len(), 4);
}

#[test]
fn unread_tasks_are_said_in_words_and_the_rest_stays() {
    let mut broken = shot();
    broken.forest = None;
    broken.troubles.insert(watch::TASKS, "задачи: bd не отвечает".into());

    let view = View::of(&broken, t(30));

    assert_eq!(view.troubles, ["задачи: bd не отвечает"]);
    assert!(view.sections.is_empty() && view.queue.is_empty());
    assert!(view.running);
    // Пустота здесь — не «очереди нет» и не «задач нет»: задачи ещё не читались.
    assert!(view.reading);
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
fn the_card_changes_with_time_once_a_minute_at_most() {
    let mut shot = shot();
    shot.runs = vec![run("a", after(0, 30))];
    let card = |now| View::of(&shot, now).about(&shot, "a", &[], now);

    assert_eq!(card(after(7, 1)), card(after(7, 59)));
    assert_ne!(card(after(7, 59)), card(after(8, 0)));
}

#[test]
fn an_unled_queue_stops_the_work_but_not_the_wait_for_a_person() {
    let mut left = Shot { running: false, seen: Some(t(19)), ..shot() };
    left.runs = vec![run("a", t(1)), run("b", t(1))];
    left.marks.insert("b".into(), vec![Mark { at: t(16), phase: Phase::Human }]);
    let minutes = |shot: &Shot, now| View::of(shot, now).now.iter().map(|n| n.minutes).collect::<Vec<_>>();
    let card = |id, now| View::of(&left, now).about(&left, id, &[], now).card.unwrap();

    // a проверяли до 19-й минуты, когда очередь видели в последний раз; b всё ещё ждёт ответа.
    assert_eq!(minutes(&left, t(30)), [9, 9]);
    assert_eq!(minutes(&left, t(300)), [9, 279]);
    assert_eq!((card("b", t(300)).minutes_here, card("b", t(300)).minutes), (Some(279), Some(294)));
    assert_eq!((card("a", t(300)).minutes_here, card("a", t(300)).minutes), (Some(9), card("a", t(30)).minutes));
    // Доска без отметок: кого ждут, видно по причине, по которой задача отложена.
    left.marks.remove("b");
    assert_eq!(minutes(&left, t(300)), [9, 279]);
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
    assert_eq!(view.sections[0].rows[0].title, "Красная[31m строка дальше");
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

#[test]
fn the_card_of_a_waiting_task_has_its_question_and_only_its_events() {
    let mut asked = shot();
    asked.events.push(Event {
        at: t(26), issue: Some("b".into()), text: "спрашивает: Синий или зелёный?".into()
    });

    let card = View::of(&asked, t(30)).about(&asked, "b", &[], t(30)).card.unwrap();

    assert_eq!((card.number.as_str(), card.title.as_str(), card.step), ("b", "Вторая", Some(0)));
    assert_eq!(card.minutes_here, Some(9));
    let ask = card.ask.unwrap();
    // По нему страница отличает тот же вопрос, заданный заново.
    assert_eq!(ask.since, Some(t(16)));
    assert_eq!((ask.title.as_str(), ask.answers, card.sent), ("Синий или зелёный?", true, false));
    assert_eq!(card.events.iter().map(|e| e.text.as_str()).collect::<Vec<_>>(), ["спрашивает"]);
}

#[test]
fn the_card_says_an_answer_waits_on_the_board_and_a_working_task_asks_nothing() {
    let answer = [Demand::Answer { issue: "b".into(), text: "синий".into() }];
    let view = View::of(&shot(), t(30));

    assert!(view.clone().about(&shot(), "b", &answer, t(30)).card.unwrap().sent);
    let working = view.clone().about(&shot(), "a", &answer, t(30)).card.unwrap();
    assert_eq!((working.ask, working.sent, working.session.as_deref()), (None, false, Some("sa")));
    assert_eq!(working.events.len(), 8);
    assert_eq!(working.events[0].text, "событие 24");
    assert_eq!(view.about(&shot(), "нет такой", &[], t(30)).card, None);
}

#[test]
fn a_queue_nobody_leads_names_the_command_to_go_on() {
    let project = std::path::Path::new("/work/shop");
    let view = View::of(&shot(), t(30)).at(project);
    assert_eq!(view.resume, None);

    let stopped = View::of(&Shot { running: false, ..shot() }, t(30)).at(project);
    assert_eq!(stopped.resume.as_deref(), Some("bdvr -C '/work/shop' resume"));
    assert_eq!(View::of(&Shot { queue: None, ..shot() }, t(30)).at(project).resume, None);
}
