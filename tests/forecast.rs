//! Прогноз очереди: чистый расчёт по срокам прошлых задач, без доски и без Claude.

use std::collections::HashMap;

use bdvr::engine::{Job, Parked, Pause, Queue, Why, Words};
use bdvr::finish::Flaw;
use bdvr::flow::{Flow, Land};
use bdvr::forecast::{self, Forecast, Given, Moment, Spent, Stop, Took, Usual, What};
use bdvr::forest::{Forest, Target};
use bdvr::how::How;
use bdvr::kinds::{self, Before, Kind, Rule, Rules, Touched};
use bdvr::model::Issue;
use bdvr::rate::Level;
use bdvr::spans::Stage;
use bdvr::view::{Clock, State, Step, StepName, Who};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};

fn t(mins: i64) -> Timestamp {
    "2026-12-24T09:00:00Z".parse::<Timestamp>().unwrap() + SignedDuration::from_mins(mins)
}

const NOW: i64 = 30;

/// Задача эпика `e` с метками, блокерами и файлом, который она меняет.
fn task(id: &str, labels: &[&str], waits: &[&str], file: &str) -> Value {
    let waits: Vec<_> = waits.iter().map(|on| json!({"issue_id": id, "depends_on_id": on, "type": "blocks"})).collect();
    let place = if file.is_empty() { String::new() } else { format!("\n## Where to look\n- Change: `{file}`\n") };
    json!({"id": id, "title": id, "status": "open", "created_at": t(0), "parent": "e", "labels": labels,
        "dependencies": waits, "description": format!("- [ ] готово\n{place}")})
}

fn forest(tasks: &[Value]) -> Forest {
    let epic = json!({"id": "e", "title": "Оплата", "status": "open", "issue_type": "epic", "created_at": t(0)});
    Forest::new(serde_json::from_value(json!([&[epic], tasks].concat())).unwrap())
}

fn job(id: &str) -> Job {
    Job { issue: id.into(), session: Some(format!("s{id}")), since: t(0), stopped: false, words: Words::GoOn }
}

/// Мест `parallel`, дальше ревью, прогон и слияние в develop.
fn how(parallel: u8) -> How {
    let mut how = How::default();
    (how.parallel, how.base) = (parallel, Some("develop".into()));
    how
}

/// Средняя: 10 минут кода и 2 проверок, простая: 4 и 1; ревью 6 минут, прогон 8.
fn usual() -> Usual {
    let took = |code: i64, program: i64| Took { code: code * 60, program: program * 60 };
    Usual {
        tasks: [(Some(Level::Medium), took(10, 2)), (Some(Level::Simple), took(4, 1))].into(),
        review: Some(6 * 60),
        run: Some(8 * 60),
    }
}

fn step(name: StepName, state: State) -> Step {
    Step { name, state, from: None, to: None, time: Clock::default() }
}

struct World {
    queue: Queue,
    forest: Forest,
    how: How,
    usual: Usual,
    spent: HashMap<String, Spent>,
    until: HashMap<String, Timestamp>,
    ending: Vec<Step>,
    stood: Option<Timestamp>,
}

impl World {
    fn new(parallel: u8, tasks: &[Value]) -> Self {
        let ending = [StepName::Review, StepName::Run, StepName::Base].map(|name| step(name, State::Ahead));
        Self {
            queue: Queue::new(Target::Epic("e".into()), t(0)),
            forest: forest(tasks),
            how: how(parallel),
            usual: usual(),
            spent: HashMap::new(),
            until: HashMap::new(),
            ending: ending.into(),
            stood: None,
        }
    }

    /// Агент пишет код задачи с минуты `since` на месте `place`.
    fn codes(mut self, id: &str, place: usize, since: i64) -> Self {
        self.queue.jobs.push(job(id));
        let code = Clock { secs: 0, since: Some(t(since)) };
        self.spent.insert(id.into(), Spent { place: Some(place), code, ..Spent::default() });
        self
    }

