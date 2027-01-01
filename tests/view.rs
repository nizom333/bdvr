//! Снимок очереди для окна: что в нём есть и что он повторяет за `bdvr list`.

use bdvr::board::{Board, Delay, Demand, Event, Reason, Run, Total};
use bdvr::claude::Agent;
use bdvr::digest::{Landing, Rule};
use bdvr::engine::{Job, Parked, Pause, Queue, Trial, Why, Words};
use bdvr::finish::Flaw;
use bdvr::flow::Flow;
use bdvr::forecast::Stop;
use bdvr::forecast::{Ahead, Took, What};
use bdvr::forest::{Forest, Target};
use bdvr::how::{self, How};
use bdvr::kinds::Before;
use bdvr::model::Issue;
use bdvr::pace::{Limits, Span, Window};
use bdvr::screen::Shot;
use bdvr::spans;
use bdvr::spans::{Mark, Phase, Stage};
use bdvr::view::{
    self, AskKind, By, Clock, Step, StepName, Unreleased, Version, View, Who, released_at, released_version, soon,
};
use bdvr::watch::{self, BoardWatch};
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};

fn t(mins: i64) -> Timestamp {
    "2026-12-20T09:00:00Z".parse::<Timestamp>().unwrap() + SignedDuration::from_mins(mins)
}

fn run(issue: &str, started: Timestamp) -> Run {
    Run { session: format!("s{issue}"), issue: issue.into(), started, ended: None, total: Total::default() }
}

fn forest(titles: &[(&str, &str, &str)]) -> Forest {
    let all: Vec<Value> = titles
        .iter()
        .map(|(id, status, title)| json!({"id": id, "title": title, "status": status, "created_at": t(0)}))
        .collect();
    Forest::new(serde_json::from_value(json!(all)).unwrap())
}