    fn asks(mut self, id: &str, since: i64) -> Self {
        let why = Why::Question { text: "Сразу?".into() };
        self.queue.parked.push(Parked {
            issue: id.into(),
            session: Some(format!("s{id}")),
            since: t(since),
            why,
            words: Words::GoOn,
        });
        let code = Clock { secs: 7 * 60, since: None };
        self.spent.insert(id.into(), Spent { place: None, code, ..Spent::default() });
        self
    }

    fn at(&self, now: i64) -> Forecast {
        let given = Given {
            queue: &self.queue,
            forest: &self.forest,
            how: &self.how,
            usual: &self.usual,
            spent: self.spent.clone(),
            until: self.until.clone(),
            ending: self.ending.clone(),
            places: 0,
            stood: self.stood,
            now: t(now),
            zone: TimeZone::UTC,
        };
        forecast::of(&given).unwrap()
    }
}

fn minute(m: Moment, now: i64) -> i64 {
    m.on(t(now)).duration_since(t(0)).as_mins()
}

fn name(what: &What) -> String {
    match what {
        What::Task(id) => id.clone(),
        What::Stage(stage) => format!("{stage:?}"),
    }
}

/// Отрезки каждого места: чей, кто занят и с какой по какую минуту.
fn places(f: &Forecast, now: i64) -> Vec<Vec<(String, Who, i64, i64)>> {
    let said = |s: &forecast::Ahead| (name(&s.what), s.kind, minute(s.from, now), minute(s.to, now));
    f.places.iter().map(|place| place.iter().map(said).collect()).collect()
}

fn person(f: &Forecast, now: i64) -> Vec<(String, Stop, i64, i64)> {
    f.person.iter().map(|n| (name(&n.what), n.stop, minute(n.from, now), minute(n.to, now))).collect()
}

fn agent(id: &str, from: i64, to: i64) -> (String, Who, i64, i64) {
    (id.into(), Who::Agent, from, to)
}

fn program(id: &str, from: i64, to: i64) -> (String, Who, i64, i64) {
    (id.into(), Who::Program, from, to)
}

const MEDIUM: &[&str] = &["complexity:medium"];
const SIMPLE: &[&str] = &["complexity:simple"];

#[test]
fn two_places_take_tasks_in_order_and_a_linked_one_waits_for_its_blocker() {
    let tasks = [
        task("e.1", MEDIUM, &[], ""),
        task("e.2", MEDIUM, &["e.1"], ""),
        task("e.3", SIMPLE, &[], ""),
        task("e.4", SIMPLE, &[], ""),
    ];
    // e.1 пишет код с 25-й минуты; e.2 ждёт её, поэтому второе место берут e.3 и за ней e.4.
    let f = World::new(2, &tasks).codes("e.1", 0, 25).at(NOW);

    assert_eq!(
        places(&f, NOW),
        [
            vec![
                agent("e.1", 30, 35),
                program("e.1", 35, 37),
                agent("e.2", 37, 47),
                program("e.2", 47, 49),
                agent("Review", 49, 55),
                program("Run", 55, 63),
            ],
            vec![agent("e.3", 30, 34), program("e.3", 34, 35), agent("e.4", 35, 39), program("e.4", 39, 40)],
        ]
    );
    assert_eq!(person(&f, NOW), []);
    assert_eq!((f.end.map(|end| minute(end, NOW)), f.rough), (Some(63), false));
}

#[test]
fn tasks_that_change_the_same_file_do_not_go_together() {
    let tasks = [task("e.1", MEDIUM, &[], "src/pay.rs"), task("e.2", SIMPLE, &[], "src/pay.rs")];

    let two = World::new(2, &tasks).at(NOW);

    let starts = |f: &Forecast| {
        let all = places(f, NOW).concat().into_iter().filter(|s| s.1 == Who::Agent);
        all.map(|s| (s.0, s.2)).collect::<Vec<_>>()
    };
    assert_eq!(starts(&two)[..2], [("e.1".into(), 30), ("e.2".into(), 42)]);
    let apart = World::new(2, &[tasks[0].clone(), task("e.2", SIMPLE, &[], "src/mail.rs")]).at(NOW);
    assert!(starts(&apart).contains(&("e.2".into(), 30)));
}

#[test]
fn without_past_tasks_of_the_level_the_usual_time_is_marked_as_rough() {
    let tasks = [task("e.1", MEDIUM, &[], ""), task("e.2", &["complexity:hard"], &[], "")];
    let world = World::new(1, &tasks);

    let f = world.at(NOW);

    let rough = |id: &str| {
        let mut own = f.places[0].iter().filter(|s| name(&s.what) == id);
        own.next().map(|s| (s.rough, own.all(|o| o.rough == s.rough))).unwrap()
    };
    assert_eq!((rough("e.1"), rough("e.2"), f.rough), ((false, true), (true, true), true));
    assert!(places(&f, NOW)[0].contains(&agent("e.2", 42, 51)), "{:?}", places(&f, NOW));

    let blank = World { usual: Usual::default(), ..world }.at(NOW);
    assert!(blank.places[0].iter().all(|s| s.rough) && blank.end.is_some());
}

#[test]
fn a_question_the_risky_code_and_a_merge_by_hand_need_the_person() {
    let tasks = [task("e.1", MEDIUM, &[], ""), task("e.2", &["complexity:simple", "risk:high"], &[], "")];
    // e.1 спросила на 28-й минуте: ответ ждём до 38-й, а e.2 тем временем занимает место.
    let mut world = World::new(1, &tasks).asks("e.1", 28);

    let f = world.at(NOW);

    let answer = ("e.1".to_owned(), Stop::Answer, 30, 38);
    assert_eq!(person(&f, NOW), [answer.clone(), ("Merge".into(), Stop::Read, 57, 67)]);
    // Семь минут кода из десяти уже позади.
    assert_eq!(
        places(&f, NOW)[0][..4],
        [agent("e.2", 30, 34), program("e.2", 34, 35), agent("e.1", 38, 41), program("e.1", 41, 43)]
    );
    assert_eq!(f.end.map(|end| minute(end, NOW)), Some(67));

    // Вливают руками: рискованное читают тогда же, второй остановки нет.
    world.how.flow = Flow { land: Land::Ask, ..Flow::default() };
    assert_eq!(person(&world.at(NOW), NOW), [answer.clone(), ("Merge".into(), Stop::Land, 57, 67)]);
    // Очереди велели решать самой: о риске она только скажет.
    (world.how.flow, world.how.accept_changes) = (Flow::default(), true);
    assert_eq!(person(&world.at(NOW), NOW), [answer]);
}

#[test]
fn asked_before_every_task_the_person_stands_before_each() {
    let bare = json!({"id": "e.3", "title": "Без критериев", "status": "open", "created_at": t(0), "parent": "e"});
    let mut world = World::new(1, &[task("e.1", SIMPLE, &[], ""), task("e.2", SIMPLE, &[], ""), bare]);

    // О задаче, где не сказано, что значит «готово», спросят и без `queue.ask`.
    assert_eq!(person(&world.at(NOW), NOW), [("e.3".into(), Stop::Criteria, 40, 50)]);

    world.how.ask = true;
    (world.queue.pause, world.stood) = (Some(Pause::Ask { issue: "e.1".into() }), Some(t(25)));
    let f = world.at(NOW);
    assert_eq!(person(&f, NOW)[..2], [("e.1".into(), Stop::Start, 30, 35), ("e.2".into(), Stop::Start, 40, 50)]);
    assert_eq!(places(&f, NOW)[0][0], agent("e.1", 35, 39));
}