#[test]
fn a_group_not_yet_started_is_shown_as_it_will_run_and_the_board_stays_as_it_was() {
    let task = |id: &str, criteria: &str| {
        json!({"id": id, "title": id, "status": "open", "created_at": t(0), "labels": ["group:rel"],
            "acceptance_criteria": criteria})
    };
    let all = json!([task("a", "готово"), task("b", "готово"), task("c", "")]);
    let mut shot = Shot { forest: Some(Forest::new(serde_json::from_value(all).unwrap())), ..Shot::default() };
    let target = Target::Group("rel".into());

    let start = view::start(&mut shot, &target, Some(t(600)), t(30)).unwrap();

    assert_eq!(start.view.queue.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
    assert_eq!(start.unclear, ["c"]);
    assert_eq!(start.command.as_deref(), Some("bdvr run --group rel"));
    assert_eq!((start.led, start.after, start.variants.len()), (false, None, 9), "три уровня на три числа мест");
    let of = |parallel| start.variants.iter().find(|v| v.parallel == parallel && !v.accept && !v.always).unwrap();
    let forecast = |parallel| of(parallel).forecast.as_ref().unwrap();
    let first = forecast(1).places[0][0].from;
    assert_eq!(first.on(t(30)), t(600), "раньше выбранного часа ничего не начнётся");
    let end = |parallel| forecast(parallel).end.unwrap().on(t(30));
    assert!(end(2) < end(1), "по две кончают раньше, чем по одной");
    let every = start.variants.iter().find(|v| v.parallel == 1 && v.always).unwrap().forecast.as_ref().unwrap();
    let stops = |f: &bdvr::forecast::Forecast, stop| f.person.iter().filter(|n| n.stop == stop).count();
    assert_eq!((stops(every, Stop::Plan), stops(every, Stop::Read)), (2, 3), "план и остановка у каждой с критериями");
    assert!(every.person.len() > forecast(1).person.len(), "при «всегда» зовут чаще");
    assert!(shot.queue.is_none() && shot.how.is_none() && !shot.running, "снимок вернулся как был");
    assert!(view::start(&mut shot, &Target::Group("нет".into()), None, t(30)).is_none());
}

#[test]
fn a_group_name_with_control_characters_gets_no_command_to_paste() {
    for bad in ["\u{3}", "\u{1b}[201~", "\n"] {
        let name = format!("rel{bad}rm");
        let all = json!([{"id": "a", "title": "a", "status": "open", "created_at": t(0),
            "labels": [format!("group:{name}")]}]);
        let mut shot = Shot { forest: Some(Forest::new(serde_json::from_value(all).unwrap())), ..Shot::default() };

        let start = view::start(&mut shot, &Target::Group(name), None, t(30)).unwrap();

        assert_eq!(start.command, None, "{bad:?}");
    }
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
    // b ждёт с 16-й минуты, a проверяют с 10-й; пять минут из них компьютер спал, их страница не считает.
    assert_eq!(said["now"][0]["time"], json!({"secs": 600, "since": t(25)}));
    assert_eq!(said["now"][1]["time"], json!({"secs": 4 * 60, "since": t(25)}));
    assert_eq!(said["now"][0]["title"], "Первая");
    assert_eq!(said["five_hours"], json!({"used": 42, "resets": t(200)}));
    assert_eq!(said["week"], json!({"used": 30, "resets": t(6000)}));
    let events = said["events"].as_array().unwrap();
    assert_eq!(events.len(), 20);
    assert_eq!(events[0], json!({"at": t(5), "issue": "a", "text": "событие 5", "by": "program"}));
    assert_eq!(events[19]["text"], "событие 24");
}

fn rows(view: &View) -> Vec<&bdvr::view::Row> {
    view.sections.iter().flat_map(|s| &s.rows).collect()
}

#[test]
fn the_card_says_the_mode_the_model_and_the_stop_the_task_waits_at() {
    let mut s = shot();
    let all = json!([
        {"id": "b", "title": "Вторая", "status": "in_progress", "created_at": t(0),
         "labels": ["stop:merge", "model:opus", "effort:high"]},
        {"id": "c", "title": "Третья", "status": "open", "created_at": t(0)},
    ]);
    s.forest = Some(Forest::new(serde_json::from_value(all).unwrap()));
    let q = s.queue.as_mut().unwrap();
    q.parked[0].why = Why::Check { flaw: Flaw::Held { mark: "c1".into(), before: Before::Merge }, repeated: false };

    let card = View::of(&s, t(30)).about(&s, "b", &[]).card.unwrap();
    assert!(card.stop && card.started);
    assert_eq!((card.planned.model.as_deref(), card.planned.effort.as_deref()), (Some("opus"), Some("high")));
    let ask = card.ask.unwrap();
    assert!(ask.kind == AskKind::Held && ask.retry && ask.answers);
    assert_eq!(ask.before, Some(Before::Merge));
    for before in [Before::Check, Before::Accept] {
        let flaw = Flaw::Held { mark: "c1".into(), before };
        s.queue.as_mut().unwrap().parked[0].why = Why::Check { flaw, repeated: false };
        let view = View::of(&s, t(30));
        let row = view.queue.iter().find(|r| r.id == "b").unwrap();
        assert_eq!((row.held, row.retry.is_some()), (Some(before), true));
        let ask = view.about(&s, "b", &[]).card.unwrap().ask.unwrap();
        assert!(ask.kind == AskKind::Held && ask.before == Some(before) && ask.retry, "{ask:?}");
    }

    let other = View::of(&s, t(30)).about(&s, "c", &[]).card.unwrap();
    assert!(!other.stop && !other.started);

    let cut = Flaw::TestsCut { tests: vec!["tests/a.rs".into()], free: true };
    s.queue.as_mut().unwrap().parked[0].why = Why::Check { flaw: cut, repeated: false };
    let card = View::of(&s, t(30)).about(&s, "b", &[]).card.unwrap();
    assert_eq!(card.ask.unwrap().kind, AskKind::Consent);

    // План меняют три раза, потом его можно только принять.
    for (left, answers) in [(1, true), (0, false)] {
        s.queue.as_mut().unwrap().parked[0].why =
            Why::Plan { steps: vec!["Таблица".into(), "Запись".into()], left };
        let ask = View::of(&s, t(30)).about(&s, "b", &[]).card.unwrap().ask.unwrap();
        assert!(ask.kind == AskKind::Plan && ask.retry && ask.answers == answers, "{left}");
    }
}

#[test]
fn tasks_stand_in_the_sections_of_the_list_with_its_words() {
    let view = View::of(&shot(), t(30));

    let said: Vec<_> = view
        .sections
        .iter()
        .map(|s| (s.name.as_str(), s.count, s.rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>()))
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
    assert_eq!(said[0], ("1", Some(4), "сделана"));
    assert_eq!((said[1].0, said[1].1), ("2", Some(2)));
    assert_eq!(said[2], ("3", None, "ждёт 2"));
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

/// Сколько минут насчитает страница в `now`.
fn minutes(clock: &Clock, now: Timestamp) -> i64 {
    (clock.secs + clock.since.map_or(0, |at| now.duration_since(at).as_secs())) / 60
}

#[test]
fn an_unled_queue_stops_the_work_but_not_the_wait_for_a_person() {
    let mut left = Shot { running: false, seen: Some(t(19)), ..shot() };
    left.runs = vec![run("a", t(1)), run("b", t(1))];
    left.marks.insert("b".into(), vec![Mark { at: t(16), phase: Phase::Human }]);
    let said = |shot: &Shot, now| View::of(shot, t(30)).now.iter().map(|n| minutes(&n.time, now)).collect::<Vec<_>>();
    let card = |id| View::of(&left, t(30)).about(&left, id, &[]).card.unwrap();

    // a проверяли до 19-й минуты, когда очередь видели в последний раз; b всё ещё ждёт ответа.
    assert_eq!(said(&left, t(30)), [9, 9]);
    assert_eq!(said(&left, t(300)), [9, 279]);
    let (b, a) = (card("b"), card("a"));
    let at = |clock: Option<Clock>| minutes(&clock.unwrap(), t(300));
    assert_eq!((at(b.time_here), at(b.time)), (279, 294));
    assert_eq!((at(a.time_here), at(a.time)), (9, 18));
    // Доска без отметок: кого ждут, видно по причине, по которой задача отложена.
    left.marks.remove("b");
    assert_eq!(said(&left, t(300)), [9, 279]);
}

fn epic(tasks: &[(&str, &str)]) -> Forest {
    let mut all =
        vec![json!({"id": "e", "title": "Оплата", "status": "open", "issue_type": "epic", "created_at": t(0)})];
    all.extend(tasks.iter().map(|(id, status)| {
        json!({"id": id, "title": id, "status": status, "created_at": t(0), "parent": "e", "closed_at": t(9)})
    }));
    Forest::new(serde_json::from_value(json!(all)).unwrap())
}

fn said(steps: &[Step]) -> Vec<String> {
    steps.iter().map(|s| format!("{:?} {:?}", s.name, s.state)).collect()
}

/// Снимок из записей настоящей доски: задачи подставлены, а Claude не нужен.
fn read(write: impl FnOnce(&Board), forest: Forest) -> View {
    let dir = tempfile::tempdir().unwrap();
    let (home, project, root) = (dir.path().join("home"), dir.path().join("shop"), dir.path().join("boards"));
    std::fs::create_dir_all(&project).unwrap();
    let board = Board::open(&root, &project).unwrap();
    write(&board);
    let shot = watch::shot(&project);
    BoardWatch::new(&home, &project, &root).unwrap().step(&shot);
    let mut shot = watch::see(&shot);
    shot.forest = Some(forest);
    shot.running = true;
    View::of(&shot, t(60))
}

fn how(base: &str, release: Option<&str>) -> How {
    let flow = Flow { release: release.map(Into::into), ..Flow::default() };
    let mut how = How::default();
    (how.base, how.flow, how.review.enabled) = (Some(base.into()), flow, true);
    how
}

#[test]
fn every_task_of_the_queue_has_its_steps_with_states_and_times_from_the_board() {
    let view = read(
        |board| {
            let mut q = Queue::new(Target::Epic("e".into()), t(0));
            q.done.push("e.1".into());
            let why = Why::Question { text: "Сразу?".into() };
            q.parked.push(Parked { issue: "e.2".into(), session: None, since: t(20), why, words: Words::GoOn });
            board.save(&q).unwrap();
            board.put(how::KEY, &how("develop", Some("master"))).unwrap();
            let marks =
                |all: &[(i64, Phase)]| all.iter().map(|&(m, phase)| Mark { at: t(m), phase }).collect::<Vec<_>>();
            let first =
                [(0, Phase::Works), (4, Phase::Checks), (6, Phase::Accept), (7, Phase::Merge), (9, Phase::Closed)];
            board.put(&spans::note("e.1"), &marks(&first)).unwrap();
            board.put(&spans::note("e.2"), &marks(&[(10, Phase::Works), (20, Phase::Human)])).unwrap();
        },
        epic(&[("e.1", "closed"), ("e.2", "in_progress"), ("e.3", "open")]),
    );

    let of = |id: &str| &view.queue.iter().find(|r| r.id == id).unwrap().steps;
    let ahead = ["Review Ahead", "Run Ahead", "Base Ahead", "Release Ahead", "Live Ahead"];
    let path = |four: [&str; 4]| four.iter().chain(&ahead).map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(said(of("e.1")), path(["Code Done", "Check Done", "Accept Done", "Merge Done"]));
    assert_eq!(said(of("e.2")), path(["Code You", "Check Ahead", "Accept Ahead", "Merge Ahead"]));
    assert_eq!(said(of("e.3")), path(["Code Ahead", "Check Ahead", "Accept Ahead", "Merge Ahead"]));
    let check = &of("e.1")[1];
    assert_eq!((check.from, check.to, check.time), (Some(t(4)), Some(t(6)), Clock { secs: 120, since: None }));
    // Код второй задачи всё ещё идёт: ждёт ответа.
    let code = &of("e.2")[0];
    assert_eq!((code.from, code.to, code.time), (Some(t(10)), None, Clock { secs: 600, since: Some(t(20)) }));
    assert_eq!(of("e.3")[0].from, None);
}

#[test]
fn the_road_names_the_branches_and_where_the_queue_waits_for_a_person() {
    let road = |base: &str, release: Option<&str>, accept: bool| {
        let view = read(
            |board| {
                board.save(&Queue::new(Target::Epic("e".into()), t(0))).unwrap();
                let mut how = how(base, release);
                how.accept_changes = accept;
                board.put(how::KEY, &how).unwrap();
            },
            epic(&[("e.1", "open")]),
        );
        assert_eq!(view.accept, accept);
        (view.road.base, view.road.live, view.road.stops)
    };
    use StepName::{Base, Live};

    let flow = road("develop", Some("master"), false);
    assert_eq!(flow, ("develop".into(), Some("master".into()), vec![Base, Live]));
    assert_eq!(road("develop", Some("master"), true).2, [Live]);
    assert_eq!(road("main", None, true), ("main".into(), None, vec![]));
}

/// Последние шаги пути, ветка, куда приходит готовое, и остановки. `lands` — что записала очередь.
fn lands(target: Target, how: How, lands: Option<Option<&str>>) -> (Vec<String>, String, Vec<StepName>) {
    let view = read(
        |board| {
            board.save(&Queue::new(target, t(0))).unwrap();
            board.put(how::KEY, &how).unwrap();
            if let Some(base) = lands {
                board.set_base(base).unwrap();
            }
        },
        Forest::new(serde_json::from_value(json!([
            {"id": "e", "title": "Оплата", "status": "open", "issue_type": "epic", "created_at": t(0)},
            {"id": "e.1", "title": "Первая", "status": "open", "created_at": t(0), "parent": "e", "labels": ["group:g"]},
        ]))
        .unwrap()),
    );
    (said(&view.queue[0].steps[4..]), view.road.base, view.road.stops)
}

#[test]
fn the_last_merge_is_shown_exactly_when_the_queue_will_make_it() {
    let epic = || Target::Epic("e".into());
    let group = || Target::Group("g".into());
    let plain = || {
        let mut how = How::default();
        how.review.enabled = false;
        how
    };
    let whole = (vec!["Run Ahead".to_owned(), "Base Ahead".into()], "develop".to_owned(), vec![StepName::Base]);

    // Ветка в настройках не названа: очередь вольёт в `develop`.
    assert_eq!(lands(epic(), plain(), None), whole);
    // А в проекте её нет: готовое останется в общей.
    let stays = (vec!["Run Ahead".to_owned()], "e-integration".to_owned(), vec![]);
    assert_eq!(lands(epic(), plain(), Some(None)), stays);
    assert_eq!(lands(epic(), plain(), Some(Some("develop"))), whole);

    // Группу очередь в основную не вливает, пока об этом не сказано, даже когда ветка названа.
    let named = |land_groups: bool| {
        let mut how = plain();
        (how.base, how.land_groups) = (Some("develop".into()), land_groups);
        how
    };
    assert_eq!(lands(group(), named(false), None), (vec![], "g-integration".into(), vec![]));
    assert_eq!(lands(group(), named(true), None), whole);

    // Без общей ветки вливать нечего.
    let mut alone = named(true);
    alone.no_branch = true;
    assert_eq!(lands(epic(), alone, None), (vec![], "develop".into(), vec![]));
}

/// Эпик, все задачи которого влиты: очередь смотрит его целиком.
fn ending(stages: &[(i64, Option<Stage>)], pause: Option<Pause>) -> Vec<String> {
    let view = read(
        |board| {
            let mut q = Queue::new(Target::Epic("e".into()), t(0));
            q.done.push("e.1".into());
            q.pause = pause;
            board.save(&q).unwrap();
            board.put(how::KEY, &how("develop", None)).unwrap();
            let marks: Vec<_> = stages.iter().map(|&(m, s)| (t(m), s)).collect();
            board.put(&spans::stages("e"), &marks).unwrap();
        },
        epic(&[("e.1", "closed")]),
    );
    said(&view.queue[0].steps[4..])
}

#[test]
fn the_steps_of_the_whole_epic_follow_what_the_queue_marked() {
    assert_eq!(ending(&[], None), ["Review Ahead", "Run Ahead", "Base Ahead"]);
    assert_eq!(ending(&[(10, Some(Stage::Review))], None), ["Review Now", "Run Ahead", "Base Ahead"]);
    let running = [(10, Some(Stage::Review)), (15, Some(Stage::Run))];
    assert_eq!(ending(&running, None), ["Review Done", "Run Now", "Base Ahead"]);
    let asked = [(10, Some(Stage::Review)), (15, Some(Stage::Run)), (20, Some(Stage::Merge)), (21, None)];
    let stuck = Some(Pause::Whole { error: "прочтите".into() });
    assert_eq!(ending(&asked, stuck), ["Review Done", "Run Done", "Base You"]);
}

#[test]
fn the_past_of_each_place_has_work_checks_limits_and_sleep_that_never_overlap() {
    let mut shot = shot();
    let q = shot.queue.as_mut().unwrap();
    q.done.push("g".into());
    let mut two = How::default();
    two.parallel = 2;
    shot.how = Some(two);
    let marks = |all: &[(i64, Phase)]| all.iter().map(|&(m, phase)| Mark { at: t(m), phase }).collect::<Vec<_>>();
    shot.marks = [
        ("a".into(), marks(&[(0, Phase::Works), (10, Phase::Checks)])),
        ("b".into(), marks(&[(2, Phase::Works), (12, Phase::Human)])),
        ("g".into(), marks(&[(12, Phase::Works), (14, Phase::Limit), (30, Phase::Works), (32, Phase::Closed)])),
    ]
    .into();
    shot.forest = Some(forest(&[("a", "in_progress", "a"), ("b", "in_progress", "b"), ("g", "open", "g")]));

    let view = View::of(&shot, t(40));

    let said: Vec<Vec<_>> = view
        .places
        .iter()
        .map(|place| place.iter().map(|s| (s.kind, s.task.as_deref().unwrap_or(""), s.from, s.to)).collect())
        .collect();
    let (sleep, limit) = ((Who::Sleep, "", t(20), Some(t(25))), |from, to| (Who::Limit, "", t(from), Some(t(to))));
    assert_eq!(
        said,
        [
            vec![
                (Who::Agent, "a", t(0), Some(t(10))),
                (Who::Program, "a", t(10), Some(t(20))),
                sleep,
                (Who::Program, "a", t(25), None),
            ],
            vec![
                (Who::Agent, "b", t(2), Some(t(12))),
                (Who::Agent, "g", t(12), Some(t(14))),
                limit(14, 20),
                sleep,
                limit(25, 30),
                (Who::Agent, "g", t(30), Some(t(32))),
            ],
        ]
    );
    let asked: Vec<_> = view.asked.iter().map(|a| (a.task.as_deref(), a.from, a.to)).collect();
    assert_eq!(asked, [(Some("b"), t(12), None)]);

    // Стоит вся работа, а не задача: номера у ожидания нет.
    let queue = shot.queue.as_mut().unwrap();
    (queue.target, queue.pause) = (Target::Group("rel".into()), Some(Pause::Whole { error: "прочтите".into() }));
    shot.stood = Some(t(39));
    assert_eq!(View::of(&shot, t(40)).asked.last().map(|a| (a.task.as_deref(), a.from)), Some((None, t(39))));
}

#[test]
fn the_forecast_goes_on_from_the_place_and_the_time_the_board_has() {
    let mut shot = shot();
    let all = json!([
        {"id": "a", "title": "a", "status": "in_progress", "created_at": t(0), "description": "- [ ] да"},
        {"id": "c", "title": "c", "status": "open", "created_at": t(0), "description": "- [ ] да"},
    ]);
    shot.forest = Some(Forest::new(serde_json::from_value(all).unwrap()));
    shot.queue.as_mut().unwrap().parked.clear();
    shot.usual.tasks = [(None, Took { code: 6 * 60, program: 17 * 60 })].into();

    let forecast = View::of(&shot, t(30)).forecast.unwrap();

    let said = |s: &Ahead| (s.kind, s.what.clone(), s.from.on(t(30)), s.to.on(t(30)));
    let what = |id: &str| What::Task(id.into());
    // Проверка a идёт с 10-й минуты, пять из них компьютер спал; c ждёт лимита до 90-й.
    assert_eq!(
        forecast.places.iter().map(|place| place.iter().map(said).collect()).collect::<Vec<Vec<_>>>(),
        [vec![
            (Who::Program, what("a"), t(30), t(32)),
            (Who::Agent, what("c"), t(90), t(96)),
            (Who::Program, what("c"), t(96), t(113)),
        ]]
    );
    assert_eq!(forecast.end.map(|end| end.on(t(30))), Some(t(113)));
    assert_eq!(View::of(&Shot { running: false, ..shot }, t(30)).forecast, None);
}

#[test]
fn a_task_not_written_yet_gets_its_time_from_the_same_forecast() {
    let new = |parent: &str| Issue {
        id: "new".into(),
        parent: parent.into(),
        acceptance_criteria: "- [ ] да".into(),
        issue_type: "task".into(),
        created_at: t(30),
        ..Issue::default()
    };
    let (from, to) = soon(&shot(), new(""), t(30)).expect("очередь по проекту её возьмёт");

    assert!(t(30) <= from.on(t(30)) && from.on(t(30)) < to.on(t(30)));
    assert_eq!(soon(&Shot { running: false, ..shot() }, new(""), t(30)), None);
    let mut other = shot();
    other.queue.as_mut().unwrap().target = Target::Epic("a".into());
    assert_eq!(soon(&other, new("g"), t(30)), None);
}

#[test]
fn the_next_epics_and_groups_are_those_the_queue_does_not_take() {
    let all = json!([
        {"id": "e", "title": "Оплата", "status": "open", "issue_type": "epic", "created_at": t(0)},
        {"id": "e.1", "title": "Банк", "status": "open", "created_at": t(0), "parent": "e"},
        {"id": "f", "title": "Поиск", "status": "open", "issue_type": "epic", "created_at": t(0), "priority": 1},
        {"id": "f.1", "title": "Индекс", "status": "open", "created_at": t(0), "parent": "f"},
        {"id": "f.2", "title": "Старое", "status": "closed", "created_at": t(0), "parent": "f"},
        {"id": "z", "title": "Пустой", "status": "open", "issue_type": "epic", "created_at": t(0)},
        {"id": "t", "title": "Мелочь", "status": "open", "created_at": t(0), "labels": ["group:tidy"]},
    ]);
    let mut shot = shot();
    shot.forest = Some(Forest::new(serde_json::from_value(all).unwrap()));
    shot.queue = Some(Queue::new(Target::Epic("e".into()), t(0)));
    let next = |shot: &Shot| {
        let view = View::of(shot, t(30));
        view.next.into_iter().map(|n| (n.epic, n.id, n.title, n.left)).collect::<Vec<_>>()
    };

    assert_eq!(next(&shot), [(true, "f".into(), "Поиск".into(), 1), (false, "tidy".into(), "tidy".into(), 1)]);
    // Убранное человеком «сама» не возьмёт — нет его и в «Дальше».
    shot.dropped = ["f.1".to_owned()].into();
    assert_eq!(next(&shot), [(false, "tidy".into(), "tidy".into(), 1)]);
    shot.dropped.clear();
    // Очередь по всему проекту берёт всё сама.
    shot.queue = Some(Queue::new(Target::Project, t(0)));
    assert!(next(&shot).is_empty());
}

#[test]
fn a_view_of_120_tasks_is_quick_and_does_not_change_with_time_alone() {
    let ids: Vec<String> = (0..120).map(|i| format!("e.{i}")).collect();
    let status = |i: usize| if i < 60 { "closed" } else { "open" };
    let mut shot = shot();
    shot.how = Some(how("develop", Some("master")));
    shot.forest = Some(epic(&ids.iter().enumerate().map(|(i, id)| (id.as_str(), status(i))).collect::<Vec<_>>()));
    let mut q = Queue::new(Target::Epic("e".into()), t(0));
    q.done = ids[..60].to_vec();
    q.jobs.push(Job { issue: ids[60].clone(), session: None, since: t(1), stopped: false, words: Words::GoOn });
    let marks = [Phase::Works, Phase::Checks, Phase::Accept, Phase::Merge, Phase::Closed];
    let marks: Vec<_> = marks.iter().zip(0..).map(|(&phase, m)| Mark { at: t(m), phase }).collect();
    shot.marks = ids[..60].iter().map(|id| (id.clone(), marks.clone())).collect();
    shot.marks.insert(ids[60].clone(), vec![Mark { at: t(1), phase: Phase::Works }]);
    shot.queue = Some(q);
    shot.runs = vec![run(&ids[60], t(1))];

    let card = |now| View::of(&shot, now).about(&shot, &ids[60], &[]);
    let quickest = (0..5)
        .map(|_| {
            let start = std::time::Instant::now();
            card(t(30));
            start.elapsed()
        })
        .min()
        .unwrap();

    assert!(quickest.as_millis() < 50, "{quickest:?}");
    assert_eq!(card(t(30)), card(t(150)));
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

    let card = View::of(&asked, t(30)).about(&asked, "b", &[]).card.unwrap();

    assert_eq!((card.number.as_str(), card.title.as_str(), card.step), ("b", "Вторая", Some(0)));
    assert_eq!(card.time_here, Some(Clock { secs: 4 * 60, since: Some(t(25)) }));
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

    assert!(view.clone().about(&shot(), "b", &answer).card.unwrap().sent);
    let working = view.clone().about(&shot(), "a", &answer).card.unwrap();
    assert_eq!((working.ask, working.sent, working.session.as_deref()), (None, false, Some("sa")));
    assert_eq!(working.events.len(), 8);
    assert_eq!(working.events[0].text, "событие 24");
    assert_eq!(view.about(&shot(), "нет такой", &[]).card, None);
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

#[test]
fn the_next_ones_are_timed_one_after_another_and_say_whether_the_queue_takes_them() {
    let all = json!([
        {"id": "e", "title": "Оплата", "status": "open", "issue_type": "epic", "created_at": t(0)},
        {"id": "e.1", "title": "Банк", "status": "open", "created_at": t(0), "parent": "e",
            "description": "- [ ] готово"},
        {"id": "f", "title": "Поиск", "status": "open", "issue_type": "epic", "created_at": t(0)},
        {"id": "f.1", "title": "Индекс", "status": "open", "created_at": t(0), "parent": "f"},
        {"id": "t", "title": "Мелочь", "status": "open", "created_at": t(0), "labels": ["group:tidy"]},
    ]);
    let mut shot = shot();
    shot.forest = Some(Forest::new(serde_json::from_value(all).unwrap()));
    shot.queue = Some(Queue::new(Target::Epic("e".into()), t(0)));
    (shot.settled.parallel, shot.settled.review.enabled) = (1, true);
    shot.usual.tasks = [(None, Took { code: 600, program: 300 })].into();
    (shot.usual.review, shot.usual.run) = (Some(120), Some(240));
    shot.chain = true;

    let view = View::of(&shot, t(30));
    let end = view.forecast.as_ref().and_then(|f| f.end).expect("срок очереди").on(t(30));
    let starts: Vec<_> = view.next.iter().map(|n| n.start.map(|at| at.on(t(30)))).collect();

    // Эпик «Поиск»: задача 10 + 5 минут, ревью 2 и прогон 4 — за ним группа.
    assert_eq!(starts, [Some(end), Some(end + SignedDuration::from_mins(21))]);
    assert!(view.chain);
    // Очередь не ведут — и срока не назвать.
    let still = View::of(&Shot { running: false, ..shot }, t(30));
    assert_eq!(still.next.iter().map(|n| n.start).collect::<Vec<_>>(), [None, None]);
}

#[test]
fn a_row_says_its_risk_and_session_and_stands_in_the_order_the_person_chose() {
    let mut s = shot();
    let all = json!([
        {"id": "a", "title": "Первая", "status": "in_progress", "created_at": t(0), "labels": ["risk:high", "stop:merge"]},
        {"id": "e", "title": "Пятая", "status": "open", "created_at": t(1)},
        {"id": "f", "title": "Шестая", "status": "open", "created_at": t(2)},
    ]);
    s.forest = Some(Forest::new(serde_json::from_value(all).unwrap()));
    s.queue.as_mut().unwrap().order = vec!["f".into(), "e".into()];

    let view = View::of(&s, t(30));

    let said: Vec<_> = view.queue.iter().map(|r| (r.id.as_str(), r.risky, r.session.as_deref())).collect();
    assert_eq!(said, [("a", true, Some("sa")), ("f", false, None), ("e", false, None)]);
}

#[test]
fn the_road_names_the_shared_branch_of_the_epic() {
    let view = read(
        |board| {
            board.save(&Queue::new(Target::Epic("e".into()), t(0))).unwrap();
            board.put(how::KEY, &how("develop", None)).unwrap();
        },
        epic(&[("e.1", "open")]),
    );

    assert_eq!(view.road.branch.as_deref(), Some("e-integration"));
}

/// Что вид «Список» берёт из строки очереди сверх шагов.
#[test]
fn a_queue_row_says_what_can_be_done_with_the_task_and_where_it_stops() {
    let mut shot = shot();
    let free = View::of(&shot, t(30)).queue.into_iter().find(|r| r.id == "c").unwrap();
    assert_eq!((free.defer, free.retry, free.session), (true, None, None));
    let q = shot.queue.as_mut().unwrap();
    q.parked.push(Parked {
        issue: "c".into(),
        session: None,
        since: t(17),
        why: Why::Limit { until: t(90) },
        words: Words::GoOn,
    });
    shot.agents.push(Agent { id: "sb".into(), state: "blocked".into(), ..Agent::default() });
    let mut how = How::default();
    how.ask = true;
    shot.how = Some(how);
    shot.queue.as_mut().unwrap().done.push("g".into());
    let view = View::of(&shot, t(30));
    let row = |id: &str| view.queue.iter().find(|r| r.id == id).unwrap_or_else(|| panic!("{id}"));

    // a делают: вернуть нечего и отложить нельзя, пока задачу держит очередь.
    assert_eq!((row("a").session.as_deref(), row("a").retry, row("a").defer), (Some("sa"), None, false));
    // b спрашивает: вернуть без ответа нельзя.
    assert_eq!((row("b").session.as_deref(), row("b").retry, row("b").asks), (Some("sb"), None, true));
    assert_eq!(row("b").stops, []);
    assert_eq!((row("c").paused, row("a").paused), (Some(t(90)), None));
    assert!(!row("g").defer);
    // Отложенную очередью по беде вернуть можно.
    shot.queue.as_mut().unwrap().parked.last_mut().unwrap().why = Why::Ended;
    assert!(View::of(&shot, t(30)).queue.iter().any(|r| r.id == "c" && r.retry.is_some() && r.defer && !r.asks));
}

#[test]
fn a_task_labelled_to_stop_shows_it_in_its_row() {
    let mut s = shot();
    let all = json!([
        {"id": "b", "title": "Вторая", "status": "in_progress", "created_at": t(0), "labels": ["stop:merge"]},
        {"id": "c", "title": "Третья", "status": "open", "created_at": t(0)},
        {"id": "g", "title": "Влитая", "status": "closed", "created_at": t(0), "labels": ["stop:merge"]},
    ]);
    s.forest = Some(Forest::new(serde_json::from_value(all).unwrap()));
    s.queue.as_mut().unwrap().done.push("g".into());
    // Сама ли очередь принимает рискованное, на слияние задачи не влияет: его читают в конце.
    for accept in [true, false] {
        let mut how = How::default();
        how.base = Some("develop".into());
        how.accept_changes = accept;
        how.review.enabled = true;
        s.how = Some(how);

        let view = View::of(&s, t(30));
        let stops = |id: &str| view.queue.iter().find(|r| r.id == id).map(|r| r.stops.clone());

        assert_eq!(stops("b"), Some(vec![StepName::Merge]));
        assert_eq!(stops("c"), Some(vec![]), "{accept}");
        assert_eq!(stops("g"), Some(vec![]), "сделанной останавливаться негде");
        assert!(!view.road.stops.contains(&StepName::Merge));
    }
}

#[test]
fn stops_of_the_kind_are_seen_ahead_in_the_row() {
    let mut s = shot();
    let mut how = How::default();
    how.rules.set(
        bdvr::kinds::Kind::Medium,
        bdvr::kinds::Rule { code: true, check: true, accept: true, merge: true, answer: None },
    );
    s.how = Some(how);
    let view = View::of(&s, t(30));
    let row = view.queue.iter().find(|r| r.id == "c").unwrap();
    assert_eq!(row.stops, [StepName::Code, StepName::Check, StepName::Accept, StepName::Merge]);
}

#[test]
fn closed_epics_and_bugs_wait_for_the_release_with_their_dates() {
    let issue = |id: &str, kind: &str, closed: Option<i64>, parent: &str| {
        let status = if closed.is_some() { "closed" } else { "open" };
        json!({"id": id, "title": id, "status": status, "issue_type": kind, "parent": parent,
               "created_at": t(0), "closed_at": closed.map(t)})
    };
    let all = json!([
        issue("old", "epic", Some(5), ""),
        issue("cabinet", "epic", Some(40), ""),
        issue("cabinet.1", "bug", Some(30), "cabinet"),
        issue("b1", "bug", Some(50), ""),
        issue("b2", "bug", Some(20), ""),
        issue("b3", "bug", None, ""),
        issue("chore", "task", Some(60), ""),
    ]);
    let mut s = shot();
    s.forest = Some(Forest::new(serde_json::from_value(all).unwrap()));
    s.settled = how("main", Some("release"));

    let waits = |since| View::of(&s, t(90)).unreleased(&s, since).unreleased;
    let said = |all: Vec<Unreleased>| all.into_iter().map(|u| (u.epic, u.bugs, u.since)).collect::<Vec<_>>();
    assert_eq!(said(waits(Some(t(10)))), [(Some("cabinet".to_owned()), 0, t(40)), (None, 2, t(20))]);
    assert_eq!(said(waits(None)), [], "ветки выпусков ещё нет");
    s.settled = how("main", None);
    assert_eq!(View::of(&s, t(90)).unreleased(&s, Some(t(10))).unreleased, [], "выпусков в проекте нет");
}

#[test]
fn every_event_of_the_card_says_who_it_came_from() {
    let mut s = shot();
    let mark = |m, phase| Mark { at: t(m), phase };
    s.marks = [("a".into(), vec![mark(1, Phase::Works), mark(10, Phase::Checks), mark(20, Phase::Human)])].into();
    s.events = [5, 10, 20].map(|m| Event { at: t(m), issue: Some("a".into()), text: format!("в {m}") }).into();

    let card = View::of(&s, t(30)).about(&s, "a", &[]).card.unwrap();
    assert_eq!(card.events.iter().map(|e| e.by).collect::<Vec<_>>(), [By::You, By::Program, By::Agent]);
}

#[test]
fn the_release_branch_says_when_it_was_moved_last() {
    let dir = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        let mut run = std::process::Command::new("git");
        run.arg("-C").arg(dir.path()).args(["-c", "user.name=t", "-c", "user.email=t@t"]).args(args);
        run.env("GIT_COMMITTER_DATE", "2026-12-20T09:00:00Z");
        assert!(run.output().unwrap().status.success(), "{args:?}");
    };
    git(&["init", "-q", "-b", "release"]);
    assert_eq!(released_at(dir.path(), "release"), None, "коммитов ещё нет");
    git(&["commit", "-q", "--allow-empty", "--no-gpg-sign", "-m", "выпуск"]);

    assert_eq!(released_at(dir.path(), "release"), Some(t(0)));
    assert_eq!(released_at(dir.path(), "live"), None);
}

#[test]
fn the_version_that_is_out_and_the_next_one_come_from_the_release_tag() {
    let dir = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        let mut run = std::process::Command::new("git");
        run.arg("-C").arg(dir.path()).args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "tag.gpgSign=false"]);
        assert!(run.args(args).output().unwrap().status.success(), "{args:?}");
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["commit", "-q", "--allow-empty", "--no-gpg-sign", "-m", "начало"]);
    assert_eq!(released_version(dir.path(), "main"), None, "выпусков ещё не было");
    git(&["tag", "v1.8.3"]);
    git(&["commit", "-q", "--allow-empty", "--no-gpg-sign", "-m", "после"]);
    assert_eq!(released_version(dir.path(), "main"), Some("v1.8.3".to_owned()));

    let mut s = shot();
    s.settled = how("develop", Some("main"));
    let told = |s: &Shot, tag: &str| View::of(s, t(90)).version(Some(tag.to_owned())).version;
    let version = |current: &str, next: Option<&str>| Version { current: current.into(), next: next.map(Into::into) };
    assert_eq!(told(&s, "v1.8.3"), Some(version("1.8.3", Some("1.9.0"))));
    assert_eq!(told(&s, "v2-final"), Some(version("2-final", None)));
    s.settled = how("main", None);
    assert_eq!(told(&s, "v1.8.3"), None, "выпусков в проекте нет");
}