#[test]
fn what_nobody_can_time_leaves_the_end_unknown() {
    let end = |world: &World| world.at(NOW).end;
    let tasks = [task("e.1", SIMPLE, &[], ""), task("e.2", SIMPLE, &["чужая"], "")];
    let blocked = World::new(1, &tasks);
    assert_eq!((end(&blocked), places(&blocked.at(NOW), NOW)[0].len()), (None, 2), "e.1 всё равно пойдёт");

    // Человек поставил на паузу: начатое закончат, а когда он продолжит, неизвестно.
    let mut paused = World::new(1, &[tasks[0].clone(), task("e.3", SIMPLE, &[], "")]).codes("e.1", 0, 29);
    paused.queue.pause = Some(Pause::User);
    assert_eq!(
        (end(&paused), places(&paused.at(NOW), NOW)),
        (None, vec![vec![agent("e.1", 30, 33), program("e.1", 33, 34),]])
    );
}

#[test]
fn with_ahead_the_next_task_starts_while_the_first_is_checked() {
    let mut world = World::new(1, &[task("e.1", MEDIUM, &[], ""), task("e.2", SIMPLE, &[], "")]);
    world.how.ahead = true;

    let f = world.at(NOW);

    // Место агента одно, а полос две: проверка и код идут одновременно.
    assert_eq!(places(&f, NOW)[0][..2], [agent("e.1", 30, 40), program("e.1", 40, 42)]);
    assert_eq!(places(&f, NOW)[1], [agent("e.2", 40, 44), program("e.2", 44, 45)]);
}

#[test]
fn a_task_waits_for_its_limit_and_a_late_one_moves_the_rest_with_the_clock() {
    let tasks = [task("e.1", SIMPLE, &[], ""), task("e.2", SIMPLE, &[], "")];
    let mut limited = World::new(1, &tasks[..1]);
    limited.until.insert("e.1".into(), t(60));
    assert_eq!(places(&limited.at(NOW), NOW)[0][0], agent("e.1", 60, 64));

    // Обычные 4 минуты кода e.1 прошли: конец — «сейчас», и сдвигает его страница, а не новый прогноз.
    let late = World::new(1, &tasks).codes("e.1", 0, 10);
    let f = late.at(NOW);
    assert_eq!(f, late.at(NOW + 20));
    for now in [NOW, NOW + 20] {
        assert_eq!(places(&f, now)[0][1..3], [program("e.1", now, now + 1), agent("e.2", now + 1, now + 5)]);
    }
}

#[test]
fn the_end_of_the_epic_goes_on_from_the_stage_it_is_in() {
    let mut world = World::new(1, &[]);
    let mut closed = task("e.1", &["complexity:simple", "risk:high"], &[], "");
    closed["status"] = "closed".into();
    world.forest = forest(&[closed]);
    let mut run = step(StepName::Run, State::Now);
    run.time.since = Some(t(26));
    world.ending = vec![step(StepName::Review, State::Done), run, step(StepName::Base, State::Ahead)];

    let f = world.at(NOW);
    assert_eq!(places(&f, NOW), [vec![program("Run", 30, 34)]]);
    assert_eq!(person(&f, NOW), [("Merge".into(), Stop::Read, 34, 44)]);

    // Дошли до слияния и ждут человека: второй раз не спросят.
    (world.queue.pause, world.stood) = (Some(Pause::Whole { error: "прочтите".into() }), Some(t(27)));
    world.ending = vec![step(StepName::Run, State::Done), step(StepName::Base, State::You)];
    let f = world.at(NOW);
    assert_eq!(person(&f, NOW), [("Merge".into(), Stop::Answer, 30, 37)]);
    assert_eq!((places(&f, NOW), f.end.map(|end| minute(end, NOW))), (vec![vec![]], Some(37)));
    assert_eq!(f.person[0].what, What::Stage(Stage::Merge));

    // Пока ждали, в эпике открыли задачу: сначала ответ, потом она и весь конец заново.
    world.forest = forest(&[task("e.2", SIMPLE, &[], "")]);
    let f = world.at(NOW);
    assert_eq!(person(&f, NOW), [("Merge".into(), Stop::Answer, 30, 37)]);
    assert_eq!(places(&f, NOW), [vec![agent("e.2", 37, 41), program("e.2", 41, 42), program("Run", 42, 50)]]);
}

#[test]
fn a_task_of_the_person_holds_those_that_wait_for_it() {
    let tasks = [task("e.1", &["complexity:simple", "ready-for-human"], &[], ""), task("e.2", SIMPLE, &["e.1"], "")];

    let f = World::new(1, &tasks).at(NOW);

    assert_eq!(person(&f, NOW), [("e.1".into(), Stop::Own, 30, 35)]);
    assert_eq!((places(&f, NOW)[0][0].clone(), f.rough), (agent("e.2", 35, 39), true));
}

#[test]
fn a_question_in_the_session_holds_its_place_until_the_answer() {
    let mut world = World::new(1, &[task("e.1", MEDIUM, &[], "")]).codes("e.1", 0, 10);
    let code = Clock { secs: 4 * 60, since: None };
    world.spent.insert("e.1".into(), Spent { place: Some(0), code, asks: Some(t(26)), ..Spent::default() });

    let f = world.at(NOW);

    // Ответ до 36-й, потом шесть минут кода из десяти.
    assert_eq!(person(&f, NOW), [("e.1".into(), Stop::Answer, 30, 36)]);
    assert_eq!(places(&f, NOW)[0][..2], [agent("e.1", 30, 42), program("e.1", 42, 44)]);
}

#[test]
fn a_task_with_a_stop_waits_for_the_person_before_its_merge() {
    let tasks = [task("e.1", &["complexity:medium", "stop:merge"], &[], ""), task("e.2", MEDIUM, &["e.1"], "")];

    let f = World::new(2, &tasks).at(NOW);

    // Код и проверки e.1 — до 42-й, десять минут на человека; зависимая начинает после него.
    assert_eq!(person(&f, NOW), [("e.1".to_owned(), Stop::Read, 42, 52)]);
    assert_eq!(places(&f, NOW)[0][2], agent("e.2", 52, 62));
}

#[test]
fn a_queue_set_for_later_is_drawn_from_its_time() {
    let mut world = World::new(1, &[task("e.1", MEDIUM, &[], "")]);
    world.queue.begin = Some(t(NOW + 60));

    assert_eq!(places(&world.at(NOW), NOW)[0][..2], [agent("e.1", 90, 100), program("e.1", 100, 102)]);
}

/// Средние встают перед проверкой и приёмкой.
fn looked_at(mut world: World) -> World {
    let rule = Rule { check: true, accept: true, ..Rule::default() };
    world.how.rules.set(Kind::Medium, rule);
    world
}

#[test]
fn a_stop_before_the_check_frees_the_place_while_the_person_looks() {
    let f = looked_at(World::new(1, &[task("e.1", MEDIUM, &[], ""), task("e.2", SIMPLE, &[], "")])).at(NOW);

    // Код e.1 до 40-й, десять минут на человека; место за это время берёт e.2, проверка идёт после.
    let waits = [("e.1".to_owned(), Stop::Check, 40, 50), ("e.1".to_owned(), Stop::Accept, 52, 62)];
    assert_eq!(person(&f, NOW), waits);
    let one = [agent("e.1", 30, 40), agent("e.2", 40, 44), program("e.2", 44, 45), program("e.1", 50, 52)];
    assert_eq!(places(&f, NOW)[0][..4], one);
}

#[test]
fn a_started_task_stops_where_it_has_not_been_yet() {
    let coding = looked_at(World::new(1, &[task("e.1", MEDIUM, &[], "")]).codes("e.1", 0, 24)).at(NOW);
    let waits = [("e.1".to_owned(), Stop::Check, 34, 44), ("e.1".to_owned(), Stop::Accept, 46, 56)];
    assert_eq!(person(&coding, NOW), waits);

    // Стоит перед проверкой: человек отвечает, дальше проверка и следующая остановка.
    let mut world = looked_at(World::new(1, &[task("e.1", MEDIUM, &[], "")]));
    let flaw = Flaw::Held { mark: "c1".into(), before: Before::Check };
    let why = Why::Check { flaw, repeated: false };
    world.queue.parked.push(Parked { issue: "e.1".into(), session: None, since: t(NOW), why, words: Words::GoOn });
    world.spent.insert("e.1".into(), Spent { handed: true, ..Spent::default() });
    let stops = person(&world.at(NOW), NOW).into_iter().map(|(_, stop, ..)| stop).collect::<Vec<_>>();
    assert_eq!(stops, [Stop::Answer, Stop::Accept]);
}