#[test]
fn the_table_gets_done_tasks_marks_epics_groups_and_the_card_of_an_untouched_task() {
    let all = json!([
        {"id": "s-e", "title": "Оплата", "issue_type": "epic", "status": "open", "created_at": t(0)},
        {"id": "s-e.1", "title": "Форма", "parent": "s-e", "status": "open", "created_at": t(0),
         "labels": ["group:rel", "stop:merge"], "issue_type": "bug",
         "description": "Текст\n- [ ] кнопка есть", "acceptance_criteria": "- [x] письмо ушло"},
        {"id": "s-e.2", "title": "Отчёт", "parent": "s-e", "status": "open", "created_at": t(0),
         "dependencies": [{"issue_id": "s-e.2", "depends_on_id": "s-e.1", "type": "blocks"}]},
        {"id": "s-old", "title": "Старая", "status": "closed", "created_at": t(0), "closed_at": t(1)},
        {"id": "s-new", "title": "Свежая", "status": "closed", "created_at": t(0), "closed_at": t(2)},
    ]);
    let shot = Shot { forest: Some(Forest::new(serde_json::from_value(all).unwrap())), ..Shot::default() };
    let view = View::of(&shot, t(30));

    let done: Vec<_> = view.done.iter().map(|r| r.number.as_str()).collect();
    assert_eq!(done, ["new", "old"]);
    let rows: Vec<_> = view.sections.iter().flat_map(|s| &s.rows).collect();
    let form = rows.iter().find(|r| r.id == "s-e.1").unwrap();
    let epic = form.epic.as_ref().map(|e| (e.id.as_str(), e.title.as_str()));
    assert_eq!((form.bug, form.stop, epic), (true, true, Some(("s-e", "Оплата"))));
    assert_eq!(form.groups, ["rel"]);

    let card = view.clone().about(&shot, "s-e.1", &[]).card.unwrap();
    assert_eq!(card.criteria, ["кнопка есть", "письмо ушло"]);
    assert_eq!((card.after, card.before), (vec![], vec!["e.2".to_owned()]));
    assert_eq!(view.clone().about(&shot, "s-e.2", &[]).card.unwrap().after, ["e.1"]);
    assert_eq!(view.about(&shot, "s-old", &[]).card.unwrap().title, "Старая");
}