/// Человек на месте с 08 до 23 часов; часы прогноза в тестах — UTC, минута 0 — это 09:00.
fn nights(mut world: World) -> World {
    world.how.habits.present = "8-23".parse().unwrap();
    world
}

fn risk_rule(world: &mut World, kind: Kind) {
    world.how.rules.set(kind, Rule { merge: true, ..Rule::default() });
}

#[test]
fn a_stop_at_night_waits_for_the_morning_and_deciding_alone_lifts_it() {
    let tasks = [task("e.1", MEDIUM, &[], "")];
    let mut world = nights(World::new(1, &tasks));
    risk_rule(&mut world, Kind::Medium);
    // 23:30: код 10 минут и проверки 2, остановка в 23:42, ответ — после 08:00.
    let night = 14 * 60 + 30;
    world.queue.begin = Some(t(night));

    let waits = world.at(NOW);
    let read = waits.person.iter().find(|n| n.stop == Stop::Read).unwrap();
    assert_eq!(
        (minute(read.from, NOW), minute(read.to, NOW), read.waits),
        (night + 12, 23 * 60 + 10, Some(t(23 * 60)))
    );

    world.queue.alone = true;
    let alone = world.at(NOW);
    assert_eq!(person(&alone, NOW), []);
    assert!(alone.end.unwrap().on(t(NOW)) < waits.end.unwrap().on(t(NOW)));

    // Днём та же остановка стоит и при «решать самой».
    world.queue.begin = None;
    assert_eq!(world.at(NOW).person.len(), 1);
}

#[test]
fn deciding_alone_keeps_the_stops_of_money_database_and_the_tasks_own_mode() {
    let night = 14 * 60 + 30;
    let cases = [
        task("e.1", &["complexity:medium", "risk:high"], &[], ""),
        task("e.1", MEDIUM, &[], "db/migrations/1.sql"),
        task("e.1", &["complexity:medium", "stop:merge"], &[], ""),
    ];
    for one in cases {
        let mut world = nights(World::new(1, std::slice::from_ref(&one)));
        risk_rule(&mut world, Kind::Medium);
        (world.queue.begin, world.queue.alone) = (Some(t(night)), true);

        let f = world.at(NOW);

        let read = f.person.iter().filter(|n| n.what == What::Task("e.1".into()));
        assert_eq!(read.map(|n| n.stop).collect::<Vec<_>>(), [Stop::Read], "{one}");
    }
}

#[test]
fn a_new_task_is_not_taken_outside_the_queue_hours() {
    let tasks = [task("e.1", MEDIUM, &[], "")];
    let mut world = World::new(1, &tasks);
    // Минута 30 — 09:30, очередь берёт задачи с 10 часов.
    world.how.hours = "10-23".parse().unwrap();

    let f = world.at(NOW);

    assert_eq!(places(&f, NOW)[0][0], agent("e.1", 60, 70));
}

/// Остановки из файла проекта человек своей кнопкой не снимает.
#[test]
fn deciding_alone_keeps_the_stops_the_project_asks_for() {
    let t = json!({"id": "a", "title": "a", "status": "open"});
    let is: Issue = serde_json::from_value(t).unwrap();
    let merge = |kind| {
        let mut rules = Rules::default();
        rules.set(kind, Rule { merge: true, ..Rule::default() });
        rules
    };
    let (all, project) = (merge(Kind::Medium), merge(Kind::Medium));
    let held = |kept: &Rules| {
        let (always, rules) = kinds::unattended(&is, true, &all, kept, None, &Touched::default());
        kinds::before(Before::Merge, &is, always, rules, None, &Touched::default())
    };
    assert!(held(&project));
    assert!(!held(&Rules::default()), "свои остановки и «всегда» сняты");
}