#[test]
fn the_card_lists_when_the_task_is_ready() {
    let mut s = shot();
    let all = json!([
        {"id": "a", "title": "Первая", "status": "open", "created_at": t(0),
         "description": "Что сделать\n- [ ] Возврат из карточки\n- [x] Двойного возврата нет",
         "acceptance_criteria": "- [ ] Есть тест"},
        {"id": "b", "title": "Вторая", "status": "open", "created_at": t(0), "acceptance_criteria": "Скидка 5%\n\n- Копейки не теряются"},
        {"id": "c", "title": "Третья", "status": "open", "created_at": t(0), "description": "Просто текст"},
    ]);
    s.forest = Some(Forest::new(serde_json::from_value(all).unwrap()));
    let criteria = |id| View::of(&s, t(30)).about(&s, id, &[]).card.unwrap().criteria;
    assert_eq!(criteria("a"), ["Возврат из карточки", "Двойного возврата нет", "Есть тест"]);
    assert_eq!(criteria("b"), ["Скидка 5%", "Копейки не теряются"]);
    assert!(criteria("c").is_empty());
}

#[test]
fn inside_the_running_epic_numbers_lose_its_prefix_and_beside_other_epics_keep_it() {
    let mut epic = shot();
    let all = json!([
        {"id": "s-work", "title": "Окно", "status": "open", "issue_type": "epic", "created_at": t(0)},
        {"id": "s-work.1", "title": "Экран", "status": "in_progress", "created_at": t(0), "parent": "s-work"},
        {"id": "s-work.2", "title": "Шкала", "status": "open", "created_at": t(0), "parent": "s-work"},
        {"id": "s-core", "title": "Ядро", "status": "open", "issue_type": "epic", "created_at": t(0)},
        {"id": "s-core.1", "title": "Снимок", "status": "open", "created_at": t(0), "parent": "s-core"},
    ]);
    epic.forest = Some(Forest::new(serde_json::from_value(all).unwrap()));
    let mut q = Queue::new(Target::Epic("s-work".into()), t(0));
    q.jobs.push(Job {
        issue: "s-work.1".into(),
        session: Some("sa".into()),
        since: t(1),
        stopped: false,
        words: Words::GoOn,
    });
    epic.queue = Some(q);

    let view = View::of(&epic, t(30)).about(&epic, "s-work.1", &[]);

    let queued: Vec<_> = view.queue.iter().map(|r| r.number.as_str()).collect();
    assert_eq!(queued, ["1", "2"]);
    assert_eq!(view.card.as_ref().unwrap().number, "1");
    let listed: Vec<_> = view.sections.iter().flat_map(|s| &s.rows).map(|r| r.number.as_str()).collect();
    assert!(listed.contains(&"work.1") && listed.contains(&"core.1"), "{listed:?}");
    let other = View::of(&epic, t(30)).about(&epic, "s-core.1", &[]);
    assert_eq!(other.card.unwrap().number, "core.1");
}

#[test]
fn the_tasks_revision_changes_with_the_tasks_and_not_with_time() {
    let mut shot = Shot { forest: Some(forest(&[("a", "open", "Оплата")])), ..Shot::default() };
    let first = View::of(&shot, t(0)).edited;
    assert_eq!(View::of(&shot, t(90)).edited, first);

    shot.forest = Some(forest(&[("a", "open", "Оплата картой")]));
    assert_ne!(View::of(&shot, t(0)).edited, first);
}

#[test]
fn a_whole_waiting_for_the_word_is_offered_to_land_only_while_the_queue_stands_on_it() {
    let mut shot = shot();
    shot.stood = Some(t(20));
    let queue = shot.queue.as_mut().unwrap();
    queue.target = Target::Epic("shop".into());
    queue.pause = Some(Pause::Whole { error: "влейте сами".into() });
    let held =
        |name: &str| Some(Landing { name: name.into(), range: ("a".into(), "b".into()), rule: Rule::Ask, why: None });
    let land = |shot: &Shot| View::of(shot, t(30)).land;

    assert_eq!(land(&shot), None, "записи нет");
    shot.landing = held("other");
    assert_eq!(land(&shot), None, "запись о другом эпике");
    shot.landing = held("shop");
    let found = land(&shot).expect("эпик ждёт");
    assert_eq!((found.id.as_str(), found.rule, found.since), ("shop", Rule::Ask, Some(t(20))));
    assert_eq!(found.why, None, "остановились впервые: всё проверено");
    shot.landing.as_mut().unwrap().why = Some("закоммитьте\n\u{1b}[2Jpay.rs".into());
    assert_eq!(land(&shot).unwrap().why.as_deref(), Some("закоммитьте\n[2Jpay.rs"));
    shot.queue.as_mut().unwrap().pause = Some(Pause::Closed);
    assert!(land(&shot).is_some(), "«Пауза» после «Влить»: ответа прогона ещё нет, эпик снова ждёт");
    shot.queue.as_mut().unwrap().pause = None;
    assert_eq!(land(&shot), None, "очередь идёт дальше: согласие уже дано");
}

#[test]
fn the_card_tells_what_the_agent_did_from_the_session_journal_newest_first() {
    let dir = tempfile::TempDir::new().unwrap();
    let log = dir.path().join("projects").join("p").join("sa.jsonl");
    std::fs::create_dir_all(log.parent().unwrap()).unwrap();
    let step = |at: i64, tool: &str, input: Value| {
        let part = json!({"type": "tool_use", "id": format!("c{at}"), "name": tool, "input": input});
        json!({"type": "assistant", "timestamp": t(at).to_string(), "message": {"id": format!("m{at}"), "content": [part]}})
            .to_string()
            + "\n"
    };
    let read = step(2, "Read", json!({"file_path": "/p/Order.php"}));
    let run = step(3, "Bash", json!({"command": "make test", "description": "Гоняю тесты"}));
    std::fs::write(&log, read + &run).unwrap();
    let mut j = bdvr::journal::Journal::default();
    j.read(dir.path(), "sa");
    let mut shot = shot();
    shot.journals.insert("sa".into(), j);

    let card = View::of(&shot, t(30)).about(&shot, "a", &[]).card.unwrap();

    let did: Vec<(Timestamp, &str)> = card.doing.iter().map(|d| (d.at, d.text.as_str())).collect();
    assert_eq!(did, [(t(3), "Гоняю тесты"), (t(2), "Прочитал Order.php")]);
}

#[test]
fn a_task_the_person_writes_shows_its_copy_and_checks_instead_of_a_question() {
    let mut s = shot();
    s.how = Some(How::default());
    let row = |s: &Shot, id: &str| View::of(s, t(30)).queue.into_iter().find(|r| r.id == id).unwrap();
    assert!(row(&s, "c").take && row(&s, "a").take, "забрать можно и у работающей сессии");
    let queue = s.queue.as_mut().unwrap();
    queue.mine.insert("b".into());
    queue.parked[0].why = Why::Mine { flaw: Some(Flaw::Uncommitted { files: "a.rs".into() }) };
    queue.trials.insert("b".into(), Trial { mark: 1, at: t(20), passed: Some(false), tail: "упал тест".into() });

    let shown = row(&s, "b");

    let mine = shown.mine.unwrap();
    assert_eq!((mine.since, mine.folder.as_deref()), (t(16), Some(".claude/worktrees/b")));
    assert_eq!((mine.passed, mine.tail.as_str(), mine.flaw.is_some()), (Some(false), "упал тест", true));
    assert!(!shown.take && !shown.asks && shown.retry.is_none());
    assert!(View::of(&s, t(30)).about(&s, "b", &[]).card.unwrap().ask.is_none(), "человек ни о чём не спрошен");

    s.queue.as_mut().unwrap().parked[0].why = Why::Taking;
    assert_eq!(row(&s, "b").mine.unwrap().folder, None, "копия ещё готовится");
    s.how.as_mut().unwrap().no_branch = true;
    assert!(!row(&s, "c").take, "без общей ветки своей копии нет");
}
