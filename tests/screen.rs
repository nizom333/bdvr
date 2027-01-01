//! Экран на готовом снимке: что видно и что делают клавиши.

use bdvr::board::{Delay, Event, Reason, Run, Total};
use bdvr::claude::Agent;
use bdvr::digest::{Past, Read};
use bdvr::engine::{Job, Parked, Pause, Queue, Raise, Why, Words};
use bdvr::finish::Flaw;
use bdvr::forest::{Forest, Target};
use bdvr::journal::{Journal, Paid, Spend};
use bdvr::list::{By, Filter, Fold};
use bdvr::machine::Strain;
use bdvr::model::{Issue, Status};
use bdvr::pace::{Limits, Span, Window};
use bdvr::pane::picture::Picture;
use bdvr::prefs::saved;
use bdvr::rate::Level;
use bdvr::screen::{Action, Shot, Tab, Ui, draw};
use bdvr::settings::{Layer, Origin, TABLE, Value, find, layer};
use bdvr::spans::{Mark, Phase};
use bdvr::summary::Typical;
use bdvr::words;
use jiff::{SignedDuration, Timestamp};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::style::{Color, Modifier};
use serde_json::json;

fn t(mins: i64) -> Timestamp {
    "2026-12-20T09:00:00Z".parse::<Timestamp>().unwrap() + SignedDuration::from_mins(mins)
}

/// a делает агент, b спрашивает, c можно брать, d ждёт c, e — для человека, f убрана, g сделана.
fn shot() -> Shot {
    let task = |id: &str, status: &str, labels: &[&str], deps: serde_json::Value| {
        json!({"id": id, "title": format!("Задача {id}"), "status": status, "labels": labels, "dependencies": deps,
               "created_at": t(0), "description": format!("## Что сделать\nОписание {id}")})
    };
    let on_c = json!([{"issue_id": "d", "depends_on_id": "c", "type": "blocks"}]);
    let all = json!([
        task("a", "in_progress", &[], json!([])),
        task("b", "in_progress", &[], json!([])),
        task("c", "open", &[], json!([])),
        task("d", "open", &[], on_c),
        task("e", "open", &["ready-for-human"], json!([])),
        task("f", "open", &[], json!([])),
        task("g", "closed", &[], json!([])),
    ]);
    let mut q = Queue::new(Target::Project, t(0));
    q.jobs.push(Job { issue: "a".into(), session: Some("sa".into()), since: t(1), stopped: false, words: Words::GoOn });
    q.parked.push(parked("b", Why::Question { text: "Синий или зелёный?\nСоветую синий".into() }));
    q.dropped.insert("f".into());
    q.done.push("g".into());
    let total = Total {
        model: "claude-opus-5-5".into(),
        calls: 48,
        spend: Spend { micros: 3_400_000, read: 1_400_000, ..Spend::default() },
        report: "## Changed\nГотово".into(),
        ..Total::default()
    };
    Shot {
        now: t(30),
        today: t(0),
        running: true,
        forest: Some(Forest::new(serde_json::from_value(all).unwrap())),
        agents: vec![Agent {
            id: "sa".into(), name: "a Задача".into(), state: "working".into(), ..Agent::default()
        }],
        events: vec![
            Event { at: t(1), issue: Some("a".into()), text: "сессия sa запущена".into() },
            Event {
                at: t(5), issue: Some("b".into()), text: "спрашивает: Синий?\n  ответить: bdvr answer b".into()
            },
        ],
        runs: vec![Run { session: "sg".into(), issue: "g".into(), started: t(2), ended: Some(t(9)), total }],
        limits: Some((
            t(29),
            Limits(vec![Window { span: Span::Week, model: None, used: 30.0, resets: t(60 * 24 * 6) }]),
        )),
        queue: Some(q),
        ..Shot::default()
    }
}

fn parked(issue: &str, why: Why) -> Parked {
    Parked { issue: issue.into(), session: Some(format!("s{issue}")), since: t(5), why, words: Words::GoOn }
}

fn seen_at(shot: &Shot, ui: &mut Ui, width: u16, height: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|f| draw(f, shot, ui)).unwrap();
    let buffer = terminal.backend().buffer();
    let lines = buffer.content().chunks(usize::from(width));
    lines.map(|l| l.iter().map(|c| c.symbol()).collect::<String>() + "\n").collect()
}

fn seen(shot: &Shot, ui: &mut Ui) -> String {
    seen_at(shot, ui, 140, 40)
}

/// Список и карточка рядом: без верхней строки и низа экрана.
fn halves(screen: &str) -> (String, String) {
    let framed = screen.lines().skip_while(|l| !l.starts_with('╭')).take_while(|l| l.starts_with(['╭', '│', '╰']));
    let framed: Vec<Vec<char>> = framed.map(|l| l.chars().collect()).collect();
    let at = framed[0].iter().rposition(|c| matches!(c, '╭' | '┏')).unwrap();
    let half = |cells: &[char]| cells.iter().collect::<String>();
    let (list, card): (Vec<_>, Vec<_>) = framed.iter().map(|l| (half(&l[..at]), half(&l[at..]))).unzip();
    (list.join("\n"), card.join("\n"))
}

fn on(issue: &str) -> Ui {
    Ui { selected: Some(issue.into()), ..Ui::default() }
}

/// Курсор на `issue` в виде по этапам: там у этапа есть своя строка.
fn by_specs(issue: &str) -> Ui {
    Ui { view: Fold { by: By::Specs, ..Fold::default() }, ..on(issue) }
}

/// Карточка на весь экран: слова в ней не разорваны переносом.
fn card(shot: &Shot, issue: &str) -> String {
    seen(shot, &mut Ui { whole: true, ..on(issue) })
}

/// Строка `number` считая от верхней рамки: над ней метка и ход очереди.
fn framed(screen: &str, number: usize) -> &str {
    screen.lines().skip_while(|l| !l.starts_with('╭')).nth(number).unwrap()
}

fn line(screen: &str, number: usize) -> &str {
    screen.lines().nth(number).unwrap().trim_end()
}

fn of(tasks: serde_json::Value) -> Option<Forest> {
    Some(Forest::new(serde_json::from_value(tasks).unwrap()))
}

fn press(ui: &mut Ui, shot: &Shot, c: char) -> Option<Action> {
    ui.press(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE), shot)
}

/// Очередь из десяти задач, как на рисунке: `done` сделаны, одна спрашивает, две идут, остальные не начаты.
fn queue_of(all: usize, done: usize) -> Shot {
    let task = |n: usize| {
        let status = if n < done {
            "closed"
        } else if n < done + 3 {
            "in_progress"
        } else {
            "open"
        };
        json!({"id": format!("t{n:03}"), "title": format!("Задача {n}"), "status": status, "created_at": t(n as i64)})
    };
    let mut q = Queue::new(Target::Project, t(0));
    q.done.extend((0..done).map(|n| format!("t{n:03}")));
    for n in done + 1..done + 3 {
        let issue = format!("t{n:03}");
        q.jobs.push(Job { issue, session: None, since: t(1), stopped: false, words: Words::GoOn });
    }
    q.parked.push(parked(&format!("t{done:03}"), Why::Question { text: "Какую?".into() }));
    Shot {
        project: "магазин".into(),
        now: t(30),
        running: true,
        forest: of(serde_json::Value::Array((0..all).map(task).collect())),
        queue: Some(q),
        ..Shot::default()
    }
}

#[test]
fn the_card_says_that_the_stronger_model_took_over() {
    let mut shot = shot();
    let raise = Raise { level: Level::Hard, from: "sa".into(), tried: vec![] };
    shot.queue.as_mut().unwrap().raised.insert("a".into(), raise);
    let card = card(&shot, "a");
    assert!(card.contains("sonnet не справился, дальше opus"), "{card}");
}

#[test]
fn the_card_of_a_raised_task_names_the_model_and_effort_it_is_run_with() {
    let task = json!([{"id": "a", "title": "Задача", "status": "in_progress", "labels": ["complexity:simple"],
                       "created_at": t(0)}]);
    let mut shot = Shot { forest: of(task), ..shot() };
    shot.settled.picks.models = ["haiku", "sonnet", "opus"].map(String::from);
    shot.settled.picks.effort = ["low", "medium", "high"].map(String::from);
    let raise = Raise { level: Level::Medium, from: "sa".into(), tried: vec![] };
    shot.queue.as_mut().unwrap().raised.insert("a".into(), raise.clone());
    // Новая сессия ещё не началась: на доске и в задаче только прежняя.
    let former = Total { model: "claude-haiku-5-5".into(), ..Total::default() };
    shot.runs = vec![Run { session: "sa".into(), issue: "a".into(), started: t(1), ended: None, total: former }];
    let card = |shot: &Shot| self::card(shot, "a");
    let seen = card(&shot);
    assert!(seen.contains("модель sonnet, усилие medium") && !seen.contains("модель haiku"), "{seen}");
    // Новая идёт и уже названа.
    shot.queue.as_mut().unwrap().jobs[0].session = Some("sb".into());
    let now = Total { model: "claude-sonnet-5-6".into(), ..Total::default() };
    shot.runs.push(Run { session: "sb".into(), issue: "a".into(), started: t(2), ended: None, total: now });
    let seen = card(&shot);
    assert!(seen.contains("модель sonnet") && seen.contains("усилие medium"), "{seen}");
    // Очередь забыта, а подъём помнят.
    shot.queue = None;
    shot.raised.insert("a".into(), raise);
    let seen = card(&shot);
    assert!(seen.contains("модель sonnet, усилие medium"), "{seen}");
    // Метку после подъёма поставили выше: подъём её не понижает.
    let harder = json!([{"id": "a", "title": "Задача", "status": "open", "labels": ["complexity:hard"],
                         "created_at": t(0)}]);
    shot.forest = of(harder);
    let seen = card(&shot);
    assert!(seen.contains("модель opus, усилие high"), "{seen}");
}

#[test]
fn the_badge_says_whether_a_person_is_needed() {
    let mut shot = Shot { project: "магазин".into(), ..shot() };
    let top = |shot: &Shot| line(&seen_at(shot, &mut Ui::default(), 80, 24), 0).to_owned();
    assert!(top(&shot).starts_with("  Нужен ваш ответ ") && top(&shot).ends_with(" магазин"), "{}", top(&shot));
    shot.queue.as_mut().unwrap().parked.push(parked("c", Why::Ended));
    assert!(top(&shot).contains("Нужны вы: 2"), "{}", top(&shot));
    // Человек нужнее, чем «стоит».
    shot.queue.as_mut().unwrap().pause = Some(Pause::User);
    shot.running = false;
    assert!(top(&shot).contains("Нужны вы: 2"), "{}", top(&shot));

    shot.queue.as_mut().unwrap().parked.clear();
    shot.queue.as_mut().unwrap().jobs.clear();
    shot.running = true;
    shot.stood = Some(t(21));
    assert!(top(&shot).contains("Очередь стоит 9 минут"), "{}", top(&shot));
    shot.queue.as_mut().unwrap().pause = None;
    assert!(top(&shot).contains("Всё идёт само"), "{}", top(&shot));
    shot.running = false;
    assert!(top(&shot).contains("Очередь стоит "), "{}", top(&shot));
    shot.queue = None;
    assert!(top(&shot).contains("Очередь не запущена"), "{}", top(&shot));

    let mut done = queue_of(10, 10);
    done.queue.as_mut().unwrap().jobs.clear();
    done.queue.as_mut().unwrap().parked.clear();
    assert!(top(&done).contains("Готово: 10 из 10"), "{}", top(&done));
    // Все задачи сделаны, а очередь без человека дальше не пойдёт: это не «Готово».
    done.running = false;
    assert!(top(&done).contains("Очередь стоит "), "{}", top(&done));
    done.running = true;
    for pause in [Pause::Whole { error: "нет Docker".into() }, Pause::Unmerged { issue: "a".into() }] {
        done.queue.as_mut().unwrap().pause = Some(pause);
        assert!(top(&done).contains("Очередь стоит"), "{}", top(&done));
        let tiny = seen_at(&done, &mut Ui::default(), 30, 8);
        assert!(tiny.contains("очередь стоит"), "{tiny}");
    }
    // Название очереди — эпик или группа, по которым она идёт.
    let mut epic = queue_of(3, 0);
    epic.forest = of(json!([
        {"id": "e", "title": "Оплата по частям", "issue_type": "epic", "status": "open"},
        {"id": "e.1", "title": "Скидка", "status": "open", "parent": "e"}
    ]));
    epic.queue = Some(Queue::new(Target::Epic("e".into()), t(0)));
    assert!(top(&epic).ends_with(" магазин"), "{}", top(&epic));
    let under = |width| line(&seen_at(&epic, &mut Ui::default(), width, 24), 1).to_owned();
    assert!(under(100).starts_with(" Очередь Оплата по частям · 0 из 1 готово "), "{}", under(100));
    assert!(under(100).ends_with("вся очередь: 0 с · 0 токенов"), "{}", under(100));
    // Тесно — сокращается название, а счёт и расход остаются.
    let tight = under(70);
    assert!(tight.contains("… · 0 из 1 готово ") && tight.ends_with("вся очередь: 0 с · 0 токенов"), "{tight}");
}

/// Полоска очереди — третья строка: сколько знаков у готового, не прошедшего, ждущего вас, идущего и остального.
fn shares(shot: &Shot, width: u16, height: u16) -> [usize; 5] {
    let screen = seen_at(shot, &mut Ui::default(), width, height);
    let bar = line(&screen, 2).strip_prefix(' ').unwrap();
    let parts = ['█', '✗', '◆', '▓', '░'];
    let out = parts.map(|part| bar.chars().filter(|c| *c == part).count());
    let ordered: String = parts.iter().zip(out).map(|(part, n)| part.to_string().repeat(n)).collect();
    assert_eq!(bar, ordered, "{screen}");
    assert_eq!(out.iter().sum::<usize>(), usize::from(width) - 2, "{screen}");
    out
}

#[test]
fn a_bar_shows_how_much_of_the_queue_is_done() {
    assert_eq!(shares(&queue_of(10, 5), 82, 24), [40, 0, 8, 16, 16]);
    // Не прошедшая проверку — своя доля, а не вопрос.
    let mut shot = queue_of(10, 5);
    shot.queue.as_mut().unwrap().parked.push(parked("t008", Why::Ended));
    assert_eq!(shares(&shot, 82, 24), [40, 8, 8, 16, 8]);
    // Одна задача из тысячи не пропадает, при любой ширине.
    let mut many = queue_of(1000, 995);
    many.queue.as_mut().unwrap().parked.push(parked("t999", Why::Ended));
    for width in [40, 80, 200] {
        assert!(shares(&many, width, 24).iter().all(|n| *n > 0), "{:?}", shares(&many, width, 24));
    }
    let done = shares(&queue_of(140, 140 - 3), 80, 24);
    assert!(done[0] > 70 && done[2] > 0 && done[3] > 0 && done[4] == 0, "{done:?}");
}

#[test]
fn the_line_above_the_bar_names_the_queue_its_time_and_tokens() {
    let shot = shot();
    let at = |shot: &Shot, width, height, n| line(&seen_at(shot, &mut Ui::default(), width, height), n).to_owned();
    let above = at(&shot, 80, 24, 1);
    assert!(above.starts_with(" Очередь · 1 из 5 готово "), "{above}");
    assert!(above.ends_with(" вся очередь: 7 мин · 1,4 млн токенов"), "{above}");
    // Личное дело и убранная задача долей не имеют: пять задач по равной пятой.
    assert_eq!(shares(&shot, 82, 24), [16, 0, 16, 16, 32]);
    // Узко — слова «вся очередь» уступают числам.
    let narrow = at(&shot, 52, 24, 1);
    assert!(narrow.ends_with("  7 мин · 1,4 млн токенов") && !narrow.contains("вся"), "{narrow}");
    // Низкое окно теряет сначала полоску, потом строку над ней.
    assert!(at(&shot, 80, 15, 3).starts_with('╭') && at(&shot, 80, 15, 1).contains("1 из 5 готово"));
    assert!(at(&shot, 80, 12, 2).starts_with('╭'));
    assert!(at(&shot, 80, 29, 4).starts_with('╭'), "верх не выше трёх строк и строки фильтров");
    let free = Shot { queue: None, running: false, ..shot };
    assert_eq!(at(&free, 80, 24, 1), " 2 задачи готовы к запуску");
    assert!(at(&free, 80, 24, 3).starts_with('╭'));
}

#[test]
fn a_task_that_needs_a_person_says_in_its_card_how_to_decide_it() {
    let mut shot = shot();
    let has = |shot: &Shot, id, said: &[&str]| {
        let card = card(shot, id);
        for said in said {
            assert!(card.contains(said), "{said}: {card}");
        }
    };
    has(&shot, "b", &["● Синий или зелёный?", " Enter  Ответить"]);
    has(&shot, "e", &["◇ Сделайте сами и закройте", " Enter  Сделано, закрыть задачу"]);
    shot.queue.as_mut().unwrap().parked = vec![parked("b", Why::Ended)];
    has(&shot, "b", &[" r  Вернуть в работу"]);
    // Готовая работа ждёт согласия, а не слов агенту.
    let flaw = Flaw::TestsCut { tests: vec!["tests/b: файл удалён".into()], free: true };
    shot.queue.as_mut().unwrap().parked = vec![parked("b", Why::Check { flaw, repeated: false })];
    has(&shot, "b", &[" r  Согласиться"]);
    (shot.agents[0].state, shot.agents[0].waiting_for) = ("blocked".into(), "permission".into());
    has(&shot, "a", &["Просит разрешения", " Enter  Открыть сессию агента"]);
}

#[test]
fn the_card_of_a_task_waiting_for_permission_shows_the_call() {
    let dir = tempfile::TempDir::new().unwrap();
    let at = dir.path().join("projects/p");
    std::fs::create_dir_all(&at).unwrap();
    let calls = |id: &str, name: &str, input: serde_json::Value| {
        let message = json!({"content": [{"type": "tool_use", "id": id, "name": name, "input": input}]});
        json!({"type": "assistant", "timestamp": t(1), "message": message}).to_string() + "\n"
    };
    let long = format!("git push\n\torigin {}", "x".repeat(300));
    let lines = calls("c1", "Read", json!({"file_path": "/a"})) + &calls("c2", "Bash", json!({"command": long}));
    std::fs::write(at.join("full.jsonl"), lines).unwrap();
    let mut journal = Journal::default();
    journal.read(dir.path(), "full");
    let mut shot = shot();
    shot.queue.as_mut().unwrap().parked = vec![parked("b", Why::Dialog)];
    shot.journals.insert("sb".into(), journal.clone());
    let seen = card(&shot, "b");
    assert!(seen.contains("хочет выполнить — Bash: git push origin") && seen.contains("xxx…"), "{seen}");
    // Пока очередь не отложила задачу, карточка уже говорит, что сессия просит разрешения.
    (shot.agents[0].state, shot.agents[0].waiting_for) = ("blocked".into(), "permission".into());
    shot.journals.insert("sa".into(), journal);
    assert!(card(&shot, "a").contains("хочет выполнить — Bash: git push"), "{}", card(&shot, "a"));
    shot.journals.clear();
    assert!(!card(&shot, "b").contains("хочет выполнить"), "{}", card(&shot, "b"));
}

/// Длинные названия, этапы и причины: то, из-за чего строке не хватает места.
fn long_names() -> Shot {
    let long = "Переписать расчёт доставки для заказов из нескольких складов сразу";
    let task = |id: &str, title: &str, deps: serde_json::Value| json!({"id": id, "title": title, "parent": "shop-1", "status": "open", "dependencies": deps, "created_at": t(0)});
    // Держащих в списке нет: причина остаётся в строке, а сами задачи не встают уголком.
    let waits = |id: &str, on: &str| json!([{"issue_id": id, "depends_on_id": on, "type": "blocks"}]);
    let forest = of(json!([
        {"id": "shop-1", "title": "Доставка по всем городам", "issue_type": "epic", "status": "open"},
        task("shop-1.1", long, json!([])),
        task("shop-1.2", "Чат", json!([])),
        task("shop-1.10", long, waits("shop-1.10", "shop-7")),
        {"id": "shop-2", "title": "Вход", "status": "open", "created_at": t(1),
         "dependencies": waits("shop-2", "shop-8")},
    ]));
    Shot { now: t(30), today: t(0), forest, ..Shot::default() }
}

#[test]
fn a_task_is_one_line_with_its_number_name_and_reason() {
    // Карточка рядом при любой ширине: проверяется строка узкого списка.
    let shot = Shot { files: set_up(r#"{"ui":{"card":"right"}}"#), ..long_names() };
    let list = |width| halves(&seen_at(&shot, &mut Ui::default(), width, 24)).0;
    let row = |list: &str, start: &str| {
        let found = list.lines().find(|l| l.contains(start)).unwrap_or_else(|| panic!("нет «{start}»: {list}"));
        found.trim_matches(['│', ' ', '▌']).to_owned()
    };
    // 80 столбцов: место отдано названию, оно режется по словам.
    let narrow = list(80);
    assert_eq!(narrow.lines().next().unwrap().chars().count(), 48, "списку — больше половины");
    assert_eq!(row(&narrow, "▶ 1.1 "), "▶ 1.1   Переписать расчёт доставки для…");
    assert_eq!(row(&narrow, "▶ 1.2 "), "▶ 1.2   Чат          Доставка по всем городам");
    assert_eq!(row(&narrow, "○ 1.10"), "○ 1.10  Переписать расчёт доставки для…");
    // Ещё уже: обрывок этапа в одно слово не показан.
    assert_eq!(row(&list(60), "▶ 1.2 "), "▶ 1.2   Чат");
    // 120: у причины ожидания место есть всегда, и у коротких названий видно всё.
    let middle = list(120);
    assert_eq!(middle.lines().next().unwrap().chars().count(), 72);
    let waits = row(&middle, "○ 1.10");
    assert!(waits.starts_with("○ 1.10  Переписать расчёт доставки для заказов из нескольких… "), "{middle}");
    assert!(waits.ends_with(" ждёт 7"), "{middle}");
    assert!(row(&middle, "○ 2 ").ends_with("ждёт 8"), "{middle}");
    // 190: название целиком.
    let wide = list(190);
    assert_eq!(wide.lines().next().unwrap().chars().count(), 114);
    for all in ["заказов из нескольких складов сразу", "ждёт 7", "Доставка по всем городам"]
    {
        assert!(wide.contains(all), "{all}: {wide}");
    }
    // Каждая задача — ровно одна строка.
    for list in [narrow, middle, wide] {
        assert_eq!(list.lines().filter(|l| l.contains(['▶', '○'])).count(), 4, "{list}");
    }
}

#[test]
fn an_empty_project_and_a_search_without_results_are_said_in_words() {
    let mut shot =
        Shot { now: t(30), today: t(0), project: "новый".into(), forest: of(json!([])), ..Shot::default() };
    for width in [80, 120, 190] {
        let screen = seen_at(&shot, &mut Ui::default(), width, 24);
        assert!(
            screen.contains("Открытых задач нет.") && line(&screen, 1) == " нет задач, готовых к запуску",
            "{screen}"
        );
    }
    shot.forest = long_names().forest;
    let mut ui = Ui::default();
    for c in "/нет такой".chars() {
        press(&mut ui, &shot, c);
    }
    assert!(seen(&shot, &mut ui).contains("Ничего не найдено."));
}

#[test]
fn every_action_of_the_queue_and_of_the_tasks_works_from_one_list() {
    let shot = shot();
    let mut ui = Ui::default();
    let screen = seen(&shot, &mut ui);
    assert!(screen.contains("Задачи проекта"), "{screen}");
    key(&mut ui, &shot, KeyCode::Tab);
    assert_eq!(ui.tab, Tab::Settings, "вкладки две");
    key(&mut ui, &shot, KeyCode::Tab);
    assert_eq!(ui.tab, Tab::Tasks);
    for c in ['z', 'g', 'v'] {
        press(&mut ui, &shot, c);
    }
    assert!(ui.view.filter == Filter::Ready && ui.view.by == By::Specs, "{:?}", ui.view);
    press(&mut ui, &shot, '/');
    assert!(ui.finding);
}

#[test]
fn a_task_outside_the_queue_is_not_removed_from_it() {
    let mut shot = shot();
    shot.queue.as_mut().unwrap().target = Target::Epic("a".into());
    let mut ui = on("c");
    assert_eq!(press(&mut ui, &shot, 'x'), None);
    assert!(ui.flash.as_deref().is_some_and(|f| f.contains("не из этой очереди")), "{:?}", ui.flash);
}

#[test]
fn done_tasks_are_counted_and_open_on_demand() {
    let (shot, mut ui) = (shot(), Ui::default());
    let list = |ui: &mut Ui| halves(&seen(&shot, ui)).0;
    assert!(!list(&mut ui).contains("Задача g"), "{}", list(&mut ui));
    assert!(seen(&shot, &mut ui).contains("Готово 1"));
    press(&mut ui, &shot, 'z');
    assert!(list(&mut ui).contains("✓ g  Задача g"), "{}", list(&mut ui));
    press(&mut ui, &shot, 'z');
    assert!(!list(&mut ui).contains("Задача g"), "и обратно: {}", list(&mut ui));
}

#[test]
fn a_folded_stage_counts_its_tasks_and_keeps_the_busy_ones_in_sight() {
    let (shot, mut ui) = (shot(), by_specs("c"));
    // Влево от задачи — к шапке, ещё раз — свернуть.
    key(&mut ui, &shot, KeyCode::Left);
    key(&mut ui, &shot, KeyCode::Left);
    let (list, _) = halves(&seen(&shot, &mut ui));
    assert!(list.contains("▸ Без этапа · можно начать 1 · ждут 1"), "{list}");
    assert!(list.contains("Задача b") && list.contains("Задача a") && !list.contains("Задача d"), "{list}");
}

#[test]
fn question_is_seen_whole_and_answered_in_place() {
    let (mut shot, mut ui) = (shot(), Ui::default());
    let report = "Сделал фон.\n## Changed\n- **фон** в `bg_main.css`\n## Needs a decision\nСиний или зелёный?\n\nREADY";
    let total = Total { model: "claude-opus-5-5".into(), report: report.into(), ..Total::default() };
    shot.runs.push(Run { session: "sb".into(), issue: "b".into(), started: t(2), ended: Some(t(4)), total });
    let text = seen(&shot, &mut ui);
    assert!(text.contains("● Синий или зелёный?") && text.contains("Почему спрашивает"), "{text}");
    assert!(text.contains("│Советую синий"), "{text}");
    assert_eq!(halves(&text).1.matches("Синий").count(), 1, "вопрос в карточке — один раз: {text}");
    assert!(text.contains("Изменено") && text.contains("• фон в bg_main.css") && !text.contains("**"), "{text}");
    assert!(!text.contains("Нужно решение") && !text.contains("READY"), "{text}");
    assert!(text.contains(" Enter  Ответить") && !text.contains("bdvr answer"), "{text}");

    assert_eq!(press(&mut ui, &shot, 'ф'), None, "русская раскладка");
    for c in "синийq".chars() {
        assert_eq!(press(&mut ui, &shot, c), None, "q здесь — буква");
    }
    assert!(seen(&shot, &mut ui).contains("› синийq"));
    ui.press(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE), &shot);
    let sent = ui.press(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), &shot);
    assert_eq!(sent, Some(Action::Answer { issue: "b".into(), text: "синий".into() }));
    assert!(ui.input.is_none());
}

#[test]
fn an_offered_option_is_sent_by_its_number() {
    let (mut shot, mut ui) = (shot(), on("b"));
    assert_eq!(press(&mut ui, &shot, '1'), None, "вариантов нет");
    let lists = r#""changed":[],"verified":[],"not_verified":[]"#;
    let json = format!(r#"{{"status":"question",{lists},"question":"Синий?","options":["Синий","Зелёный"]}}"#);
    let report = bdvr::report::parse(&json, t(5)).unwrap();
    let q = shot.queue.as_mut().unwrap();
    q.parked[0].why = Why::Question { text: report.asked() };
    shot.reports.insert("b".into(), report);
    let text = seen(&shot, &mut ui);
    assert!(text.contains(" Enter  Синий · советует агент") && text.contains(" 2  Зелёный"), "{text}");
    assert!(text.contains(" a  Ответить своими словами") && !text.contains("2. Зелёный"), "{text}");
    let sent = press(&mut ui, &shot, '2');
    assert_eq!(sent, Some(Action::Answer { issue: "b".into(), text: "Зелёный".into() }));
    for c in ['0', '3'] {
        assert_eq!(press(&mut ui, &shot, c), None, "{c}");
    }
    assert_eq!(press(&mut on("a"), &shot, '1'), None, "у задачи нет вопроса");
    // Спросили заново без отчёта: прежние варианты к новому вопросу не относятся.
    shot.queue.as_mut().unwrap().parked[0].why = Why::Question { text: "Другой?".into() };
    assert_eq!(press(&mut ui, &shot, '1'), None);
    assert!(!seen(&shot, &mut ui).contains("Зелёный"));
}

/// Вопрос `b` с вариантами: сам вопрос, за ним — почему агент спрашивает.
fn offers(shot: &mut Shot, question: &str, options: &str) {
    let lists = r#""changed":[],"verified":[],"not_verified":[]"#;
    let json = format!(r#"{{"status":"question",{lists},"question":"{question}","options":{options}}}"#);
    let report = bdvr::report::parse(&json, t(5)).unwrap();
    shot.queue.as_mut().unwrap().parked[0].why = Why::Question { text: report.asked() };
    shot.reports.insert("b".into(), report);
}

/// Части стоят в этом порядке.
fn in_order(card: &str, parts: &[&str]) {
    let at: Vec<_> = parts.iter().map(|p| card.find(p).unwrap_or_else(|| panic!("нет «{p}»: {card}"))).collect();
    assert!(at.is_sorted(), "{parts:?}: {card}");
}

#[test]
fn the_card_goes_from_the_deed_to_the_labels() {
    let mut shot = shot();
    offers(&mut shot, "Какую скидку брать?\\nВ задаче об этом ни слова.", r#"["Большую","Сложить обе"]"#);
    let mut all: Vec<Issue> = shot.forest.unwrap().issues().cloned().collect();
    all.iter_mut().filter(|is| is.id == "b").for_each(|is| is.labels.push("complexity:hard".into()));
    shot.forest = Some(Forest::new(all));
    shot.events.push(Event { at: t(3), issue: Some("b".into()), text: "взята в работу".into() });
    let b = card(&shot, "b");
    let parts = ["● Какую скидку брать?", " Enter  Большую · советует агент", " 2  Сложить обе", " a  Ответить своими"];
    in_order(&b, &parts);
    in_order(&b, &["Ответить своими", "Почему спрашивает", "В задаче об этом ни слова", "Ход, новое", "Задача b"]);
    in_order(&b, &["Задача b", "Описание b", " · hard · "]);
    let last = b.lines().filter(|l| l.starts_with('│')).rfind(|l| !l.trim_matches(['│', ' ']).is_empty()).unwrap();
    assert!(last.contains("P0 · hard") && last.contains("усилие"), "{last}");

    // У задачи без агента дело — она сама.
    in_order(&card(&shot, "c"), &["Задача c", "▶ Готова", "Описание c"]);
    // Остановка: причина, чем решить, подробности.
    let why = Why::Cost { micros: 41_000_000, tokens: 0, by_tokens: false };
    shot.queue.as_mut().unwrap().parked = vec![parked("b", why)];
    in_order(&card(&shot, "b"), &["● Стоит уже $41.00", " r  Согласиться", "Задача b", "Описание b"]);
}

#[test]
fn enter_does_the_main_thing_and_asks_before_what_cannot_be_undone() {
    let enter = |ui: &mut Ui, shot: &Shot| key(ui, shot, KeyCode::Enter);
    let mut shot = shot();
    // Без вариантов — поле ответа.
    let mut ui = on("b");
    assert_eq!(enter(&mut ui, &shot), None);
    assert!(ui.input.is_some() && ui.confirm.is_none());
    // Идущая: её сессия, сразу, и на весь экран тоже.
    for whole in [false, true] {
        let mut ui = Ui { whole, ..on("a") };
        assert_eq!(enter(&mut ui, &shot), Some(Action::Open { session: "sa".into() }));
        assert_eq!(ui.whole, whole);
    }
    // Нечего делать — слова, а не карточка.
    let mut ui = on("d");
    assert_eq!(enter(&mut ui, &shot), None);
    assert!(ui.flash.is_some() && !ui.whole);

    offers(&mut shot, "Синий?", r#"["Синий","Зелёный"]"#);
    let twice = |shot: &Shot, id: &str, said: &str, act: Action| {
        let mut ui = on(id);
        assert_eq!(enter(&mut ui, shot), None, "{id}: первое нажатие только говорит");
        let flash = ui.flash.clone().unwrap_or_default();
        assert!(flash.starts_with("Enter ещё раз — ") && flash.contains(said), "{id}: {flash}");
        // `Esc` отменяет вопрос и не закрывает экран, другая клавиша — тоже отмена.
        for other in [KeyCode::Esc, KeyCode::PageDown, KeyCode::PageUp] {
            assert_eq!(key(&mut ui, shot, other), None);
        }
        assert_eq!(enter(&mut ui, shot), None, "{id}: спрашивает заново");
        assert_eq!(enter(&mut ui, shot), Some(act), "{id}");
    };
    twice(&shot, "b", "Синий", Action::Answer { issue: "b".into(), text: "Синий".into() });
    twice(&shot, "e", "закрыть e", Action::Close { issue: "e".into() });

    // Пока человек думал, спросили другое: прежнее согласие к новому ответу не относится.
    let mut ui = on("b");
    enter(&mut ui, &shot);
    offers(&mut shot, "Большой?", r#"["Большой","Малый"]"#);
    assert_eq!(enter(&mut ui, &shot), None);
    assert!(ui.flash.as_deref().is_some_and(|f| f.contains("Большой")), "{:?}", ui.flash);

    let mut ui = on("c");
    assert_eq!((enter(&mut ui, &shot), enter(&mut ui, &shot)), (None, None), "очередь уже идёт");
    (shot.queue, shot.running) = (None, false);
    twice(&shot, "c", "начать очередь на c", Action::Run { epic: "c".into() });
    // Согласие, данное `s`, — не согласие на `Enter`.
    let mut ui = on("c");
    press(&mut ui, &shot, 's');
    assert_eq!(enter(&mut ui, &shot), None);
}

#[test]
fn the_buttons_name_the_keys_the_person_has_chosen() {
    let mut shot = shot();
    offers(&mut shot, "Синий?", r#"["Синий","Зелёный"]"#);
    shot.files = set_up(r#"{"keys":{"answer":"w"}}"#);
    assert!(card(&shot, "b").contains(" w  Ответить своими словами"), "{}", card(&shot, "b"));
}

#[test]
fn the_course_is_short_beside_the_list_and_whole_on_the_whole_screen() {
    let mut shot = shot();
    let event = |n| Event { at: t(n), issue: Some("b".into()), text: format!("событие-{n}") };
    shot.events = (10..18).map(event).collect();
    let beside = seen(&shot, &mut on("b"));
    in_order(&beside, &["событие-17", "событие-13", "раньше ещё 3"]);
    assert!(!beside.contains("событие-12"), "{beside}");
    let whole = card(&shot, "b");
    in_order(&whole, &["событие-17", "событие-10"]);
    assert!(!whole.contains("раньше ещё"), "{whole}");
}

#[test]
fn enter_folds_a_heading_both_ways() {
    let (shot, mut ui) = (project(), on("state:ready"));
    let shown = |ui: &mut Ui| halves(&seen(&shot, ui)).0.contains("1.1  Схема");
    assert!(shown(&mut ui));
    key(&mut ui, &shot, KeyCode::Enter);
    assert!(!shown(&mut ui));
    key(&mut ui, &shot, KeyCode::Enter);
    assert!(shown(&mut ui));
}

#[test]
fn answer_goes_to_the_task_it_was_written_for() {
    let (mut shot, mut ui) = (shot(), Ui::default());
    press(&mut ui, &shot, 'a');
    press(&mut ui, &shot, 'д');
    // Пока человек печатал, задачу вернули, и первой на экране стала другая.
    shot.queue.as_mut().unwrap().parked.clear();
    let sent = ui.press(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), &shot);
    assert_eq!(sent, Some(Action::Answer { issue: "b".into(), text: "д".into() }));
}

#[test]
fn a_card_promises_only_what_will_happen() {
    let person = json!({"id": "q-1", "title": "Договор", "status": "open", "labels": ["ready-for-human"],
        "dependencies": [{"issue_id": "q-1", "depends_on_id": "p-1.1", "type": "blocks"}]});
    let two = json!({"id": "q-2", "title": "Отчёт", "status": "open", "dependencies": [
        {"issue_id": "q-2", "depends_on_id": "p-1.1", "type": "blocks"},
        {"issue_id": "q-2", "depends_on_id": "p-1.2", "type": "blocks"}]});
    let mut all: Vec<Issue> = project().forest.unwrap().issues().cloned().collect();
    all.extend([person, two].map(|is| serde_json::from_value::<Issue>(is).unwrap()));
    all.iter_mut().filter(|is| is.id == "p-1").for_each(|is| is.status = Status::InProgress);
    let mut shot = Shot { forest: Some(Forest::new(all)), ..project() };
    let first = |shot: &Shot, id: &str| framed(&card(shot, id), 2).trim_matches(['│', ' ']).to_owned();

    // Без очереди сама не начнётся ни одна.
    assert_eq!(first(&shot, "p-1.2"), "○ Ждёт p-1.1");
    shot.queue = Some(Queue::new(Target::Epic("p-1".into()), t(0)));
    shot.running = true;
    assert_eq!(first(&shot, "p-1.2"), "○ Ждёт p-1.1: начнётся сама, когда ту закроют");
    assert_eq!(first(&shot, "q-2"), "○ Ждёт p-1.1 и ещё 1", "в эту очередь не входит");
    shot.queue = Some(Queue::new(Target::Project, t(0)));
    assert_eq!(first(&shot, "q-2"), "○ Ждёт p-1.1 и ещё 1: начнётся сама, когда их закроют");
    assert_eq!(first(&shot, "q-1"), "○ Ждёт p-1.1", "задачу человека очередь не начнёт");

    let mut put_off = Ui { view: Fold { filter: Filter::Backlog, ..Fold::default() }, ..on("p-2") };
    let (_, epic) = halves(&seen(&shot, &mut put_off));
    assert!(epic.contains("Отложена") && epic.contains(" b  Вернуть из отложенных"), "{epic}");
    let (_, epic) = halves(&seen(&shot, &mut by_specs("p-1")));
    assert!(epic.contains("В работе") && !epic.contains("не из этой очереди"), "очередь идёт по нему: {epic}");

    // Убранную из очереди закрыли руками: возвращать нечего.
    let mut shot = self::shot();
    let mut all: Vec<Issue> = shot.forest.unwrap().issues().cloned().collect();
    all.iter_mut().filter(|is| is.id == "f").for_each(|is| is.status = Status::Closed);
    shot.forest = Some(Forest::new(all));
    assert_eq!(first(&shot, "f"), "✓ Закрыта");
}

#[test]
fn unstarted_task_shows_its_text_and_what_it_waits_for() {
    let (list, card) = halves(&seen(&shot(), &mut on("d")));
    assert!(list.contains("▶ c  Задача c") && list.contains("╰─ d  Задача d"), "{list}");
    assert!(card.contains("○ Ждёт c: начнётся сама, когда ту закроют"), "{card}");
    assert!(card.contains("c Задача c") && card.contains("Описание d"), "{card}");
}

#[test]
fn a_ready_task_says_whether_this_queue_will_take_it() {
    let mut shot = shot();
    assert!(card(&shot, "c").contains("▶ Готова: очередь её возьмёт"), "{}", card(&shot, "c"));
    shot.queue.as_mut().unwrap().target = Target::Epic("a".into());
    assert!(card(&shot, "c").contains("▶ Готова, но в эту очередь не входит"), "{}", card(&shot, "c"));
    shot.queue = None;
    assert!(card(&shot, "c").contains("▶ Готова к началу"), "{}", card(&shot, "c"));
    assert!(card(&shot, "c").contains(" Enter  Начать очередь"), "{}", card(&shot, "c"));
}

/// Задача с меткой для человека — не вопрос агента: клавиши очереди ей не помогут, а что делать — видно.
#[test]
fn a_task_for_a_person_says_what_to_do() {
    let (shot, mut ui) = (shot(), on("e"));
    let text = seen(&shot, &mut ui);
    assert!(
        text.contains("Ваши дела, агент их не сделает · 1") && text.contains("Enter  Сделано, закрыть задачу"),
        "{text}"
    );
    assert_eq!(press(&mut ui, &shot, 'r'), None);
    assert!(seen(&shot, &mut ui).contains("задача для вас: сделайте её и закройте командой bd close"));
}

#[test]
fn done_task_shows_its_price_and_last_words() {
    let text = card(&shot(), "g");
    assert!(text.contains("новое 0 · из кеша 1,4 млн · вызовов 48") && text.contains("Готово"), "{text}");
    assert!(text.contains("модель opus-5-5"), "{text}");
}

#[test]
fn the_bottom_right_names_the_week_limit_and_its_reset_and_no_money() {
    let mut shot = shot();
    let last = |shot: &Shot, width| line(&seen_at(shot, &mut Ui::default(), width, 24), 23).to_owned();
    let day = "сброс 26 декабря";
    assert!(last(&shot, 80).ends_with(&format!("неделя 30%, {day}")), "{}", last(&shot, 80));
    for (mins, said) in [(59, None), (193, Some("старое, 3 ч назад")), (60 * 50, Some("старое, 2 дн назад"))]
    {
        shot.limits.as_mut().unwrap().0 = t(30 - mins);
        let line = last(&shot, 140);
        assert_eq!(line.contains("старое"), said.is_some(), "{line}");
        assert!(said.is_none_or(|said| line.ends_with(said)), "{line}");
    }
    // Тесно — уходит день сброса, а не то, что показание старое.
    let narrow = last(&shot, 80);
    assert!(narrow.contains("неделя 30% · старое") && !narrow.contains(day), "{narrow}");
    for queue in [shot.queue.clone(), None] {
        shot.queue = queue;
        for issue in ["a", "b", "g"] {
            let screen = seen(&shot, &mut on(issue));
            for gone in ["$", "прайсу", "сегодня", "за очередь"] {
                assert!(!screen.contains(gone), "{gone}: {screen}");
            }
        }
    }
}

#[test]
fn round_signs_are_drawn_where_the_terminal_draws_them_and_nowhere_else() {
    let mut shot = shot();
    let caps = |shot: &Shot| {
        let screen = seen(shot, &mut on("c"));
        screen.chars().filter(|c| matches!(c, '\u{E0B4}' | '\u{E0B6}')).count()
    };
    assert_eq!(caps(&shot), 0, "ui.round: auto, а терминал не из тех");
    shot.files = set_up(r#"{"ui":{"round":"on"}}"#);
    // Метка, четыре клавиши и выбранная строка — по две половинки.
    assert_eq!(caps(&shot), 12);
    shot.files = vec![];
    shot.draws_round = true;
    assert_eq!(caps(&shot), 12);
    shot.files = set_up(r#"{"ui":{"round":"off"}}"#);
    assert_eq!(caps(&shot), 0);

    // Половинка того же цвета, что фон метки и выбранной строки, в каждой теме.
    for name in ["terminal", "nord", "gruvbox", "solarized", "dracula"] {
        shot.files = set_up(&format!(r#"{{"ui":{{"theme":"{name}","round":"on"}}}}"#));
        let buffer = frame(&shot, &mut on("c"), 140);
        let cells = buffer.content();
        for (i, cell) in cells.iter().enumerate() {
            let inside = match cell.symbol() {
                "\u{E0B6}" => &cells[i + 1],
                "\u{E0B4}" => &cells[i - 1],
                _ => continue,
            };
            assert_eq!(cell.fg, inside.bg, "{name}, {i}");
            assert_ne!(inside.bg, Color::Reset, "{name}, {i}");
        }
    }
}

#[test]
fn the_terminals_that_draw_round_signs_themselves_are_known() {
    let draws = |vars: &[(&str, &str)]| {
        bdvr::tab::draws_round(|name| vars.iter().find(|v| v.0 == name).map(|v| v.1.to_owned()))
    };
    assert!(draws(&[("TERM", "xterm-ghostty")]) && draws(&[("TERM", "xterm-kitty")]));
    assert!(draws(&[("TERM_PROGRAM", "WezTerm")]) && draws(&[("TERM_PROGRAM", "ghostty")]));
    assert!(!draws(&[("TERM", "xterm-256color"), ("TERM_PROGRAM", "iTerm.app")]));
    assert!(!draws(&[("TERM_PROGRAM", "Apple_Terminal")]) && !draws(&[]));
    assert!(!draws(&[("TERM_PROGRAM", "ghostty"), ("TMUX", "/tmp/tmux-1/default,1,0")]));
}

#[test]
fn a_task_that_fails_its_check_offers_the_ways_out() {
    let mut shot = shot();
    let flaw = Flaw::Accept { what: "- повтор\nassert failed".into(), both: String::new() };
    shot.queue.as_mut().unwrap().parked = vec![parked("b", Why::Check { flaw, repeated: false })];
    shot.unmet = [("b".to_owned(), "повтор".to_owned())].into();
    // Без сложности модель берётся у аккаунта: поднимать не с чего.
    let task = json!([{"id": "b", "title": "Задача b", "status": "in_progress", "labels": ["complexity:medium"], "created_at": t(0)}]);
    shot.forest = Some(Forest::new(serde_json::from_value(task).unwrap()));
    let card = card(&shot, "b");
    for said in [" E  Отдать модели", " U  Убрать критерий «повтор»"] {
        assert!(card.contains(said), "{said}: {card}");
    }
    assert!(matches!(press(&mut on("b"), &shot, 'E'), Some(Action::Stronger { .. })));
    // Критерий назад не вернуть: только вторым нажатием.
    let mut ui = on("b");
    assert_eq!(press(&mut ui, &shot, 'U'), None);
    assert_eq!(press(&mut ui, &shot, 'U'), Some(Action::Unmet { issue: "b".into() }));
    shot.unmet.clear();
    assert_eq!(press(&mut on("b"), &shot, 'U'), None);
    shot.queue.as_mut().unwrap().parked = vec![parked("b", Why::Ended)];
    assert_eq!(press(&mut on("b"), &shot, 'E'), None, "задача не стоит на проверке");
}

#[test]
fn keys_do_only_what_makes_sense() {
    let shot = shot();
    assert_eq!(press(&mut on("a"), &shot, 'o'), Some(Action::Open { session: "sa".into() }));
    // Убранная из очереди лежит в бэклоге.
    let mut dropped = Ui { view: Fold { filter: Filter::Backlog, ..Fold::default() }, ..on("f") };
    assert_eq!(press(&mut dropped, &shot, 'x'), Some(Action::Drop { issue: "f".into() }));
    assert_eq!(press(&mut on("a"), &shot, 'p'), Some(Action::Pause));
    assert_eq!(press(&mut on("b"), &shot, 'с'), Some(Action::Check { issue: "b".into() }), "вопрос закрывает проверка");
    assert_eq!(press(&mut on("a"), &shot, 'й'), Some(Action::Quit));
    for (issue, key, why) in [
        ("a", 'x', "её сейчас делает агент"),
        ("a", 'a', "ни о чём не спрашивает"),
        ("b", 'r', "ждёт ответа"),
        ("c", 'o', "нет работающей сессии"),
        ("a", 'c', "проверять нечего"),
        ("g", 'x', "уже сделана"),
    ] {
        let mut ui = on(issue);
        assert_eq!(press(&mut ui, &shot, key), None, "{issue} {key}");
        assert!(ui.flash.as_ref().is_some_and(|f| f.contains(why)), "{issue} {key}: {:?}", ui.flash);
    }
    let c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
    let mut typing = Ui { input: Some(("b".into(), String::new())), ..Ui::default() };
    assert_eq!(typing.press(c, &shot), Some(Action::Quit));
}

#[test]
fn pasted_text_goes_into_the_answer_whole() {
    let mut typing = Ui { input: Some(("b".into(), "Да: ".into())), ..Ui::default() };
    typing.paste("первое\r\nвторое\n");
    assert_eq!(typing.input, Some(("b".into(), "Да: первое второе".into())));
    let mut list = Ui::default();
    list.paste("й");
    assert_eq!(list, Ui::default(), "вне поля ответа вставка — не клавиши");
}

#[test]
fn stuck_task_is_returned_and_a_limited_one_is_not_bothered() {
    let mut shot = shot();
    shot.queue.as_mut().unwrap().parked = vec![
        parked("b", Why::Cost { micros: 41_000_000, tokens: 0, by_tokens: false }),
        parked("c", Why::Limit { until: t(90) }),
    ];
    assert_eq!(press(&mut on("b"), &shot, 'r'), Some(Action::Retry { issue: "b".into() }));
    assert_eq!(press(&mut on("c"), &shot, 'r'), None);
    assert!(
        seen(&shot, &mut on("b")).contains("лимит подписки потрачен"),
        "вернётся сама: от человека ничего не нужно"
    );
    assert!(seen(&shot, &mut on("b")).contains("Нужен ваш ответ"), "только b: e — дело человека, не очереди");
    assert!(seen(&shot, &mut on("b")).contains("Стоит уже $41.00, больше потолка"));
}

#[test]
fn standing_queue_says_why_and_how_to_go_on() {
    let mut shot = shot();
    let q = shot.queue.as_mut().unwrap();
    q.jobs.clear();
    q.pause = Some(Pause::Ask { issue: "c".into() });
    let text = seen(&shot, &mut Ui::default());
    assert!(text.contains("Очередь стоит: следующая — c") && text.contains("Нужны вы: 2"), "{text}");
    assert_eq!(press(&mut Ui::default(), &shot, 'p'), Some(Action::Resume));
    shot.queue.as_mut().unwrap().pause = None;
    shot.running = false;
    assert!(seen(&shot, &mut Ui::default()).contains("Очередь никто не ведёт"));
}

#[test]
fn paused_queue_finishes_what_it_began() {
    let mut shot = shot();
    shot.queue.as_mut().unwrap().pause = Some(Pause::User);
    let text = seen(&shot, &mut Ui::default());
    assert!(text.contains("начатые доводит"), "{text}");
    shot.queue.as_mut().unwrap().parked.clear();
    assert!(seen(&shot, &mut Ui::default()).contains("Доводит начатое"));
}

#[test]
fn queue_without_a_driver_is_noticed() {
    let shot = Shot { running: false, ..shot() };
    assert!(seen(&shot, &mut Ui::default()).contains("Очередь никто не ведёт"));
}

#[test]
fn without_a_queue_the_project_is_seen() {
    let shot = Shot { queue: None, running: false, ..shot() };
    let text = seen(&shot, &mut on("c"));
    assert!(
        text.contains("Задачи проекта") && text.contains("Описание c") && text.contains("Очередь не запущена"),
        "{text}"
    );
    let mut ui = on("c");
    assert_eq!(press(&mut ui, &shot, 'p'), None);
    assert!(ui.flash.unwrap().contains("bdvr run"));
    assert!(seen(&Shot::default(), &mut Ui::default()).contains("Читаю задачи"));
}

#[test]
fn foreign_words_do_not_move_the_cursor() {
    let mut shot = shot();
    shot.events[0].text = "\u{1b}[2Jстёрто\u{7}\tтабуляция".into();
    shot.troubles = [("bd", "bd: \u{1b}[31mошибка".to_owned())].into();
    let text = seen(&shot, &mut on("a"));
    assert!(!text.contains('\u{1b}') && !text.contains('\u{7}') && text.contains("стёрто"), "{text}");
}

#[test]
fn any_size_is_drawn_and_long_text_scrolls() {
    let mut shot = shot();
    let long = (0..300).map(|i| format!("строка {i}")).collect::<Vec<_>>().join("\n");
    let task = json!([{"id": "c", "title": "Длинная", "status": "open", "created_at": t(0), "description": long}]);
    shot.forest = Some(Forest::new(serde_json::from_value(task).unwrap()));
    for (w, h) in [(1, 1), (10, 4), (40, 10), (80, 24), (300, 90)] {
        for issue in ["a", "b", "c", "g"] {
            seen_at(&shot, &mut on(issue), w, h);
        }
    }
    let mut ui = on("c");
    assert!(seen(&shot, &mut ui).contains("строка 0 "));
    for _ in 0..99 {
        ui.press(KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE), &shot);
        seen(&shot, &mut ui);
    }
    assert!(seen(&shot, &mut ui).contains("строка 299"));
    ui.press(KeyEvent::new(KeyCode::PageUp, KeyModifiers::NONE), &shot);
    assert!(!seen(&shot, &mut ui).contains("строка 299"), "от конца отматывается сразу");
}

#[test]
fn project_name_is_not_repeated_in_the_list() {
    let task = |id: &str| json!({"id": id, "title": "Чат", "status": "open", "created_at": t(0)});
    let shot = Shot { forest: of(json!([task("my-shop-2.1"), task("my-shop-3")])), ..Shot::default() };
    let (list, card) = halves(&seen(&shot, &mut Ui::default()));
    assert!(list.contains("▶ 2.1  Чат") && list.contains("▶ 3    Чат"), "номера столбцом: {list}");
    assert!(card.contains(" my-shop-2.1 "), "в карточке — полный номер: {card}");
}

#[test]
fn a_past_queue_is_not_mentioned_once_it_is_gone() {
    let mut shot = Shot { queue: None, running: false, ..shot() };
    let quiet = seen(&shot, &mut Ui::default());
    shot.events.push(Event {
        at: t(20), issue: None, text: "Программу заменили: очередь остановлена".into()
    });
    assert_eq!(seen(&shot, &mut Ui::default()), quiet, "очереди нет — и говорить о ней нечего");
}

#[test]
fn fresh_session_is_not_called_finished() {
    let mut shot = shot();
    shot.agents.clear();
    assert!(seen(&shot, &mut on("a")).contains("Сессия запускается"));
}

#[test]
fn handed_over_work_is_not_called_starting() {
    let dir = tempfile::TempDir::new().unwrap();
    let at = dir.path().join("projects/p");
    std::fs::create_dir_all(&at).unwrap();
    let says = |at: Timestamp, text: &str| {
        let message = json!({"id": at, "model": "claude-opus-5-5", "content": [{"type": "text", "text": text}]});
        json!({"type": "assistant", "timestamp": at, "message": message}).to_string() + "\n"
    };
    std::fs::write(at.join("full.jsonl"), says(t(1), "Смотрю") + &says(t(11), "Готово\nREADY")).unwrap();
    let mut journal = Journal::default();
    journal.read(dir.path(), "full");
    let mut shot = shot();
    shot.agents.clear();
    shot.journals.insert("sa".into(), journal);
    let text = seen(&shot, &mut on("a"));
    assert!(text.contains("Работа сдана") && !text.contains("Сессия запускается"), "{text}");
    // И в строке списка: пока очередь проверяет сданное, это не «сессия закончила ход».
    for state in [Some("done"), Some("working"), None] {
        shot.agents =
            state.map(|s| Agent { id: "sa".into(), state: s.into(), ..Agent::default() }).into_iter().collect();
        let text = seen_at(&shot, &mut on("a"), 220, 40);
        assert!(text.contains(words::QUEUE_CHECKS) && text.contains("Работа сдана"), "{state:?}: {text}");
    }
    assert!(text.contains("работала 10 мин") && !text.contains("тихо"), "{text}");
}

#[test]
fn a_stopped_queue_checks_nothing_that_was_handed_over() {
    let dir = tempfile::TempDir::new().unwrap();
    let at = dir.path().join("projects/p");
    std::fs::create_dir_all(&at).unwrap();
    let message = json!({"id": "m", "content": [{"type": "text", "text": "Готово\nREADY"}]});
    let line = json!({"type": "assistant", "timestamp": t(11), "message": message}).to_string() + "\n";
    std::fs::write(at.join("full.jsonl"), line).unwrap();
    let mut journal = Journal::default();
    journal.read(dir.path(), "full");
    let mut shot = shot();
    shot.journals.insert("sa".into(), journal);
    shot.running = false;
    // Отметка проверок осталась от прерванной очереди, а когда её видели, неизвестно.
    for marks in [vec![], vec![Mark { at: t(26), phase: Phase::Checks }]] {
        shot.marks.insert("a".into(), marks);
        let screen = seen_at(&shot, &mut on_board("a"), 200, 60);
        assert!(screen.contains("Пишет код 1") && screen.contains("Проверка 0"), "{screen}");
        assert!(!screen.contains("проверки ·"), "{screen}");
        let text = seen_at(&shot, &mut on("a"), 220, 40);
        assert!(!text.contains("проверяет её") && text.contains("Сессия закончила ход"), "{text}");
    }
    // Без журнала карточке доски нечего сказать, кроме шага: и он не проверки.
    shot.journals.clear();
    shot.agents[0].state = "done".into();
    let screen = seen_at(&shot, &mut on_board("a"), 200, 60);
    assert!(!screen.contains("проверки ·"), "{screen}");
    shot.marks.clear();
    let view = bdvr::view::View::of(&shot, shot.now);
    assert_eq!((view.queue[0].step, view.queue[0].program), (Some(0), false));
    assert!(!view.now[0].program);
}

/// Одна и та же задача в пути, карточке, списке и `status`.
#[test]
fn the_path_the_card_the_list_and_status_agree_on_where_the_task_is() {
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Log {
        None,
        Ready,
        Ended,
        Works,
        /// Фоновая команда идёт, хода ещё не было.
        Waits,
        /// Пустила команду в фон и закончила ход без READY.
        Background,
        /// То же со словом READY.
        BackgroundReady,
    }
    struct Case {
        running: bool,
        log: Log,
        agent: Option<&'static str>,
        marks: &'static [Phase],
        by_person: bool,
        step: u8,
        list: &'static str,
        card: &'static str,
        status: &'static str,
        /// Слова в отметке хука `Stop` и её минута.
        stop: Option<(i64, &'static str)>,
        /// Жив ли процесс сессии из списка.
        alive: bool,
    }
    const HANDED: &str = "Работа сдана";
    const CHECKS: &str = "проверки и слияние";
    let case = |running, log, agent, marks, by_person, step, list, card, status| Case {
        running,
        log,
        agent,
        marks,
        by_person,
        step,
        list,
        card,
        status,
        stop: None,
        alive: true,
    };
    let (over, over_card) = (words::TURN_OVER, "Сессия закончила ход");
    let (checks, starts, starts_card) = (words::QUEUE_CHECKS, words::SESSION_STARTS, "Сессия запускается");
    let works =
        |running, log, agent| case(running, log, agent, &[], false, 0, "агент работает", "Работает", "агент работает");
    let ended = |log, agent| case(false, log, agent, &[], false, 0, over, over_card, over);
    let handed = |log, agent| case(true, log, agent, &[], false, 1, checks, HANDED, CHECKS);
    let stop = |at, text, c: Case| Case { stop: Some((at, text)), ..c };
    let cases = [
        // Занятая сессия ждёт своё фоновое: хода она не кончила.
        works(true, Log::Background, Some("working")),
        works(false, Log::Background, Some("working")),
        ended(Log::Background, None),
        ended(Log::Background, Some("done")),
        // Без процесса фоновой команды уже нет.
        Case { alive: false, ..ended(Log::Background, Some("working")) },
        // READY — конец хода и с фоновой командой.
        ended(Log::BackgroundReady, Some("working")),
        handed(Log::BackgroundReady, Some("working")),
        // Конец хода, не попавший в журнал, виден по отметке хука.
        stop(30, "READY", ended(Log::Works, None)),
        stop(30, "READY", ended(Log::Works, Some("working"))),
        stop(30, "READY", handed(Log::Works, Some("working"))),
        stop(30, "Жду ответа", ended(Log::Works, Some("working"))),
        stop(30, "Жду команду", works(true, Log::Waits, Some("working"))),
        stop(30, "Жду команду", ended(Log::Waits, None)),
        stop(30, "READY", ended(Log::Waits, Some("working"))),
        // Отметка старше последних слов — о прошлом ходе.
        stop(28, "READY", case(false, Log::Works, None, &[], false, 0, starts, starts_card, "агент работает")),
        // Прерванная очередь успела поставить отметку проверки.
        case(false, Log::Ready, None, &[Phase::Checks], false, 0, over, over_card, over),
        case(false, Log::Ready, Some("working"), &[Phase::Accept], false, 0, over, over_card, over),
        case(false, Log::Ready, Some("done"), &[Phase::Merge], true, 0, over, over_card, over),
        case(false, Log::Ended, None, &[], false, 0, over, over_card, over),
        // Сдал человек: это ещё не конец хода.
        case(false, Log::Works, Some("working"), &[], true, 0, "агент работает", "Работает", "агент работает"),
        case(false, Log::None, None, &[], true, 0, starts, starts_card, starts),
        case(true, Log::Works, Some("working"), &[], true, 0, "агент работает", "Работает", "агент работает"),
        case(true, Log::Works, Some("done"), &[], true, 1, checks, HANDED, CHECKS),
        case(true, Log::Ready, Some("working"), &[], false, 1, checks, HANDED, CHECKS),
        case(true, Log::Ready, None, &[Phase::Accept], false, 2, checks, HANDED, CHECKS),
    ];
    let dir = tempfile::TempDir::new().unwrap();
    let at = dir.path().join("projects/p");
    std::fs::create_dir_all(&at).unwrap();
    for (i, c) in cases.iter().enumerate() {
        let text = if matches!(c.log, Log::Ready | Log::BackgroundReady) { "READY" } else { "Смотрю" };
        let message = json!({"id": "m", "content": [{"type": "text", "text": text}]});
        let mut lines = json!({"type": "assistant", "timestamp": t(29), "message": message}).to_string() + "\n";
        if matches!(c.log, Log::Waits | Log::Background | Log::BackgroundReady) {
            let call = json!({"type": "user", "timestamp": t(29), "toolUseResult": {"backgroundTaskId": "b1"},
                              "message": {"content": []}});
            lines = format!("{call}\n{lines}");
        }
        if matches!(c.log, Log::Ended | Log::Background | Log::BackgroundReady) {
            lines += &(json!({"type": "system", "subtype": "turn_duration", "timestamp": t(29)}).to_string() + "\n");
        }
        std::fs::write(at.join(format!("case{i}.jsonl")), lines).unwrap();
        let mut journal = Journal::default();
        journal.read(dir.path(), &format!("case{i}"));
        let mark = c.stop.map(|(at, text)| bdvr::stop::Mark { session: "sa".into(), at: t(at), message: text.into() });
        journal.stopped(mark.as_ref());
        let mut shot = shot();
        shot.running = c.running;
        shot.agents = c
            .agent
            .map(|s| Agent { id: "sa".into(), state: s.into(), pid: c.alive.then_some(1), ..Agent::default() })
            .into_iter()
            .collect();
        if c.log != Log::None {
            shot.journals.insert("sa".into(), journal);
        }
        shot.marks.insert("a".into(), c.marks.iter().map(|&phase| Mark { at: t(29), phase }).collect());
        if c.by_person {
            shot.queue.as_mut().unwrap().handed.insert("a".into());
        }
        let view = bdvr::view::View::of(&shot, shot.now);
        let row = view.queue.iter().find(|r| r.id == "a").unwrap();
        assert_eq!((row.step, row.program), (Some(c.step), c.step > 0), "случай {i}");
        assert_eq!(row.words, c.list, "случай {i}: список");
        let (_, card) = halves(&seen_at(&shot, &mut on("a"), 220, 40));
        assert!(card.contains(c.card), "случай {i}: карточка\n{card}");
        // Так же признаки собирает `status`.
        let journal = shot.journals.get("sa");
        let phase = c.marks.last().copied().filter(|_| c.running);
        let agent = shot.agents.first();
        let stand = bdvr::list::Signs::of(shot.queue.as_ref(), "a", c.running, journal, agent, phase).stand();
        let status = words::live(&words::Live {
            time: SignedDuration::from_mins(29),
            asleep: SignedDuration::ZERO,
            phase: c.marks.last().copied().filter(|_| c.running),
            quiet: journal.map(|_| SignedDuration::from_mins(1)),
            stand,
            doing: "",
        });
        let status = status.split(" · ").nth(1).unwrap();
        let expected = if c.status == "агент работает" { "агент думает" } else { c.status };
        assert_eq!(status, expected, "случай {i}: status");
    }
}

#[test]
fn spend_of_the_queue_does_not_vanish_at_midnight() {
    let mut shot = shot();
    shot.today = t(20);
    let under = |shot: &Shot| line(&seen(shot, &mut on("a")), 1).to_owned();
    assert!(under(&shot).ends_with("7 мин · 1,4 млн токенов"), "{}", under(&shot));
    // Сессия прошлой очереди — не её расход.
    shot.queue.as_mut().unwrap().started = t(5);
    assert!(under(&shot).ends_with("0 с · 0 токенов"), "{}", under(&shot));
}

#[test]
fn question_tells_what_the_answer_costs() {
    let dir = tempfile::TempDir::new().unwrap();
    let at = dir.path().join("projects/p");
    std::fs::create_dir_all(&at).unwrap();
    let usage = json!({"input_tokens": 0, "output_tokens": 0, "cache_creation_input_tokens": 100_000});
    let message = json!({"id": "m1", "model": "claude-sonnet-5-5", "content": [{"type": "text", "text": "Синий?"}],
                         "usage": usage});
    let line = json!({"type": "assistant", "timestamp": t(5), "message": message}).to_string() + "\n";
    std::fs::write(at.join("full.jsonl"), line).unwrap();
    let mut journal = Journal::default();
    journal.read(dir.path(), "full");
    let mut shot = shot();
    shot.journals.insert("sb".into(), journal);
    // Кеш остыл за 25 минут: 100 тыс. токенов записью Sonnet 5.5 по $2.50 за миллион.
    let text = seen(&shot, &mut on("b"));
    assert!(text.contains("ответ разбудит сессию: около $0.25"), "{text}");
}

fn key(ui: &mut Ui, shot: &Shot, code: KeyCode) -> Option<Action> {
    ui.press(KeyEvent::new(code, KeyModifiers::NONE), shot)
}

/// Эпик p-1 с двумя задачами: одна готова, другая ждёт первую; отложенный эпик p-2.
fn project() -> Shot {
    let all = json!([
        {"id": "p-1", "title": "Оплата", "issue_type": "epic", "status": "open"},
        {"id": "p-1.1", "title": "Схема", "parent": "p-1", "status": "open", "priority": 1,
         "labels": ["complexity:hard", "risk:high"], "acceptance_criteria": "1. **total** считается",
         "description": "## Where to look\n- `app/Pay.php`"},
        {"id": "p-1.2", "title": "Экран", "parent": "p-1", "status": "open",
         "dependencies": [{"issue_id": "p-1.2", "depends_on_id": "p-1.1", "type": "blocks"}]},
        {"id": "p-2", "title": "Потом", "issue_type": "epic", "status": "deferred"},
        {"id": "p-2.1", "title": "Внутри", "parent": "p-2", "status": "open"},
    ]);
    let mut shot = Shot { now: t(30), today: t(0), ..Shot::default() };
    shot.forest = Some(Forest::new(serde_json::from_value(all).unwrap()));
    shot.checks.insert("p-1.1".into(), 2);
    shot.comments = Some(("p-1.1".into(), vec!["QUESTION: какая валюта?".into()]));
    shot
}

#[test]
fn tasks_are_seen_with_reasons_and_the_numbers_only_in_the_card() {
    let shot = project();
    let mut ui = Ui::default();
    let screen = seen(&shot, &mut ui);
    let (list, card) = halves(&screen);
    assert!(list.contains("▶ 1.1  Схема") && list.contains("╰─ 1.2  Экран"), "{screen}");
    for hidden in ["P1", "hard", "opus"] {
        assert!(!list.contains(hidden), "{hidden} — только в карточке: {screen}");
    }
    assert!(card.contains("▶ Готова к началу") && card.contains("P1 · hard · рискованная"), "{screen}");
    assert!(card.contains("приёмочных проверок: 2"), "{screen}");
    assert!(self::card(&shot, "p-1.1").contains("рискованная · модель opus, усилие medium, без советника"), "{screen}");
    assert!(card.contains("блокирует   p-1.2"), "{screen}");
    assert!(card.contains("Критерии приёмки") && card.contains("1. total считается"), "{screen}");
    assert!(card.contains("Комментарии · 1") && card.contains("какая валюта"), "{screen}");
    assert_eq!(ui.looking(&shot).as_deref(), Some("p-1.1"), "его комментарии и читать");
    let (_, card) = halves(&seen(&shot, &mut on("p-1.2")));
    assert!(card.contains("Ждёт p-1.1") && !card.contains("модель"), "сложность не оценена — модели ещё нет: {card}");
}

#[test]
fn the_view_goes_by_state_by_stages_and_by_groups_around_the_chosen_task() {
    let shot = project();
    let mut ui = on("p-1.2");
    for (title, head) in
        [("Задачи проекта", "╰─ 1.2"), ("Задачи по этапам", "▾ Оплата"), ("Задачи по группам", "▾ Без группы")]
    {
        let (list, card) = halves(&seen(&shot, &mut ui));
        assert!(list.contains(title) && list.contains(head), "{title}: {list}");
        assert!(list.lines().any(|l| l.contains("▌") && l.contains("Экран")), "{title}, под курсором — та же: {list}");
        assert!(card.contains(" p-1.2 "), "{title}: {card}");
        press(&mut ui, &shot, 'v');
    }
    assert_eq!(ui.view.by, By::Board, "следующий в круге — канбан");
    press(&mut ui, &shot, 'v');
    let (list, _) = halves(&seen(&shot, &mut ui));
    assert!(list.contains("Задачи проекта") && ui.selected.as_deref() == Some("p-1.2"), "{list}");
    // У этапа своя карточка, у раздела — пояснение.
    let (list, card) = halves(&seen(&shot, &mut by_specs("p-1")));
    assert!(list.contains("▾ Оплата") && card.contains("Очередь берёт задачи внутри"), "{list}\n{card}");
    let (_, card) = halves(&seen(&shot, &mut on("state:ready")));
    assert!(card.contains("Можно начать") && card.contains("Этим задачам ничто не мешает"), "{card}");
}

#[test]
fn the_card_opens_on_the_whole_screen_and_leads_from_task_to_task() {
    let shot = project();
    let mut ui = Ui::default();
    let beside = seen_at(&shot, &mut ui, 80, 24);
    assert!(beside.contains("Задачи проекта") && beside.contains("Enter  начать очередь"), "{beside}");
    key(&mut ui, &shot, KeyCode::Right);
    let whole = seen_at(&shot, &mut ui, 80, 24);
    assert!(!whole.contains("Задачи проекта") && whole.contains("←  к списку"), "{whole}");
    assert!(framed(&whole, 0).starts_with("╭ p-1.1 ─") && framed(&whole, 0).chars().count() == 80, "{whole}");
    // Вниз — сразу к следующей задаче, мимо шапки раздела.
    press(&mut ui, &shot, 'j');
    assert!(framed(&seen_at(&shot, &mut ui, 80, 24), 0).starts_with("╭ p-1.2 ─"));
    for back in [KeyCode::Esc, KeyCode::Left, KeyCode::Char('v')] {
        (ui.whole, ui.view.by) = (true, By::State);
        assert_ne!(key(&mut ui, &shot, back), Some(Action::Quit), "{back:?} не закрывает экран");
        assert!(seen(&shot, &mut ui).contains("Задачи "), "{back:?} возвращает список");
    }
    assert_eq!(ui.selected.as_deref(), Some("p-1.2"));
    // Задачу удалили, пока её читали.
    ui.whole = true;
    assert!(seen(&Shot { forest: of(json!([])), ..project() }, &mut ui).contains("Задачи ") && !ui.whole);
}

#[test]
fn a_key_pressed_over_a_card_never_acts_on_another_task() {
    let mut shot = Shot { queue: Some(Queue::new(Target::Project, t(0))), running: true, ..project() };
    let reading = || Ui { view: Fold { filter: Filter::Ready, ..Fold::default() }, whole: true, ..on("p-1.1") };
    let (mut ui, mut late) = (reading(), reading());
    assert!(framed(&seen(&shot, &mut ui), 0).starts_with("╭ p-1.1 ─"));
    // Пока карточку читали, задачу закрыли: из готовых она ушла, а готовой стала p-1.2.
    let tasks = shot.forest.as_ref().unwrap().issues().cloned();
    let closed = tasks.map(|is| if is.id == "p-1.1" { Issue { status: Status::Closed, ..is } } else { is }).collect();
    shot.forest = Some(Forest::new(closed));
    assert_eq!(press(&mut late, &shot, 'x'), None, "клавиша раньше перерисовки: убрали бы p-1.2");
    assert!(!late.whole);
    let screen = seen(&shot, &mut ui);
    assert!(screen.contains("Задачи проекта") && !ui.whole, "{screen}");
    assert_eq!(
        press(&mut ui, &shot, 'x'),
        Some(Action::Drop { issue: "p-1.2".into() }),
        "в списке видно, на чём курсор"
    );
}

#[test]
fn the_card_begins_with_the_whole_name_and_keeps_its_lines_readable() {
    let title = "Переписать расчёт доставки для заказов из нескольких складов сразу, с учётом выходных и праздников";
    let task = json!([{"id": "c", "title": title, "status": "open", "description": "слово ".repeat(200)}]);
    let shot = Shot { forest: of(task), files: set_up(r#"{"ui":{"card":"right"}}"#), ..Shot::default() };
    for width in [80, 120, 300] {
        let (_, card) = halves(&seen_at(&shot, &mut Ui::default(), width, 60));
        let lines: Vec<&str> = card.lines().map(|l| l.trim_matches(['│', '╭', '╮', '╰', '╯', '─', ' '])).collect();
        let state = lines.iter().position(|l| l.starts_with('▶')).unwrap();
        assert_eq!(lines[1..state].join(" "), title, "{width}: название целиком и первым");
        assert!(lines.iter().all(|l| l.chars().count() <= 100), "{width}: {card}");
    }
}

#[test]
fn a_task_too_big_for_one_session_is_marked_in_its_card() {
    let description = "- [ ] критерий\n".repeat(7);
    let all = json!([{"id": "p-1", "title": "Всё сразу", "status": "open", "description": description}]);
    let mut shot = Shot { now: t(30), today: t(0), ..Shot::default() };
    shot.forest = Some(Forest::new(serde_json::from_value(all).unwrap()));
    let screen = seen(&shot, &mut Ui::default());
    assert!(screen.contains("Велика для одной сессии: 7 критериев"), "{screen}");
}

#[test]
fn the_list_is_searched_and_a_queue_starts_only_when_confirmed() {
    let shot = project();
    let mut ui = by_specs("p-1.1");
    for c in "/экран".chars() {
        key(&mut ui, &shot, KeyCode::Char(c));
    }
    key(&mut ui, &shot, KeyCode::Enter);
    for by in [By::Specs, By::Groups, By::State] {
        ui.view.by = by;
        let (list, _) = halves(&seen(&shot, &mut ui));
        assert!(list.contains("1.2  Экран") && !list.contains("Схема") && !list.contains("Потом"), "{by:?}: {list}");
    }
    key(&mut ui, &shot, KeyCode::Esc);
    assert!(ui.view.find.is_empty());

    let mut ui = by_specs("p-1");
    assert_eq!(press(&mut ui, &shot, 's'), None);
    assert!(ui.flash.as_deref().is_some_and(|f| f.contains("с вопросом")), "{:?}", ui.flash);
    assert_eq!(press(&mut ui, &shot, 's'), Some(Action::Run { epic: "p-1".into() }));
    let mut ui = on("state:ready");
    assert_eq!(press(&mut ui, &shot, 's'), None, "раздел — не задача");
    assert!(ui.flash.as_deref().is_some_and(|f| f.contains("выберите такую строку")), "{:?}", ui.flash);
    let busy = Shot { queue: Some(Queue::new(Target::Project, t(0))), ..project() };
    let mut ui = Ui::default();
    assert_eq!(press(&mut ui, &busy, 's'), None);
    assert!(ui.flash.as_deref().is_some_and(|f| f.contains("очередь уже есть")), "{:?}", ui.flash);
}

#[test]
fn groups_are_seen_and_started_from_their_row() {
    let all = json!([
        {"id": "p-1", "title": "Оплата", "issue_type": "epic", "status": "open"},
        {"id": "p-1.1", "title": "Схема", "parent": "p-1", "status": "open", "labels": ["group:rel"]},
        {"id": "p-2", "title": "Вход", "issue_type": "epic", "status": "open"},
        {"id": "p-2.1", "title": "Форма", "parent": "p-2", "status": "open", "labels": ["group:rel", "group:ui"]},
        {"id": "p-2.2", "title": "Прочее", "parent": "p-2", "status": "open"},
    ]);
    let mut shot = Shot { now: t(30), today: t(0), ..Shot::default() };
    shot.forest = Some(Forest::new(serde_json::from_value(all).unwrap()));
    let mut ui = Ui::default();
    press(&mut ui, &shot, 'м');
    press(&mut ui, &shot, 'м');
    let screen = seen(&shot, &mut ui);
    assert!(screen.contains("▾ rel") && screen.contains("▸ ui · можно начать 1"), "{screen}");
    assert!(screen.contains("▸ Без группы · можно начать 1"), "{screen}");
    key(&mut ui, &shot, KeyCode::Left);
    let (_, card) = halves(&seen(&shot, &mut ui));
    assert!(card.contains("Схема") && card.contains("Форма"), "в карточке группы — её задачи: {card}");
    assert_eq!(press(&mut ui, &shot, 's'), None);
    assert!(ui.flash.as_deref().is_some_and(|f| f.contains("группе rel с вопросом")), "{:?}", ui.flash);
    assert_eq!(press(&mut ui, &shot, 's'), Some(Action::RunGroup { group: "rel".into() }));

    // Задача в двух группах: курсор проходит обе её строки и не возвращается к первой.
    for group in ["group:ui", "group:"] {
        ui.view.specs.insert(group.into(), true);
    }
    for _ in 0..4 {
        press(&mut ui, &shot, 'j');
    }
    assert_eq!((ui.selected.as_deref(), ui.under.as_str()), (Some("p-2.1"), "group:ui"), "вторая строка задачи");
    press(&mut ui, &shot, 'j');
    assert_eq!(ui.selected.as_deref(), Some("group:"));
    assert_eq!(press(&mut ui, &shot, 's'), None);
    assert!(ui.flash.as_deref().is_some_and(|f| f.contains("не группа")), "{:?}", ui.flash);

    press(&mut ui, &shot, 'v');
    press(&mut ui, &shot, 'v');
    assert_eq!(ui.view.by, By::State, "по кругу");
}

fn prefs(files: &[(Origin, &str)]) -> (Shot, Ui) {
    let files = files.iter().map(|(origin, text)| layer(*origin, text).0).collect();
    let shot = Shot { now: t(30), today: t(0), files, ..Shot::default() };
    let mut ui = Ui::default();
    key(&mut ui, &shot, KeyCode::Tab);
    (shot, ui)
}

/// Ставит курсор на настройку, спускаясь по таблице.
fn go_to(ui: &mut Ui, shot: &Shot, wanted: &str) {
    let at = TABLE.iter().position(|e| e.key == wanted).unwrap();
    for _ in 0..TABLE.len() {
        key(ui, shot, KeyCode::Up);
    }
    for _ in 0..at {
        key(ui, shot, KeyCode::Down);
    }
}

fn set(key: &'static str, value: Option<Value>, shared: bool) -> Option<Action> {
    Some(Action::Set { key, value, shared })
}

#[test]
fn settings_are_seen_by_sections_with_value_origin_and_help() {
    let files = [(Origin::Project, r#"{"queue":{"ask":true}}"#), (Origin::Person, r#"{"queue":{"parallel":3}}"#)];
    let (mut shot, mut ui) = prefs(&files);
    let screen = seen_at(&shot, &mut ui, 140, 100);
    for section in ["Очередь", "Модели", "Усилие", "Советник", "Оценка", "Ревью"]
    {
        assert!(screen.contains(section), "{section}: {screen}");
    }
    let row = |title: &str| {
        screen.lines().find(|l| l.contains(title) && !l.contains('╭')).unwrap_or_else(|| panic!("{title}: {screen}"))
    };
    assert!(row("Задач сразу").contains('3') && row("Задач сразу").contains("все проекты"), "{screen}");
    assert!(row("Спрашивать").contains("да") && row("Спрашивать").contains("этот проект"), "{screen}");
    assert!(row("Темп по лимиту").contains("нет") && row("Темп по лимиту").contains("умолчание"), "{screen}");
    assert!(screen.contains("целое от 1 до 3") && screen.contains("сколько задач делать сразу"), "{screen}");
    assert!(screen.contains("P пишу: все проекты"), "{screen}");
    press(&mut ui, &shot, 'З');
    assert!(seen_at(&shot, &mut ui, 140, 100).contains("P пишу: этот проект"));
    // Курсор на последней настройке виден и в низком окне; любой размер рисуется.
    go_to(&mut ui, &shot, "review.budget");
    assert!(seen_at(&shot, &mut ui, 100, 12).contains("Потолок ревью"));
    for (width, height) in [(1, 1), (20, 5), (60, 10)] {
        seen_at(&shot, &mut ui, width, height);
    }
    // Что в файле не прочиталось, видно.
    shot.skipped = vec!["config.json: не JSON — пропущено".into()];
    assert!(seen_at(&shot, &mut ui, 140, 40).contains("не JSON"));
    key(&mut ui, &shot, KeyCode::Tab);
    assert_eq!(ui.tab, Tab::Tasks, "по кругу");
}

#[test]
fn enter_switches_what_the_chosen_file_says_not_what_wins() {
    let files = [(Origin::Project, r#"{"queue":{"ask":true}}"#), (Origin::Person, r#"{"queue":{"ask":false}}"#)];
    let (shot, mut ui) = prefs(&files);
    go_to(&mut ui, &shot, "queue.ask");
    assert_eq!(key(&mut ui, &shot, KeyCode::Enter), set("queue.ask", Some(Value::Bool(true)), false));
}

#[test]
fn a_personal_number_goes_to_the_own_file_after_p() {
    let (shot, mut ui) = prefs(&[]);
    go_to(&mut ui, &shot, "retro.every");
    press(&mut ui, &shot, 'P');
    assert_eq!(key(&mut ui, &shot, KeyCode::Enter), None);
    ui.paste("3");
    let three = key(&mut ui, &shot, KeyCode::Enter);
    assert!(matches!(&three, Some(Action::Set { key: "retro.every", shared: false, .. })), "{three:?}");
}

#[test]
fn a_setting_is_switched_picked_typed_and_reset() {
    let (shot, mut ui) = prefs(&[(Origin::Person, r#"{"queue":{"ask":true}}"#)]);
    go_to(&mut ui, &shot, "queue.ask");
    assert_eq!(key(&mut ui, &shot, KeyCode::Enter), set("queue.ask", Some(Value::Bool(false)), false));
    assert_eq!(press(&mut ui, &shot, 'г'), set("queue.ask", None, false));
    press(&mut ui, &shot, 'P');
    assert_eq!(key(&mut ui, &shot, KeyCode::Enter), set("queue.ask", Some(Value::Bool(false)), true));
    assert_eq!(press(&mut ui, &shot, 'u'), None, "в файле проекта её нет");
    assert!(ui.flash.as_deref().is_some_and(|f| f.contains("нечего убирать")), "{:?}", ui.flash);
    press(&mut ui, &shot, 'P');

    // Список раскрывается под строкой; Esc отменяет и не закрывает экран.
    go_to(&mut ui, &shot, "models.medium");
    assert_eq!(key(&mut ui, &shot, KeyCode::Enter), None);
    let screen = seen_at(&shot, &mut ui, 140, 100);
    let at = |word: &str| screen.lines().position(|l| l.contains(word)).unwrap_or_else(|| panic!("{word}: {screen}"));
    assert!(at("○ fable") > at("Средняя задача") && at("○ fable") < at("Сложная задача"), "{screen}");
    assert!(screen.contains("● sonnet"), "отмечено нынешнее: {screen}");
    assert_eq!(key(&mut ui, &shot, KeyCode::Esc), None);
    assert!(!seen_at(&shot, &mut ui, 140, 100).contains("○ fable"));
    key(&mut ui, &shot, KeyCode::Enter);
    key(&mut ui, &shot, KeyCode::Down);
    let opus = Some(Value::Text("opus".into()));
    assert_eq!(key(&mut ui, &shot, KeyCode::Enter), set("models.medium", opus, false));
    // Своё имя модели набирают в поле.
    key(&mut ui, &shot, KeyCode::Enter);
    for _ in 0..10 {
        key(&mut ui, &shot, KeyCode::Down);
    }
    assert_eq!(key(&mut ui, &shot, KeyCode::Enter), None);
    for _ in 0.."sonnet".len() {
        key(&mut ui, &shot, KeyCode::Backspace);
    }
    ui.paste("claude-x-1");
    let full = Some(Value::Text("claude-x-1".into()));
    assert_eq!(key(&mut ui, &shot, KeyCode::Enter), set("models.medium", full, false));

    // Число: отказ называет причину и оставляет поле открытым.
    go_to(&mut ui, &shot, "queue.parallel");
    assert_eq!(key(&mut ui, &shot, KeyCode::Enter), None);
    key(&mut ui, &shot, KeyCode::Backspace);
    press(&mut ui, &shot, '9');
    assert_eq!(key(&mut ui, &shot, KeyCode::Enter), None);
    let screen = seen_at(&shot, &mut ui, 140, 80);
    assert!(screen.contains("целое от 1 до 3") && screen.contains("«9» не подходит"), "{screen}");
    assert!(screen.contains("› 9"), "{screen}");
    assert_eq!(key(&mut ui, &shot, KeyCode::Tab), None, "пока набирают, вкладка не меняется");
    key(&mut ui, &shot, KeyCode::Backspace);
    press(&mut ui, &shot, '2');
    assert_eq!(key(&mut ui, &shot, KeyCode::Enter), set("queue.parallel", Some(Value::Int(2)), false));
    key(&mut ui, &shot, KeyCode::Enter);
    press(&mut ui, &shot, 'q');
    assert_eq!(key(&mut ui, &shot, KeyCode::Esc), None);
    assert_eq!(press(&mut ui, &shot, 'q'), Some(Action::Quit));
}

#[test]
fn weakening_a_check_needs_a_yes() {
    let (shot, mut ui) = prefs(&[]);
    go_to(&mut ui, &shot, "review.enabled");
    assert_eq!(key(&mut ui, &shot, KeyCode::Enter), None);
    assert!(seen_at(&shot, &mut ui, 140, 60).contains("ослабляет проверки"));
    assert_eq!(press(&mut ui, &shot, 'x'), None, "другая клавиша — нет");
    assert_eq!(press(&mut ui, &shot, 'y'), None, "подтверждать уже нечего");
    key(&mut ui, &shot, KeyCode::Enter);
    assert_eq!(press(&mut ui, &shot, 'н'), set("review.enabled", Some(Value::Bool(false)), false));

    // Меньше кругов — тоже; сброс, который их вернёт, и усиление идут сразу.
    let (shot, mut ui) = prefs(&[(Origin::Person, r#"{"review":{"rounds":2}}"#)]);
    go_to(&mut ui, &shot, "review.rounds");
    let typed = |ui: &mut Ui, digit| {
        key(ui, &shot, KeyCode::Enter);
        key(ui, &shot, KeyCode::Backspace);
        press(ui, &shot, digit);
        key(ui, &shot, KeyCode::Enter)
    };
    assert_eq!(typed(&mut ui, '1'), None);
    assert_eq!(press(&mut ui, &shot, 'y'), set("review.rounds", Some(Value::Int(1)), false));
    assert_eq!(typed(&mut ui, '3'), set("review.rounds", Some(Value::Int(3)), false));
    assert_eq!(press(&mut ui, &shot, 'u'), set("review.rounds", None, false));

    // Проект усилил сверх человека: сброс его значения ослабляет.
    let (shot, mut ui) =
        prefs(&[(Origin::Project, r#"{"review":{"rounds":3}}"#), (Origin::Person, r#"{"review":{"rounds":1}}"#)]);
    go_to(&mut ui, &shot, "review.rounds");
    press(&mut ui, &shot, 'P');
    assert_eq!(press(&mut ui, &shot, 'u'), None);
    assert_eq!(press(&mut ui, &shot, 'y'), set("review.rounds", None, true));
}

#[test]
fn what_was_written_but_does_not_act_is_said() {
    let files = [layer(Origin::Project, r#"{"review":{"rounds":3}}"#).0];
    let rounds = find("review.rounds").unwrap();
    let said = saved(rounds, Some(&Value::Int(3)), true, &files);
    assert_eq!(said, "записано: этот проект");
    let said = saved(rounds, Some(&Value::Int(2)), false, &files);
    assert!(said.contains("здесь действует 3 — этот проект") && !said.contains("усилить"), "{said}");
    let files = [layer(Origin::Project, r#"{"review":{"enabled":false}}"#).0];
    let said = saved(find("review.enabled").unwrap(), Some(&Value::Bool(false)), true, &files);
    assert!(said.contains("действует да — умолчание: проект может только усилить"), "{said}");
    let said = saved(rounds, None, false, &[]);
    assert_eq!(said, "убрано из «все проекты»; действует 3 — умолчание");
}

fn frame(shot: &Shot, ui: &mut Ui, width: u16) -> ratatui::buffer::Buffer {
    // Все настройки и открытый список тем: на меньшей высоте образцы последних уже не видны.
    let mut terminal = Terminal::new(TestBackend::new(width, 140)).unwrap();
    terminal.draw(|f| draw(f, shot, ui)).unwrap();
    terminal.backend().buffer().clone()
}

fn set_up(json: &str) -> Vec<Layer> {
    vec![layer(Origin::Person, json).0]
}

/// Где на экране начинается текст: столбец и строка.
fn found(buffer: &ratatui::buffer::Buffer, text: &str) -> (usize, usize) {
    let width = usize::from(buffer.area.width);
    let lines = buffer.content().chunks(width);
    let mut lines = lines.map(|l| l.iter().map(|c| c.symbol()).collect::<String>()).enumerate();
    lines.find_map(|(y, l)| l.find(text).map(|at| (l[..at].chars().count(), y))).unwrap_or_else(|| panic!("нет {text}"))
}

#[test]
fn every_theme_repaints_every_tab_and_the_terminal_one_keeps_its_colors() {
    let named = [Color::Yellow, Color::Cyan, Color::Green, Color::Red, Color::LightBlue];
    for name in ["terminal", "nord", "gruvbox", "solarized", "dracula"] {
        let mut shot = shot();
        shot.files = set_up(&format!(r#"{{"ui":{{"theme":"{name}"}}}}"#));
        let mut ui = Ui::default();
        for tab in ["задачи", "настройки"] {
            let buffer = frame(&shot, &mut ui, 140);
            let cells = buffer.content();
            let plain = cells.iter().any(|c| named.contains(&c.fg));
            let themed = cells.iter().any(|c| matches!(c.fg, Color::Rgb(..)));
            let as_terminal = name == "terminal";
            assert_eq!((plain, themed), (as_terminal, !as_terminal), "{name}, {tab}");
            // Рамка: бледная у терминала, своим цветом у темы.
            let corner = cells.iter().find(|c| c.symbol() == "╭").unwrap();
            assert_eq!(corner.modifier.contains(Modifier::DIM), as_terminal, "{name}, {tab}");
            key(&mut ui, &shot, KeyCode::Tab);
        }
    }
}

#[test]
fn the_chosen_row_is_calm_and_is_seen_without_color_too() {
    for name in ["terminal", "nord", "gruvbox", "solarized", "dracula"] {
        let mut shot = shot();
        // Второй такой же знак, с которым сравнить.
        shot.queue.as_mut().unwrap().parked.push(parked("e", Why::Ended));
        shot.files = set_up(&format!(r#"{{"ui":{{"theme":"{name}"}}}}"#));
        let buffer = frame(&shot, &mut on("b"), 140);
        let row = |text: &str| {
            let (at, y) = found(&buffer, text);
            (at, buffer.content()[y * 140..(y + 1) * 140].to_vec())
        };
        let (at, chosen) = row("b  Задача b");
        let (sign, text) = (&chosen[at - 2], &chosen[at]);
        assert_eq!((chosen[at - 3].symbol(), sign.symbol()), ("▌", "●"), "{name}: черта видна и без цвета");
        assert!(text.modifier.contains(Modifier::BOLD) && !text.modifier.contains(Modifier::REVERSED), "{name}");
        assert!(
            text.bg != Color::Reset && text.fg != Color::Reset,
            "{name}: свои и фон, и текст — читается в любой теме"
        );
        // Знак того же цвета, что у такой же задачи без курсора.
        let (at, other) = row("e  Задача e");
        assert_eq!((sign.fg, other[at - 2].symbol()), (other[at - 2].fg, "●"), "{name}");
        assert_ne!(sign.bg, other[at - 2].bg, "{name}");

        // Бледное справа на сером фоне не прочесть: под курсором оно обычное.
        let mut shot = long_names();
        shot.files = set_up(&format!(r#"{{"ui":{{"theme":"{name}"}}}}"#));
        for (issue, dim) in [("shop-1.1", true), ("shop-1.2", false)] {
            let buffer = frame(&shot, &mut on(issue), 140);
            let (_, y) = found(&buffer, "1.2   Чат");
            let row = &buffer.content()[y * 140..y * 140 + 80];
            let stage = row.iter().rfind(|c| c.symbol() == "м").unwrap();
            assert_eq!(stage.modifier.contains(Modifier::DIM), dim, "{name}, {issue}");
        }
    }
}

#[test]
fn the_theme_setting_shows_samples_of_each_theme() {
    let (mut shot, mut ui) = prefs(&[]);
    shot.files = set_up(r#"{"ui":{"theme":"nord"}}"#);
    go_to(&mut ui, &shot, "ui.theme");
    key(&mut ui, &shot, KeyCode::Enter);
    let buffer = frame(&shot, &mut ui, 140);
    let sample = |text: &str| {
        let (_, y) = found(&buffer, text);
        let row = &buffer.content()[y * 140..(y + 1) * 140];
        row.iter().filter(|c| c.symbol() == "■").map(|c| c.fg).collect::<Vec<_>>()
    };
    let nord = sample("Тема   ");
    assert_eq!(nord.len(), 5);
    assert_eq!(sample("● nord"), nord);
    assert_eq!(sample("○ terminal"), [3, 6, 2, 1, 12].map(Color::Indexed), "выбранная тема образцы не красит");
    assert_ne!(sample("○ dracula"), nord);
}

#[test]
fn the_card_goes_right_or_under_the_list_and_the_list_width_is_set() {
    let mut shot = shot();
    let auto = |shot: &Shot| {
        let buffer = frame(shot, &mut on("b"), 200);
        found(&buffer, "╭ b ─")
    };
    assert_eq!(auto(&shot), (120, 4), "списку — больше половины");
    shot.files = set_up(r#"{"ui":{"list_width":20}}"#);
    assert_eq!(auto(&shot), (40, 4));
    shot.files = set_up(r#"{"ui":{"card":"bottom","list_width":20}}"#);
    let (x, y) = auto(&shot);
    assert!(x == 0 && y > 7, "{x} {y}");
}

#[test]
fn the_list_of_keys_tells_where_the_session_opens() {
    let mut shot = shot();
    shot.tabs = true;
    let page = all_keys(&shot);
    assert!(shot.opens_inside() && page.contains("Сессия, назад Ctrl+]"), "без настройки — внутри: {page}");
    assert!(page.contains(" O ") && page.contains("Сессия: весь экран"), "{page}");
    shot.files = set_up(r#"{"ui":{"open":"here"}}"#);
    let page = all_keys(&shot);
    assert!(page.contains("Сессия (назад — Ctrl+Z)") && !page.contains("Сессия: весь экран"), "{page}");
    shot.files = set_up(r#"{"ui":{"open":"tab"}}"#);
    assert!(shot.opens_tab() && all_keys(&shot).contains("Сессия вкладкой"));
    shot.tabs = false;
    assert!(!shot.opens_tab() && !shot.opens_inside());
    assert!(all_keys(&shot).contains("Ctrl+Z"), "терминал без вкладок — поверх");
}

fn chord(ui: &mut Ui, shot: &Shot, c: char) -> Option<Action> {
    ui.press(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL), shot)
}

fn open_sa() -> Option<Action> {
    Some(Action::Open { session: "sa".into() })
}

/// Кому идёт ввод и на весь ли экран окошко; `None` — окошка нет.
fn seat(ui: &Ui) -> Option<(bool, bool)> {
    ui.attached.as_ref().map(|a| (a.typing, a.full))
}

#[test]
fn an_open_session_takes_every_key_until_ctrl_bracket() {
    let shot = shot();
    for opens in [KeyCode::Char('o'), KeyCode::Char('щ'), KeyCode::Enter] {
        let mut ui = on("a");
        seen(&shot, &mut ui);
        assert_eq!(key(&mut ui, &shot, opens), open_sa(), "{opens:?}");
        assert_eq!(seat(&ui), Some((true, false)));
        let screen = seen(&shot, &mut ui);
        let (list, pane) = halves(&screen);
        assert!(list.contains("Задача a") && pane.starts_with('┏'), "{screen}");
        assert!(pane.contains("Сессия sa · a") && pane.contains("Ввод идёт агенту · Ctrl+] — к списку"), "{screen}");
    }
    let mut ui = on("a");
    press(&mut ui, &shot, 'o');
    // Всё, в том числе клавиши самого экрана и Claude Code.
    for (code, mods) in [
        (KeyCode::Char('q'), KeyModifiers::NONE),
        (KeyCode::Esc, KeyModifiers::NONE),
        (KeyCode::Tab, KeyModifiers::NONE),
        (KeyCode::Char('c'), KeyModifiers::CONTROL),
        (KeyCode::Char('o'), KeyModifiers::CONTROL),
        (KeyCode::Char('f'), KeyModifiers::CONTROL),
    ] {
        let typed = KeyEvent::new(code, mods);
        assert_eq!(ui.press(typed, &shot), Some(Action::Type { key: typed }));
    }
    // Без расширенной клавиатуры Ctrl+] приходит как Ctrl+5, в русской раскладке — как Ctrl+ъ.
    for c in [']', '5', 'ъ'] {
        let mut ui = on("a");
        press(&mut ui, &shot, 'o');
        assert_eq!(chord(&mut ui, &shot, c), None, "{c}");
        assert_eq!(seat(&ui), Some((false, false)));
        let screen = seen(&shot, &mut ui);
        let (_, pane) = halves(&screen);
        assert!(pane.starts_with('╭') && pane.contains("Ввод у списка"), "окошко на месте: {screen}");
        assert!(screen.lines().last().unwrap().contains("закрыть окошко"), "{screen}");
        // Та же сессия не открывается второй раз.
        assert_eq!(press(&mut ui, &shot, 'o'), None);
        assert_eq!(seat(&ui), Some((true, false)));
    }
}

#[test]
fn the_window_expands_by_shift_and_closes_when_another_task_is_chosen() {
    let shot = shot();
    let mut ui = on("a");
    seen(&shot, &mut ui);
    assert_eq!(press(&mut ui, &shot, 'O'), None);
    assert!(ui.flash.as_deref().unwrap().contains("сначала откройте"), "{:?}", ui.flash);
    press(&mut ui, &shot, 'o');
    chord(&mut ui, &shot, ']');
    for big in ['O', 'Щ'] {
        assert_eq!(press(&mut ui, &shot, big), None);
        assert_eq!(seat(&ui), Some((false, true)));
        let screen = seen(&shot, &mut ui);
        assert!(screen.starts_with('╭') && !screen.contains("Задача b"), "на весь экран: {screen}");
        assert!(screen.contains("Ввод у списка · o агенту · O рядом"), "{screen}");
        // Списка не видно: его клавиши не двигают выбор вслепую.
        press(&mut ui, &shot, 'j');
        assert_eq!(seat(&ui), Some((false, true)));
        press(&mut ui, &shot, big);
        assert_eq!(seat(&ui), Some((false, false)));
    }
    press(&mut ui, &shot, 'O');
    press(&mut ui, &shot, 'o');
    assert_eq!(seat(&ui), Some((true, true)), "писать агенту можно и на весь экран");
    chord(&mut ui, &shot, ']');
    assert_eq!(seat(&ui), Some((false, false)));
    // Выход из программы — из списка, и агента он не трогает.
    assert_eq!(press(&mut ui, &shot, 'q'), Some(Action::Quit));
    press(&mut ui, &shot, 'j');
    assert_eq!(seat(&ui), None);
    let screen = seen(&shot, &mut ui);
    assert!(!screen.contains("Сессия sa"), "{screen}");

    let mut ui = on("a");
    press(&mut ui, &shot, 'o');
    chord(&mut ui, &shot, ']');
    seen(&shot, &mut ui);
    assert_eq!(key(&mut ui, &shot, KeyCode::Esc), None);
    assert_eq!(seat(&ui), None, "Esc закрывает окошко, а не экран");
}

#[test]
fn a_narrow_window_gives_the_session_the_whole_screen() {
    let shot = shot();
    let mut ui = on("a");
    seen_at(&shot, &mut ui, 109, 30);
    press(&mut ui, &shot, 'o');
    let screen = seen_at(&shot, &mut ui, 109, 30);
    assert!(screen.starts_with('┏') && !screen.contains("Задача b"), "{screen}");
    let beside = seen_at(&shot, &mut ui, 110, 30);
    assert!(!beside.starts_with('┏') && beside.contains("Задача b"), "{beside}");
    chord(&mut ui, &shot, ']');
    let list = seen_at(&shot, &mut ui, 109, 30);
    assert!(!list.contains("Сессия sa") && list.contains("Задача b"), "{list}");
    press(&mut ui, &shot, 'O');
    assert!(seen_at(&shot, &mut ui, 109, 30).starts_with('╭'));
    press(&mut ui, &shot, 'O');
    assert!(seen_at(&shot, &mut ui, 109, 30).contains("Задача b"));
}

#[test]
fn other_ways_of_opening_leave_the_screen_as_it_was() {
    let mut shot = shot();
    for open in ["here", "tab"] {
        shot.files = set_up(&format!(r#"{{"ui":{{"open":"{open}"}}}}"#));
        let mut ui = on("a");
        assert_eq!(press(&mut ui, &shot, 'o'), open_sa());
        assert_eq!(seat(&ui), None);
        assert_eq!(press(&mut ui, &shot, 'O'), None);
        assert_eq!(seat(&ui), None);
    }
}

#[test]
fn a_session_that_ended_or_did_not_open_is_told_in_words() {
    let shot = shot();
    let mut ui = on("a");
    seen(&shot, &mut ui);
    press(&mut ui, &shot, 'o');
    ui.closed(words::session_over("sa", 1, Some("No session found")));
    assert_eq!(seat(&ui), None);
    let screen = seen(&shot, &mut ui);
    assert!(screen.contains("сессия sa: claude attach закончился с кодом 1 — No session found"), "{screen}");
    assert!(screen.contains("Задача b") && screen.contains("╭ a "), "список и карточка целы: {screen}");
    assert!(words::session_over("sa", 0, None).contains("закрыта"));
}

/// Окошко с тем, что написала в нём команда.
fn with_session(width: u16, height: u16) -> String {
    let shot = mock();
    let mut ui = on("shop-16");
    seen_at(&shot, &mut ui, width, height);
    press(&mut ui, &shot, 'o');
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal
        .draw(|f| {
            draw(f, &shot, &mut ui);
            let area = ui.attached.as_ref().unwrap().area;
            let mut picture = Picture::new(area.height, area.width);
            picture.feed("> Верни деньги за заказ\r\n\r\n● Читаю app/Pay.php".as_bytes());
            picture.draw(area, f.buffer_mut());
        })
        .unwrap();
    let lines = terminal.backend().buffer().content().chunks(usize::from(width));
    lines.map(|l| l.iter().map(|c| c.symbol()).collect::<String>().trim_end().to_owned() + "\n").collect()
}

#[test]
fn the_session_at_140_by_40() {
    let expected = "\
\x20 Нужен ваш ответ                                                                                                                   магазин
 Очередь Оплата по частям · 1 из 7 готово                                                                      вся очередь: 0 с · 0 токенов
 ███████████████████◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░
 ( Все 7 ) Нужны вы 1  Идут 1  Ждут других 2  Начать 2  Ваши дела 1  Бэклог 0  Готово 1                                            f фильтр
╭ Задачи проекта ──────────────────────────────────────────────────────────────────╮┏ Сессия sa · shop-16 ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━┓
│ Нужно от вас · 1 — ответьте на вопрос: Какую скидку брать, если подходят две?    │┃> Верни деньги за заказ                               ┃
│ ● 14  Скидка по купону  ◆──○──○──○   Оплата по частям                            │┃                                                      ┃
│                                                                                  │┃● Читаю app/Pay.php                                   ┃
│ Идёт · 1 — агент работает                                                        │┃                                                      ┃
│▌● 16  Возврат денег     ◉──○──○──○   Оплата по частям                            │┃                                                      ┃
│  ╰─ 18  История платежей покупателя за всё время                                 │┃                                                      ┃
│                                                                                  │┃                                                      ┃
│ Можно начать · 2                                                                 │┃                                                      ┃
│ ▶ 17  Чек на почту                                               Оплата по частям│┃                                                      ┃
│  ╰─ 19  Письмо о просрочке платежа                                               │┃                                                      ┃
│ ▶ 20  Напоминание за день до списания денег с карты покупателя                   │┃                                                      ┃
│                                                                                  │┃                                                      ┃
│ Ваши дела, агент их не сделает · 1                                               │┃                                                      ┃
│ ◇ 7   Подписать договор с банком                                 Оплата по частям│┃                                                      ┃
│                                                                                  │┃                                                      ┃
│                                                                                  │┃                                                      ┃
│                                                                                  │┃                                                      ┃
│                                                                                  │┃                                                      ┃
│                                                                                  │┃                                                      ┃
│                                                                                  │┃                                                      ┃
│                                                                                  │┃                                                      ┃
│                                                                                  │┃                                                      ┃
│                                                                                  │┃                                                      ┃
│                                                                                  │┃                                                      ┃
│                                                                                  │┃                                                      ┃
│                                                                                  │┃                                                      ┃
│                                                                                  │┃                                                      ┃
│                                                                                  │┃                                                      ┃
│                                                                                  │┃                                                      ┃
│                                                                                  │┃                                                      ┃
│                                                                                  │┃                                                      ┃
│                                                                                  │┃                                                      ┃
│                                                                                  │┃                                                      ┃
╰──────────────────────────────────────────────────────────────────────────────────╯┗ Ввод идёт агенту · Ctrl+] — к списку ━━━━━━━━━━━━━━━━┛
 Ввод идёт агенту · Ctrl+] — к списку
";
    assert_eq!(with_session(140, 40), expected);
}

#[test]
fn the_session_at_90_by_34() {
    let expected = "\
┏ Сессия sa · shop-16 ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━┓
┃> Верни деньги за заказ                                                                 ┃
┃                                                                                        ┃
┃● Читаю app/Pay.php                                                                     ┃
┃                                                                                        ┃
┃                                                                                        ┃
┃                                                                                        ┃
┃                                                                                        ┃
┃                                                                                        ┃
┃                                                                                        ┃
┃                                                                                        ┃
┃                                                                                        ┃
┃                                                                                        ┃
┃                                                                                        ┃
┃                                                                                        ┃
┃                                                                                        ┃
┃                                                                                        ┃
┃                                                                                        ┃
┃                                                                                        ┃
┃                                                                                        ┃
┃                                                                                        ┃
┃                                                                                        ┃
┃                                                                                        ┃
┃                                                                                        ┃
┃                                                                                        ┃
┃                                                                                        ┃
┃                                                                                        ┃
┃                                                                                        ┃
┃                                                                                        ┃
┃                                                                                        ┃
┃                                                                                        ┃
┃                                                                                        ┃
┃                                                                                        ┃
┗ Ввод идёт агенту · Ctrl+] — к списку ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━┛
";
    assert_eq!(with_session(90, 34), expected);
}

#[test]
fn the_bottom_names_four_keys_whole() {
    let mut shot = shot();
    let keys = |shot: &Shot, ui: &mut Ui, width| line(&seen_at(shot, ui, width, 24), 23).to_owned();
    for queue in [shot.queue.clone(), None] {
        shot.queue = queue;
        for issue in ["a", "b", "c", "d", "e", "f", "g", "state:ready", "state:done"] {
            for width in [80, 120, 190] {
                let said = keys(&shot, &mut on(issue), width);
                assert!(said.starts_with("  ↑↓  выбор   "), "{issue}, {width}: {said}");
                assert!(said.contains("/  поиск    ?  ещё") || said.contains("/  поиск   ?  ещё"), "{issue}: {said}");
                assert!(said.chars().count() <= width.into() && !said.contains('…'), "{issue}, {width}: {said}");
            }
        }
    }
    shot.queue = self::shot().queue;
    let said = |issue| keys(&shot, &mut on(issue), 80);
    assert!(said("a").starts_with("  ↑↓  выбор   Enter  открыть сессию   /  поиск   ?  ещё "), "{}", said("a"));
    let folded = Fold { specs: [("state:ready".into(), false)].into(), ..Fold::default() };
    let shut = keys(&shot, &mut Ui { view: folded, ..on("state:ready") }, 80);
    assert!(shut.contains("Enter  раскрыть"), "{shut}");
    // Под отбором найденное видно всегда: сворачивать нечего, и потом раздел не окажется свёрнут.
    let mut ui = Ui { view: Fold { find: "задача c".into(), ..Fold::default() }, ..on("state:ready") };
    assert!(!keys(&shot, &mut ui, 80).contains("свернуть"), "{}", keys(&shot, &mut ui, 80));
    key(&mut ui, &shot, KeyCode::Left);
    ui.view.find.clear();
    assert!(seen(&shot, &mut ui).contains("▶ c  Задача c"), "{}", seen(&shot, &mut ui));
}

/// Полный список клавиш.
fn all_keys(shot: &Shot) -> String {
    let mut ui = Ui::default();
    press(&mut ui, shot, '?');
    seen_at(shot, &mut ui, 80, 24)
}

#[test]
fn all_the_keys_are_listed_by_a_question_mark_until_escape() {
    let mut shot = shot();
    shot.files = set_up(r#"{"keys":{"drop":"d","copy":"?"}}"#);
    let page = all_keys(&shot);
    for (key, what) in [("d", "Убрать задачу"), ("a", "Ответить"), ("Tab", "Настройки"), ("q", "Выход")]
    {
        let named = page.lines().any(|l| l.contains(&format!(" {key} ")) && l.contains(what));
        assert!(named, "{key} {what}: {page}");
    }
    for e in TABLE.iter().filter(|e| e.key.starts_with("keys.") && e.key != "keys.open") {
        assert!(page.contains(words::setting_title(e.key)), "{}: {page}", e.key);
    }
    for (key, what) in words::SERVICE_KEYS {
        assert!(page.contains(key) && page.contains(what), "на 80 столбцах видно целиком: {key} {what}: {page}");
    }
    assert_eq!(shot.key("copy"), 'y', "«?» служебная: в файле её не слушают");

    let mut ui = on("a");
    press(&mut ui, &shot, '?');
    for c in ['p', 'z', 'j'] {
        assert_eq!(press(&mut ui, &shot, c), None, "пока список открыт, клавиши только читают");
    }
    assert!(ui.help && ui.view.filter == Filter::All && ui.selected.as_deref() == Some("a"));
    assert_eq!(key(&mut ui, &shot, KeyCode::Esc), None, "Esc закрывает список, а не экран");
    assert!(!ui.help && seen(&shot, &mut ui).contains("Задачи проекта"));
    press(&mut ui, &shot, '?');
    key(&mut ui, &shot, KeyCode::Tab);
    assert!(!ui.help && ui.tab == Tab::Settings, "оттуда — в настройки, где клавиши меняют");
}

#[test]
fn a_new_key_is_awaited_on_enter_and_reset_by_u() {
    let (mut shot, mut ui) = prefs(&[]);
    go_to(&mut ui, &shot, "keys.drop");
    let screen = seen_at(&shot, &mut ui, 140, 96);
    assert!(screen.contains("Клавиши") && screen.contains("Убрать задачу"), "{screen}");
    let text = |t: &'static str| Value::Text(t.into());
    // Занятая и служебная не принимаются, и названо, чья она.
    for (code, whose) in [
        (KeyCode::Char('p'), "keys.pause"),
        (KeyCode::Char('з'), "keys.pause"),
        (KeyCode::Char('q'), "выход"),
        (KeyCode::Tab, "служебная"),
        (KeyCode::Down, "служебная"),
        (KeyCode::Enter, "служебная"),
    ] {
        assert_eq!(key(&mut ui, &shot, KeyCode::Enter), None);
        assert!(seen_at(&shot, &mut ui, 140, 96).contains("Нажмите новую клавишу"));
        assert_eq!(key(&mut ui, &shot, code), None, "{code:?}");
        assert!(ui.flash.as_deref().is_some_and(|f| f.contains(whose)), "{code:?}: {:?}", ui.flash);
        assert_eq!(ui.tab, Tab::Settings);
    }
    key(&mut ui, &shot, KeyCode::Enter);
    assert_eq!(key(&mut ui, &shot, KeyCode::Esc), None);
    assert!(!seen_at(&shot, &mut ui, 140, 96).contains("Нажмите новую клавишу"));
    // Клавиши пишутся только в ваш файл, что бы ни выбрали клавишей P.
    press(&mut ui, &shot, 'P');
    key(&mut ui, &shot, KeyCode::Enter);
    assert_eq!(press(&mut ui, &shot, 'в'), set("keys.drop", Some(text("d")), false));
    shot.files = set_up(r#"{"keys":{"drop":"d"}}"#);
    assert_eq!(press(&mut ui, &shot, 'u'), set("keys.drop", None, false));
    shot.files = set_up(r#"{"keys":{"drop":"d","pause":"x"}}"#);
    assert_eq!(press(&mut ui, &shot, 'u'), None, "умолчание занято");
    assert!(ui.flash.as_deref().is_some_and(|f| f.contains("keys.pause")), "{:?}", ui.flash);
}

#[test]
fn reassigned_keys_act_and_are_shown_and_the_old_ones_do_nothing() {
    let mut shot = shot();
    shot.files = set_up(
        r#"{"keys":{"drop":"d","pause":"x","answer":"e","search":"i","start":"u","closed":"s","ready":"m","groups":"w"}}"#,
    );
    let mut ui = on("b");
    let screen = seen(&shot, &mut ui);
    assert!(screen.contains(" i  поиск"), "{screen}");
    assert_eq!(press(&mut ui, &shot, 'a'), None);
    assert_eq!(ui.input, None);
    assert_eq!(press(&mut ui, &shot, 'p'), None);
    assert_eq!(press(&mut ui, &shot, 'ч'), Some(Action::Pause), "x в русской раскладке");
    assert_eq!(press(&mut ui, &shot, 'd'), Some(Action::Drop { issue: "b".into() }));
    press(&mut ui, &shot, 'e');
    assert!(ui.input.is_some());
    // Набранное в ответе не переводится.
    press(&mut ui, &shot, 'x');
    assert_eq!(ui.input.as_ref().map(|(_, t)| t.as_str()), Some("x"));
    key(&mut ui, &shot, KeyCode::Esc);

    shot.queue = None;
    let screen = seen(&shot, &mut ui);
    assert!(screen.contains("i  поиск"), "{screen}");
    let all = all_keys(&shot);
    for (key, what) in [("s", "Фильтр «Готово»"), ("m", "Фильтр «Начать»"), ("w", "Вид: список, канбан")]
    {
        assert!(all.lines().any(|l| l.contains(&format!(" {key} ")) && l.contains(what)), "{key} {what}: {all}");
    }
    for old in ['/', '.', 'z', 'g', 'v'] {
        press(&mut ui, &shot, old);
        assert!(!ui.finding && ui.view.filter == Filter::All && ui.view.by == By::State, "{old}");
    }
    press(&mut ui, &shot, 's');
    assert!(ui.view.filter == Filter::Done && ui.confirm.is_none(), "s теперь показывает закрытые");
    (ui.view.filter, ui.selected, ui.under) = (Filter::All, Some("c".into()), String::new());
    press(&mut ui, &shot, 'u');
    assert!(ui.flash.as_deref().is_some_and(|f| f.contains("u — да")), "{:?}", ui.flash);
    assert_eq!(press(&mut ui, &shot, 'г'), Some(Action::Run { epic: "c".into() }));
    press(&mut ui, &shot, 'i');
    assert!(ui.finding);
}

#[test]
fn queue_on_the_previous_program_is_named_in_one_line() {
    let line = "Очередь идёт на прежней версии bdvr. Перейти: bdvr pause, дождаться начатых, bdvr resume";
    assert!(!seen(&shot(), &mut Ui::default()).contains("прежней версии"));
    let old = Shot { outdated: true, ..shot() };
    assert!(seen(&old, &mut Ui::default()).contains(line), "{}", seen(&old, &mut Ui::default()));
    // Чего очередь ждёт от человека, эта строка не заслоняет.
    let mut stands = Shot { outdated: true, ..shot() };
    stands.queue.as_mut().unwrap().pause = Some(Pause::Whole { error: "прочтите код".into() });
    stands.queue.as_mut().unwrap().jobs.clear();
    let said = seen(&stands, &mut Ui::default());
    assert!(said.contains("Очередь стоит: задачи сделаны, но не всё: прочтите код · bdvr прежней версии"), "{said}");
}

#[test]
fn a_task_at_work_tells_how_long_it_goes_and_whether_the_agent_is_alive() {
    let dir = tempfile::TempDir::new().unwrap();
    let at = dir.path().join("projects/p");
    std::fs::create_dir_all(&at).unwrap();
    let message = json!({"id": "m1", "model": "claude-opus-5-5", "content": [{"type": "text", "text": "Смотрю"}]});
    let line = json!({"type": "assistant", "timestamp": t(20), "message": message}).to_string() + "\n";
    std::fs::write(at.join("full.jsonl"), line).unwrap();
    let mut journal = Journal::default();
    journal.read(dir.path(), "full");
    let mut shot = shot();
    shot.journals.insert("sa".into(), journal);

    shot.now = t(23);
    let working = card(&shot, "a");
    assert!(working.contains("Работает") && !working.contains("олчит"), "{working}");
    assert!(working.contains("идёт 3 мин") && working.contains("писал в журнал 3 мин назад"), "{working}");

    shot.now = t(50);
    let (list, beside) = halves(&seen(&shot, &mut on("a")));
    assert!(list.contains("молчит 30 мин") && !list.contains("агент работает"), "{list}");
    assert!(beside.contains("Молчит 30 мин") && !beside.contains("Работает"), "{beside}");

    // Из получаса молчания компьютер спал 27 минут.
    shot.sleeps = vec![(t(21), t(48))];
    let woke = card(&shot, "a");
    assert!(woke.contains("Работает") && !woke.contains("олчит"), "{woke}");
    assert!(woke.contains("идёт 3 мин") && woke.contains("сон компьютера"), "{woke}");
}

/// c можно брать, но очередь начнёт её позже.
fn delayed(why: Reason) -> Shot {
    Shot { delays: vec![Delay { why, tasks: vec!["c".into()] }], ..shot() }
}

fn week() -> Reason {
    let window = Window { span: Span::Week, model: None, used: 90.0, resets: t(60) };
    Reason::WeekLimit { window, limit: 85, until: t(61) }
}

#[test]
fn a_delayed_ready_task_says_why_and_till_when_instead_of_can_start() {
    let until = t(60);
    let window = Window { span: Span::Week, model: None, used: 100.0, resets: until };
    let at = words::clock(until);
    for (why, said) in [
        (Reason::Spent { window: window.clone(), until }, format!("лимит потрачен: с {at}")),
        (Reason::Pace { window, until }, format!("опережает темп: с {at}")),
        (week(), format!("предел недели: сброс {at}")),
        (Reason::Disk { free: 1, need: 2 }, "мало места на диске".to_owned()),
        (Reason::Session { session: "x0".into() }, "занята сессией x0".to_owned()),
        (Reason::Machine { strain: Strain::Load }, "компьютер перегружен".to_owned()),
        (Reason::Machine { strain: Strain::Memory }, "не хватает памяти".to_owned()),
        (Reason::File { with: "a".into(), path: "src/x.rs".into() }, "общий файл с a".to_owned()),
    ] {
        let (list, card) = halves(&seen(&delayed(why), &mut on("c")));
        assert!(list.contains(&format!("Можно начать · 1 — {said}")), "{said}\n{list}");
        assert!(card.contains("Готова, но подождёт: "), "{card}");
    }
}

#[test]
fn a_delay_is_named_where_the_queue_explains_itself_with_the_count() {
    let mut shot = delayed(week());
    shot.delays[0].tasks.push("c2".into());
    let text = seen_at(&shot, &mut Ui::default(), 80, 25);
    let news = text.lines().find(|l| l.contains("Ждут 2")).unwrap_or_else(|| panic!("{text}"));
    assert!(news.contains("предел недели 85%"), "{news}");
    assert!(news.contains("bdvr config set queue.week_limit <N>, bdvr resume"), "{news}");
    assert!(news.trim_end().ends_with('…'), "{news}");
    assert!(text.contains("Задачи проекта") && text.contains("Задача c"), "список на месте: {text}");

    let text = seen(&delayed(Reason::Machine { strain: Strain::Load }), &mut Ui::default());
    assert!(text.contains("Ждёт 1: компьютер перегружен. "), "причина без второго «ждут»: {text}");
    let text = seen(&delayed(Reason::Disk { free: 1_000_000_000, need: 5_000_000_000 }), &mut Ui::default());
    assert!(text.contains("Ждёт 1: на диске свободно 1.0 ГБ"), "{text}");
    // Общий файл — обычный порядок, а не помеха: о нём говорит строка задачи.
    let text = seen(&delayed(Reason::File { with: "a".into(), path: "src/x.rs".into() }), &mut Ui::default());
    assert!(text.contains("общий файл с a") && !text.contains("Ждёт 1"), "{text}");

    shot.queue.as_mut().unwrap().pause = Some(Pause::User);
    let text = seen(&shot, &mut Ui::default());
    assert!(text.contains("начатые доводит") && text.contains("Ждут 2"), "{text}");
}

#[test]
fn without_a_driver_or_delays_nothing_is_said() {
    let nobody = Shot { running: false, ..delayed(week()) };
    let gone = Shot { queue: None, ..delayed(week()) };
    for shot in [nobody, gone, shot()] {
        let text = seen(&shot, &mut Ui::default());
        assert!(!text.contains("предел недели") && !text.contains("Ждёт 1"), "{text}");
        assert!(text.contains("Можно начать · ") && !text.contains("Можно начать · 1 —"), "{text}");
    }
}

fn marked(ui: &Ui) -> Vec<&str> {
    ui.marked.iter().map(String::as_str).collect()
}

fn said(ui: &Ui) -> &str {
    ui.flash.as_deref().unwrap_or_default()
}

#[test]
fn space_marks_tasks_and_escape_clears_the_marks() {
    let mut shot = shot();
    shot.queue = None;
    let mut ui = on("c");
    press(&mut ui, &shot, ' ');
    assert_eq!((marked(&ui), ui.selected.as_deref()), (vec!["c"], Some("d")), "отмечена и курсор дальше");
    press(&mut ui, &shot, ' ');
    assert_eq!(marked(&ui), ["c", "d"]);
    for by in [By::State, By::Specs, By::Groups] {
        ui.view.by = by;
        let screen = seen(&shot, &mut ui);
        assert!(screen.contains("▣ c  Задача c") && screen.contains("▣ d  Задача d"), "{by:?}: {screen}");
        assert!(screen.contains(" отмечено: 2   s  начать очередь на них "), "{by:?}: {screen}");
    }
    ui.view.by = By::State;
    ui.selected = Some("c".into());
    press(&mut ui, &shot, ' ');
    assert_eq!(marked(&ui), ["d"], "второй раз снимает");
    assert_eq!(key(&mut ui, &shot, KeyCode::Esc), None, "Esc снимает отметки, а не закрывает экран");
    assert!(marked(&ui).is_empty() && !seen(&shot, &mut ui).contains("отмечено"));
    assert_eq!(key(&mut ui, &shot, KeyCode::Esc), Some(Action::Quit));
}

#[test]
fn epics_and_closed_tasks_are_not_marked() {
    let shot = project();
    let mut ui = by_specs("p-1");
    press(&mut ui, &shot, ' ');
    assert!(marked(&ui).is_empty() && said(&ui).contains("p-1 — эпик"), "{}", said(&ui));
    assert_eq!(press(&mut ui, &shot, 't'), None);
    assert!(ui.naming.is_none() && said(&ui).contains("p-1 — эпик"), "{}", said(&ui));

    let mut shot = self::shot();
    shot.queue = None;
    let mut ui = Ui { selected: Some("g".into()), ..Ui::default() };
    ui.view.filter = Filter::Done;
    seen(&shot, &mut ui);
    press(&mut ui, &shot, ' ');
    assert!(marked(&ui).is_empty() && said(&ui).contains("g закрыта"), "{}", said(&ui));
}

/// Снимок после обновления: у `gone` задачи больше нет, `closed` — закрыта.
fn refreshed(gone: &str, closed: &str) -> Shot {
    let task = |id: &str| json!({"id": id, "title": id, "status": if id == closed { "closed" } else { "open" }});
    let all: Vec<_> = ["a", "b", "c", "d"].into_iter().filter(|id| *id != gone).map(task).collect();
    let forest = Forest::new(serde_json::from_value(all.into()).unwrap());
    Shot { now: t(30), today: t(0), forest: Some(forest), ..Shot::default() }
}

#[test]
fn marks_survive_a_refresh_and_drop_the_gone_and_the_closed() {
    let shot = refreshed("", "");
    let mut ui = on("a");
    for _ in 0..3 {
        press(&mut ui, &shot, ' ');
    }
    seen(&refreshed("", ""), &mut ui);
    assert_eq!(marked(&ui), ["a", "b", "c"]);
    seen(&Shot::default(), &mut ui);
    assert_eq!(marked(&ui), ["a", "b", "c"], "задачи не прочитались — отметки ждут");
    seen(&refreshed("a", "b"), &mut ui);
    assert_eq!(marked(&ui), ["c"]);
}

#[test]
fn start_on_marked_tasks_is_asked_once() {
    let shot = refreshed("", "");
    let mut ui = on("a");
    press(&mut ui, &shot, ' ');
    press(&mut ui, &shot, ' ');
    assert_eq!(press(&mut ui, &shot, 's'), None);
    assert!(said(&ui).contains("отмеченных задачах (2)") && said(&ui).contains("с вопросом"), "{}", said(&ui));
    let run = Action::RunMarked { issues: vec!["a".into(), "b".into()] };
    assert_eq!(press(&mut ui, &shot, 's'), Some(run));

    // Пока спрашивали, состав отметок сменился: спросить заново.
    assert_eq!(press(&mut ui, &shot, 's'), None);
    assert_eq!(press(&mut ui, &refreshed("a", ""), 's'), None);
    assert!(said(&ui).contains("(1)"), "{}", said(&ui));

    let busy = Shot { queue: Some(Queue::new(Target::Project, t(0))), ..refreshed("", "") };
    assert_eq!(press(&mut ui, &busy, 's'), None);
    assert_eq!(press(&mut ui, &busy, 's'), None);
    assert!(said(&ui).contains("очередь уже есть"), "{}", said(&ui));
}

#[test]
fn a_group_is_written_from_the_marked_or_the_chosen_tasks() {
    let shot = refreshed("", "");
    let group = |name: &str, ids: &[&str]| {
        Some(Action::Group { name: name.into(), issues: ids.iter().map(ToString::to_string).collect() })
    };
    let mut ui = on("c");
    assert_eq!(press(&mut ui, &shot, 'е'), None, "t в русской раскладке");
    for c in "rel q".chars() {
        assert_eq!(press(&mut ui, &shot, c), None);
    }
    assert!(seen(&shot, &mut ui).contains("› rel q"));
    assert_eq!(key(&mut ui, &shot, KeyCode::Enter), None);
    assert!(said(&ui).contains("не годится") && ui.naming.is_some(), "имя можно поправить: {}", said(&ui));
    key(&mut ui, &shot, KeyCode::Backspace);
    key(&mut ui, &shot, KeyCode::Backspace);
    assert_eq!(key(&mut ui, &shot, KeyCode::Enter), group("rel", &["c"]));

    press(&mut ui, &shot, 't');
    assert_eq!(key(&mut ui, &shot, KeyCode::Enter), None, "пустое имя — отмена");
    assert!(ui.naming.is_none());
    press(&mut ui, &shot, 't');
    key(&mut ui, &shot, KeyCode::Esc);
    assert!(ui.naming.is_none());

    ui.selected = Some("a".into());
    press(&mut ui, &shot, ' ');
    press(&mut ui, &shot, ' ');
    press(&mut ui, &shot, 't');
    ui.paste("ui\n");
    assert_eq!(key(&mut ui, &shot, KeyCode::Enter), group("ui", &["a", "b"]));
}

#[test]
fn a_task_or_an_epic_is_deferred_after_a_question_and_a_deferred_one_is_returned() {
    let shot = project();
    let mut ui = on("p-1.1");
    assert_eq!(press(&mut ui, &shot, 'b'), None);
    assert!(ui.flash.as_deref().is_some_and(|f| f.contains("Отложить p-1.1? b — да")), "{:?}", ui.flash);
    assert_eq!(press(&mut ui, &shot, 'b'), Some(Action::Defer { issue: "p-1.1".into() }));
    // Другая клавиша снимает вопрос; русская раскладка называет ту же клавишу.
    for c in ['b', 'z', 'z'] {
        assert_eq!(press(&mut ui, &shot, c), None);
    }
    assert_eq!(press(&mut ui, &shot, 'и'), None, "спрашивает заново");
    assert_eq!(press(&mut ui, &shot, 'и'), Some(Action::Defer { issue: "p-1.1".into() }));
    // Эпик — и открытый, и отложенный.
    let mut ui = by_specs("p-1");
    press(&mut ui, &shot, 'b');
    assert_eq!(press(&mut ui, &shot, 'b'), Some(Action::Defer { issue: "p-1".into() }));
    let put_off = || Ui { view: Fold { filter: Filter::Backlog, ..Fold::default() }, ..on("p-2") };
    let mut ui = put_off();
    press(&mut ui, &shot, 'b');
    assert!(ui.flash.as_deref().is_some_and(|f| f.contains("Вернуть p-2 из отложенных?")), "{:?}", ui.flash);
    assert_eq!(press(&mut ui, &shot, 'b'), Some(Action::Undefer { issue: "p-2".into() }));
    assert!(seen(&shot, &mut put_off()).contains(" b  Вернуть из отложенных"));
    assert!(all_keys(&shot).contains("Отложить или вернуть"));
}

#[test]
fn a_led_a_closed_and_a_task_hidden_by_merge_are_not_deferred_and_the_reason_is_named() {
    let mut shot = shot();
    let all = json!([
        json!({"id": "a", "title": "Задача a", "status": "in_progress", "created_at": t(0)}),
        json!({"id": "g", "title": "Задача g", "status": "closed", "created_at": t(0)}),
        json!({"id": "m", "title": "Задача m", "status": "deferred", "labels": ["merging:s"], "created_at": t(0)}),
        // Влитая ею отложена без своей метки: возвращать её тоже нельзя.
        json!({"id": "s", "title": "Задача s", "status": "deferred", "created_at": t(0)}),
    ]);
    shot.forest = Some(Forest::new(serde_json::from_value(all).unwrap()));
    for (id, why) in [("a", "ведёт очередь"), ("g", "закрыта"), ("m", "bdvr merge"), ("s", "bdvr merge")]
    {
        let mut ui = on(id);
        // Спрятанные на время merge отложены: они в бэклоге.
        ui.view.filter = match id {
            "a" => Filter::All,
            "g" => Filter::Done,
            _ => Filter::Backlog,
        };
        for _ in 0..2 {
            assert_eq!(press(&mut ui, &shot, 'b'), None, "{id}");
            assert!(ui.flash.as_deref().is_some_and(|f| f.contains(why)), "{id}: {:?}", ui.flash);
        }
    }
    // Очередь остановила сессию, но задачу не отпустила.
    shot.queue.as_mut().unwrap().jobs[0].stopped = true;
    let mut ui = on("a");
    press(&mut ui, &shot, 'b');
    assert!(ui.flash.as_deref().is_some_and(|f| f.contains("ведёт очередь")), "{:?}", ui.flash);
    // Строка «Без этапа» — не задача.
    let mut ui = by_specs("");
    assert_eq!(press(&mut ui, &shot, 'b'), None);
    assert!(ui.flash.as_deref().is_some_and(|f| f.contains("задачу или эпик")), "{:?}", ui.flash);
}

/// Такую очередь вернёт сама, а статус `deferred` при этом не смотрит: «отложена» было бы неправдой.
#[test]
fn a_parked_task_the_queue_returns_by_itself_is_not_deferred() {
    let until = "2030-01-01T00:00:00Z".parse().unwrap();
    for why in [Why::Limit { until }, Why::Server { until }, Why::Ready, Why::Recheck, Why::Dialog, Why::Silent] {
        let mut shot = project();
        shot.queue = Some(Queue { parked: vec![parked("p-1.1", why.clone())], ..Queue::new(Target::Project, t(0)) });
        let mut ui = on("p-1.1");
        for _ in 0..2 {
            assert_eq!(press(&mut ui, &shot, 'b'), None, "{why:?}");
        }
        assert!(ui.flash.as_deref().is_some_and(|f| f.contains("ведёт очередь")), "{why:?}: {:?}", ui.flash);
    }
}

#[test]
fn the_id_of_the_chosen_task_is_copied_and_control_characters_are_refused() {
    let mut shot = project();
    assert_eq!(press(&mut on("p-1.1"), &shot, 'y'), Some(Action::Copy { issue: "p-1.1".into() }));
    assert_eq!(press(&mut by_specs("p-1"), &shot, 'н'), Some(Action::Copy { issue: "p-1".into() }));
    assert!(all_keys(&shot).contains("Скопировать ID"));
    let bad = json!([{"id": "x\u{1b}]0;y\u{7}", "title": "Злая", "status": "open", "created_at": t(0)}]);
    shot.forest = Some(Forest::new(serde_json::from_value(bad).unwrap()));
    let mut ui = on("x\u{1b}]0;y\u{7}");
    assert_eq!(press(&mut ui, &shot, 'y'), None);
    let said = ui.flash.unwrap_or_default();
    assert!(said.contains("не копируется") && !said.chars().any(char::is_control), "{said:?}");
}

#[test]
fn the_command_that_opens_the_session_is_copied_only_while_there_is_one() {
    let mut shot = shot();
    let copy = Some(Action::CopyCommand { session: "sa".into() });
    assert_eq!(press(&mut on("a"), &shot, 'Y'), copy);
    assert_eq!(press(&mut on("a"), &shot, 'Н'), copy);
    let page = all_keys(&shot);
    assert!(page.contains("Скопировать команду входа"), "{page}");
    for issue in ["b", "c"] {
        let mut ui = on(issue);
        assert_eq!(press(&mut ui, &shot, 'Y'), None, "{issue}");
        let said = ui.flash.unwrap_or_default();
        assert!(said.contains("нет работающей сессии"), "{issue}: {said:?}");
    }
    shot.files = set_up(r#"{"keys":{"copy_command":"u"}}"#);
    assert_eq!(press(&mut on("a"), &shot, 'u'), copy);
    assert_eq!(press(&mut on("a"), &shot, 'Y'), None);
}

#[test]
fn the_last_thing_an_agent_said_is_a_second_line_under_its_task_on_a_tall_screen() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("projects").join("-Users-a-shop");
    std::fs::create_dir_all(&project).unwrap();
    let said = json!({"type": "assistant", "timestamp": t(20).to_string(), "cwd": "/w", "message": {"id": "m1",
        "model": "claude-opus-5-5", "content": [{"type": "text", "text": "\nПишу\u{1b}[31m тест\tна возврат\nи всё"}]}});
    std::fs::write(project.join("sa.jsonl"), format!("{said}\n")).unwrap();
    let mut shot = shot();
    shot.journals.entry("sa".into()).or_default().read(dir.path(), "sa");
    let list = |shot: &Shot, height| halves(&seen_at(shot, &mut Ui::default(), 140, height)).0;
    let tall = list(&shot, 30);
    let at = tall.lines().position(|l| l.contains("Задача a")).unwrap();
    let next = tall.lines().nth(at + 1).unwrap();
    assert!(next.trim_matches(['│', ' ']) == "Пишу[31m тест    на возврат", "{tall}");
    assert!(!list(&shot, 29).contains("Пишу"), "{}", list(&shot, 29));

    // Начатое действие новее слов; саму команду показывает только карточка.
    let call = json!({"type": "assistant", "timestamp": t(21).to_string(), "cwd": "/w", "message": {"id": "m2",
        "model": "claude-opus-5-5", "content": [{"type": "tool_use", "id": "c1", "name": "Bash",
        "input": {"command": "curl -H key=secret", "description": "Проверяет оплату"}}]}});
    std::fs::write(project.join("sa.jsonl"), format!("{said}\n{call}\n")).unwrap();
    shot.journals.entry("sa".into()).or_default().read(dir.path(), "sa");
    let tall = list(&shot, 30);
    assert!(tall.contains("Проверяет оплату") && !tall.contains("Пишу") && !tall.contains("secret"), "{tall}");
}

fn past() -> Past {
    Past {
        name: "shop-pay".into(),
        title: "Оплата по частям".into(),
        tasks: 5,
        first_try: 4,
        steps: vec![(Phase::Works, 2520), (Phase::Checks, 600)],
        tokens: 4_200_000,
        into: Some("develop".into()),
        read: vec![Read {
            issue: "shop-pay".into(),
            title: String::new(),
            why: "здесь считают деньги".into(),
            files: vec!["src/pay.rs".into()],
            command: String::new(),
        }],
    }
}

#[test]
fn the_past_queue_opens_the_list() {
    let shot = Shot { queue: None, running: false, past: Some(past()), ..shot() };
    let (list, card) = halves(&seen(&shot, &mut on("past:")));
    let first = list.lines().nth(1).unwrap();
    assert!(first.contains("Итог очереди"), "{list}");
    for said in [
        "Оплата по частям",
        "Задач сделано: 5, с первого раза: 4",
        "Токены: 4,2 млн",
        "Влито в develop",
        "Время по шагам",
        "работа агента: 42 мин",
        "проверки: 10 мин",
        "Прочтите сами",
        "src/pay.rs",
        "здесь считают деньги",
    ] {
        assert!(card.contains(said), "нет «{said}»: {card}");
    }
    // Нечего читать — нет и строки; в узком окне ничего не падает.
    let quiet = Shot { past: Some(Past { read: Vec::new(), ..past() }), queue: None, ..self::shot() };
    let text = seen(&quiet, &mut on("past:"));
    assert!(text.contains("Итог очереди") && !text.contains("Прочтите сами"), "{text}");
    for (w, h) in [(1, 1), (10, 4), (40, 10), (80, 24)] {
        seen_at(&shot, &mut on("past:"), w, h);
    }
}

#[test]
fn the_past_queue_gives_way_to_the_next_one() {
    let with = Shot { past: Some(past()), ..shot() };
    assert!(!seen(&with, &mut Ui::default()).contains("Итог очереди"), "очередь идёт");
    let never = Shot { queue: None, running: false, ..shot() };
    assert!(!seen(&never, &mut Ui::default()).contains("Итог очереди"), "очереди не было");
    let found = Shot { queue: None, past: Some(past()), ..shot() };
    let mut ui = Ui::default();
    ui.view.find = "Задача".into();
    assert!(!seen(&found, &mut ui).contains("Итог очереди"), "поиск ищет задачи");
}

#[test]
fn a_ready_task_says_how_long_the_like_ones_took() {
    let task = |id: &str, level: &str| json!({"id": id, "title": "Чат", "status": "open", "labels": [format!("complexity:{level}")], "created_at": t(0)});
    let shot = Shot {
        forest: of(json!([task("shop-1", "medium"), task("shop-2", "hard")])),
        typical: vec![Typical { level: Level::Medium, secs: (720, 1800), tokens: Some(1_200_000) }],
        ..Shot::default()
    };
    let said = card(&shot, "shop-1");
    assert!(said.contains("Похожие по сложности шли от 12 мин до 30 мин, медиана 1,2 млн токенов"), "{said}");
    assert!(!card(&shot, "shop-2").contains("Похожие"), "о сложных записей мало");
}

#[test]
fn the_card_shows_the_time_of_each_step() {
    let mut shot = shot();
    // Без отметок на доске строк нет.
    let bare = card(&shot, "a");
    assert!(!bare.contains("ждала вас") && !bare.contains("код "), "{bare}");

    let mark = |min, phase| Mark { at: t(min), phase };
    let marks = vec![mark(12, Phase::Checks), mark(16, Phase::Merge), mark(17, Phase::Human), mark(21, Phase::Works)];
    shot.marks.insert("a".into(), marks);
    let card = card(&shot, "a");
    in_order(&card, &["код ", "проверка ", "слияние ", "ждала вас "]);
    // Задача взята в t(1): 11 минут кода до проверки и 9 после ожидания.
    for (step, time) in [("код ", "20 мин"), ("проверка ", "4 мин"), ("слияние ", "1 мин"), ("ждала вас ", "4 мин")]
    {
        let row =
            card.lines().find(|l| l.contains(step) && l.contains('─')).unwrap_or_else(|| panic!("{step}: {card}"));
        assert!(row.contains(time), "{row}");
    }
    let bar = |step: &str| card.lines().find(|l| l.contains(step) && l.contains('─')).unwrap().matches('─').count();
    assert!(bar("код ") > bar("проверка ") && bar("проверка ") > bar("слияние "), "{card}");

    // Узкая карточка: время не обрезано.
    let narrow = seen_at(&shot, &mut on("a"), 80, 40);
    assert!(narrow.contains("20 мин"), "{narrow}");

    // Очередь не ведут с t(23): после этого «код» не растёт.
    (shot.running, shot.seen) = (false, Some(t(23)));
    let card = self::card(&shot, "a");
    let row = card.lines().find(|l| l.contains("код ") && l.contains('─')).unwrap_or_else(|| panic!("{card}"));
    assert!(row.contains("13 мин"), "{row}");
}

#[test]
fn a_stop_by_a_check_names_it_and_shows_three_lines_of_its_end() {
    let mut shot = shot();
    let tail = "строка-1\nстрока-2\n\u{1b}[31mстрока-3\u{1b}[0m\n\n10%\rстрока-4\nстрока-5\n".to_owned();
    let stop = |shot: &mut Shot, flaw| {
        shot.queue.as_mut().unwrap().parked = vec![parked("b", Why::Check { flaw, repeated: false })];
        card(shot, "b")
    };
    let flaw = Flaw::Check { code: Some(1), tail: tail.clone(), minutes: 20, both: String::new() };
    let b = stop(&mut shot, flaw);
    in_order(&b, &["не прошла проверка проекта", "Подробности", "строка-3", "строка-4", "строка-5"]);
    assert!(!b.contains("строка-2") && !b.contains("[31m") && !b.contains("10%") && !b.contains("bdvr "), "{b}");

    let b = stop(&mut shot, Flaw::Check { code: Some(137), tail, minutes: 20, both: String::new() });
    in_order(&b, &["оборвалась с кодом 137", "строка-5"]);
    assert!(!b.contains("bdvr "), "{b}");

    let what = "- скидка считается\nа-1\nа-2\nа-3\nа-4\n- второе\nб-1".to_owned();
    let b = stop(&mut shot, Flaw::Accept { what, both: String::new() });
    in_order(&b, &["не прошла приёмка", "скидка считается", "а-2", "а-3", "а-4"]);
    assert!(!b.contains("а-1") && !b.contains("б-1"), "{b}");
}

/// Где рамки: «рядом», «друг под другом» или «одна».
fn layout(screen: &str) -> &'static str {
    let tops: Vec<usize> = screen.lines().filter(|l| l.starts_with('╭')).map(|l| l.matches('╭').count()).collect();
    match tops[..] {
        [2] => "рядом",
        [1, 1] => "друг под другом",
        [1] => "одна",
        _ => panic!("{screen}"),
    }
}

#[test]
fn the_layout_follows_the_width_of_the_window() {
    let shot = shot();
    let at = |width| layout(&seen_at(&shot, &mut on("b"), width, 30));
    for (width, said) in [
        (200, "рядом"),
        (160, "рядом"),
        (159, "рядом"),
        (110, "рядом"),
        (109, "друг под другом"),
        (70, "друг под другом"),
    ] {
        assert_eq!(at(width), said, "{width}");
    }
    for width in [69, 40] {
        assert_eq!(at(width), "одна", "{width}");
        assert!(framed(&seen_at(&shot, &mut on("b"), width, 30), 0).contains("Задачи "), "{width}: только список");
    }
}

#[test]
fn what_the_person_set_beats_the_width() {
    let mut shot = shot();
    let at = |shot: &Shot, width| layout(&seen_at(shot, &mut on("b"), width, 30));
    shot.files = set_up(r#"{"ui":{"card":"right"}}"#);
    assert_eq!((at(&shot, 80), at(&shot, 50)), ("рядом", "рядом"));
    shot.files = set_up(r#"{"ui":{"card":"bottom"}}"#);
    assert_eq!((at(&shot, 200), at(&shot, 50)), ("друг под другом", "друг под другом"));
    shot.files = set_up(r#"{"ui":{"list_width":50}}"#);
    assert_eq!(at(&shot, 80), "рядом");
}

#[test]
fn a_narrow_window_opens_the_card_and_the_answer_on_the_whole_screen() {
    let shot = shot();
    let mut ui = on("b");
    let list = seen_at(&shot, &mut ui, 50, 30);
    assert!(list.contains(" →  карточка"), "{list}");
    key(&mut ui, &shot, KeyCode::Right);
    let card = seen_at(&shot, &mut ui, 50, 30);
    assert!(framed(&card, 0).starts_with("╭ b ─") && card.contains(" ←  к списку"), "{card}");
    key(&mut ui, &shot, KeyCode::Left);
    assert!(framed(&seen_at(&shot, &mut ui, 50, 30), 0).contains("Задачи "));
    // Ответ пишут, видя вопрос.
    press(&mut ui, &shot, 'a');
    let answering = seen_at(&shot, &mut ui, 50, 30);
    assert!(framed(&answering, 0).starts_with("╭ b ─") && answering.contains("Синий или зелёный?"), "{answering}");

    let past = Shot { queue: None, running: false, past: Some(past()), ..self::shot() };
    let mut ui = on("past:");
    seen_at(&past, &mut ui, 50, 30);
    key(&mut ui, &past, KeyCode::Right);
    let card = seen_at(&past, &mut ui, 50, 30);
    assert!(card.contains("Задач сделано: 5") && layout(&card) == "одна", "{card}");
}

#[test]
fn a_low_window_loses_the_live_line_then_the_bar_then_the_line_under_them() {
    let shot = queue_of(10, 5);
    for (height, bar, under) in
        [(16, true, true), (15, false, true), (13, false, true), (12, false, false), (10, false, false)]
    {
        for width in [40, 80, 140] {
            let screen = seen_at(&shot, &mut on("t005"), width, height);
            assert!(line(&screen, 0).contains("Нужен ваш ответ"), "{width}×{height}: {screen}");
            assert_eq!(screen.contains('█'), bar, "{width}×{height}: {screen}");
            assert_eq!(screen.contains("5 из 10 готово"), under, "{width}×{height}: {screen}");
            assert!(screen.contains("▌● t005"), "{width}×{height}: выбранная задача: {screen}");
            assert!(screen.lines().last().unwrap().contains("Enter  ответить"), "{width}×{height}: {screen}");
        }
    }
}

#[test]
fn a_narrow_row_shortens_the_reason_before_the_name() {
    let title = "Переписать расчёт доставки для заказов из складов";
    let task = json!([
        {"id": "s-1", "title": title, "status": "open", "created_at": t(0),
         "dependencies": [{"issue_id": "s-1", "depends_on_id": "s-7", "type": "blocks"}]},
        {"id": "s-2", "title": title, "status": "open", "created_at": t(1), "parent": "s-3"},
        {"id": "s-3", "title": "Доставка по всем городам и сёлам", "issue_type": "epic", "status": "open"},
    ]);
    let shot = Shot { forest: of(task), ..Shot::default() };
    let row = |width, start: &str| {
        let screen = seen_at(&shot, &mut Ui::default(), width, 24);
        let found = screen.lines().find(|l| l.contains(start)).unwrap_or_else(|| panic!("нет «{start}»: {screen}"));
        found.trim_matches(['│', ' ', '▌']).to_owned()
    };
    // Этап сокращён, название целое.
    let long = row(90, "▶ 2");
    assert!(long.starts_with(&format!("▶ 2  {title} ")) && long.ends_with(" Доставка по всем городам и…"), "{long}");
    // Места нет и на обрывок: пропадает пояснение, название ещё целое.
    assert_eq!(row(60, "▶ 2"), format!("▶ 2  {title}"));
    // Дальше режется название, по словам; знак и номер на месте.
    assert_eq!(row(40, "▶ 2"), "▶ 2  Переписать расчёт доставки для…");
}

#[test]
fn a_resized_window_keeps_the_choice_the_scroll_the_search_and_the_answer() {
    let mut shot = shot();
    shot.reports.clear();
    let question = format!("Синий?\n\n{}", (0..80).map(|i| format!("довод {i}")).collect::<Vec<_>>().join("\n"));
    shot.queue.as_mut().unwrap().parked = vec![parked("b", Why::Question { text: question })];
    let mut ui = on("b");
    ui.view.find = "b".into();
    press(&mut ui, &shot, 'a');
    ui.paste("зелёный, но");
    seen_at(&shot, &mut ui, 80, 24);
    for _ in 0..3 {
        ui.press(KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE), &shot);
        seen_at(&shot, &mut ui, 80, 24);
    }
    let before = seen_at(&shot, &mut ui, 80, 24);
    for (w, h) in [(200, 200), (50, 40), (30, 8), (100, 30)] {
        seen_at(&shot, &mut ui, w, h);
        seen_at(&shot, &mut ui, w, h);
    }
    assert_eq!(seen_at(&shot, &mut ui, 80, 24), before);
    assert_eq!(ui.selected.as_deref(), Some("b"));
    assert_eq!(ui.view.find, "b");
    assert_eq!(ui.input, Some(("b".into(), "зелёный, но".into())));
}

#[test]
fn a_tiny_window_says_one_line() {
    let said = |shot: &Shot, width, height| {
        let screen = seen_at(shot, &mut Ui::default(), width, height);
        let lines: Vec<String> = screen.lines().map(|l| l.trim().to_owned()).filter(|l| !l.is_empty()).collect();
        assert_eq!(lines.len(), 1, "{width}×{height}: {screen}");
        lines[0].clone()
    };
    let mut shot = shot();
    for (w, h) in [(39, 24), (80, 9), (30, 5)] {
        assert_eq!(said(&shot, w, h), "нужен ваш ответ: b", "{w}×{h}");
    }
    shot.queue.as_mut().unwrap().parked.push(parked("c", Why::Ended));
    assert_eq!(said(&shot, 39, 9), "нужны вы: 2");
    shot.queue.as_mut().unwrap().parked.clear();
    assert_eq!(said(&shot, 39, 9), "всё идёт само");
    shot.queue = None;
    assert_eq!(said(&shot, 39, 9), "очередь не запущена");
    for (w, h) in [(1, 1), (5, 2), (39, 1)] {
        seen_at(&shot, &mut Ui::default(), w, h);
    }
    assert_eq!(said(&Shot::default(), 39, 9), "Читаю задачи…");
}

/// Очередь как на рисунке эпика: вопрос с вариантами, две задачи в работе, держащие друг друга и дела человека.
fn mock() -> Shot {
    let task = |id: &str, title: &str, status: &str, labels: &[&str], on: &str| {
        let deps = match on {
            "" => json!([]),
            on => json!([{"issue_id": id, "depends_on_id": on, "type": "blocks"}]),
        };
        json!({"id": id, "title": title, "status": status, "labels": labels, "dependencies": deps, "parent": "shop",
               "created_at": t(id[5..].parse().unwrap()),
               "description": "## Что сделать\nВ задаче сказано применить скидку, а у части товаров уже есть своя."})
    };
    let tasks = json!([
        {"id": "shop", "title": "Оплата по частям", "issue_type": "epic", "status": "open"},
        task("shop-14", "Скидка по купону", "in_progress", &[], ""),
        task("shop-16", "Возврат денег", "in_progress", &[], ""),
        task("shop-17", "Чек на почту", "open", &[], ""),
        task("shop-18", "История платежей покупателя за всё время", "open", &[], "shop-16"),
        task("shop-19", "Письмо о просрочке платежа", "open", &[], "shop-17"),
        task("shop-20", "Напоминание за день до списания денег с карты покупателя", "open", &[], ""),
        task("shop-7", "Подписать договор с банком", "open", &["ready-for-human"], ""),
        task("shop-3", "Корзина", "closed", &[], ""),
    ]);
    let mut q = Queue::new(Target::Epic("shop".into()), t(0));
    q.done.push("shop-3".into());
    q.jobs.push(Job {
        issue: "shop-16".into(),
        session: Some("sa".into()),
        since: t(18),
        stopped: false,
        words: Words::GoOn,
    });
    let report = bdvr::report::Report {
        question: "Какую скидку брать, если подходят две?".into(),
        options: vec!["Большую".into(), "Сложить обе".into()],
        at: t(5),
        status: bdvr::report::Status::Question,
        why: Vec::new(),
        changed: Vec::new(),
        verified: Vec::new(),
        not_verified: Vec::new(),
        noticed: Vec::new(),
        commits: Vec::new(),
        files: Vec::new(),
        checks: Vec::new(),
    };
    q.parked.push(parked("shop-14", Why::Question { text: report.asked() }));
    Shot {
        project: "магазин".into(),
        now: t(30),
        today: t(0),
        running: true,
        forest: of(tasks),
        agents: vec![Agent { id: "sa".into(), state: "working".into(), ..Agent::default() }],
        reports: [("shop-14".to_owned(), report)].into(),
        limits: Some((
            t(29),
            Limits(vec![Window { span: Span::Week, model: None, used: 15.0, resets: t(60 * 24 * 6) }]),
        )),
        queue: Some(q),
        ..Shot::default()
    }
}

/// Экран без хвостовых пробелов: так снимок читается в тесте.
fn snapshot(width: u16, height: u16) -> String {
    let screen = seen_at(&mock(), &mut on("shop-14"), width, height);
    screen.lines().map(|l| format!("{}\n", l.trim_end())).collect()
}

#[test]
fn the_screen_at_200_by_60() {
    let expected = "\
\x20 Нужен ваш ответ                                                                                                                                                                               магазин
 Очередь Оплата по частям · 1 из 7 готово                                                                                                                                  вся очередь: 0 с · 0 токенов
 ████████████████████████████◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░
 ( Все 7 ) Нужны вы 1  Идут 1  Ждут других 2  Начать 2  Ваши дела 1  Бэклог 0  Готово 1                                                                                                        f фильтр
╭ Задачи проекта ──────────────────────────────────────────────────────────────────────────────────────────────────────╮╭ shop-14 ─────────────────────────────────────────────────────────────────────╮
│ Нужно от вас · 1 — ответьте на вопрос: Какую скидку брать, если подходят две?                                        ││● Какую скидку брать, если подходят две?                                      │
│▌● 14  Скидка по купону  ◆──○──○──○   Оплата по частям                                                                ││                                                                              │
│                                                                                                                      ││ Enter  Большую · советует агент                                              │
│ Идёт · 1 — агент работает                                                                                            ││ 2  Сложить обе                                                               │
│ ● 16  Возврат денег     ◉──○──○──○   Оплата по частям                                                                ││ a  Ответить своими словами                                                   │
│  ╰─ 18  История платежей покупателя за всё время                                                                     ││                                                                              │
│                                                                                                                      ││Нет критериев приёмки                                                         │
│ Можно начать · 2                                                                                                     ││                                                                              │
│ ▶ 17  Чек на почту                                                                                   Оплата по частям││Скидка по купону                                                              │
│  ╰─ 19  Письмо о просрочке платежа                                                                                   ││                                                                              │
│ ▶ 20  Напоминание за день до списания денег с карты покупателя                                                       ││Что сделать                                                                   │
│                                                                                                                      ││В задаче сказано применить скидку, а у части товаров уже есть своя.           │
│ Ваши дела, агент их не сделает · 1                                                                                   ││                                                                              │
│ ◇ 7   Подписать договор с банком                                                                     Оплата по частям││P0                                                                            │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
│                                                                                                                      ││                                                                              │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯╰──────────────────────────────────────────────────────────────────────────────╯
  ↑↓  выбор   Enter  ответить   /  поиск   ?  ещё                                                                                                                          неделя 15%, сброс 26 декабря
";
    assert_eq!(snapshot(200, 60), expected);
}

#[test]
fn the_screen_at_140_by_40() {
    let expected = "\
\x20 Нужен ваш ответ                                                                                                                   магазин
 Очередь Оплата по частям · 1 из 7 готово                                                                      вся очередь: 0 с · 0 токенов
 ███████████████████◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░
 ( Все 7 ) Нужны вы 1  Идут 1  Ждут других 2  Начать 2  Ваши дела 1  Бэклог 0  Готово 1                                            f фильтр
╭ Задачи проекта ──────────────────────────────────────────────────────────────────╮╭ shop-14 ─────────────────────────────────────────────╮
│ Нужно от вас · 1 — ответьте на вопрос: Какую скидку брать, если подходят две?    ││● Какую скидку брать, если подходят две?              │
│▌● 14  Скидка по купону  ◆──○──○──○   Оплата по частям                            ││                                                      │
│                                                                                  ││ Enter  Большую · советует агент                      │
│ Идёт · 1 — агент работает                                                        ││ 2  Сложить обе                                       │
│ ● 16  Возврат денег     ◉──○──○──○   Оплата по частям                            ││ a  Ответить своими словами                           │
│  ╰─ 18  История платежей покупателя за всё время                                 ││                                                      │
│                                                                                  ││Нет критериев приёмки                                 │
│ Можно начать · 2                                                                 ││                                                      │
│ ▶ 17  Чек на почту                                               Оплата по частям││Скидка по купону                                      │
│  ╰─ 19  Письмо о просрочке платежа                                               ││                                                      │
│ ▶ 20  Напоминание за день до списания денег с карты покупателя                   ││Что сделать                                           │
│                                                                                  ││В задаче сказано применить скидку, а у части товаров  │
│ Ваши дела, агент их не сделает · 1                                               ││уже есть своя.                                        │
│ ◇ 7   Подписать договор с банком                                 Оплата по частям││                                                      │
│                                                                                  ││P0                                                    │
│                                                                                  ││                                                      │
│                                                                                  ││                                                      │
│                                                                                  ││                                                      │
│                                                                                  ││                                                      │
│                                                                                  ││                                                      │
│                                                                                  ││                                                      │
│                                                                                  ││                                                      │
│                                                                                  ││                                                      │
│                                                                                  ││                                                      │
│                                                                                  ││                                                      │
│                                                                                  ││                                                      │
│                                                                                  ││                                                      │
│                                                                                  ││                                                      │
│                                                                                  ││                                                      │
│                                                                                  ││                                                      │
│                                                                                  ││                                                      │
│                                                                                  ││                                                      │
│                                                                                  ││                                                      │
╰──────────────────────────────────────────────────────────────────────────────────╯╰──────────────────────────────────────────────────────╯
  ↑↓  выбор   Enter  ответить   /  поиск   ?  ещё                                                              неделя 15%, сброс 26 декабря
";
    assert_eq!(snapshot(140, 40), expected);
}

#[test]
fn the_screen_at_100_by_30() {
    let expected = "\
\x20 Нужен ваш ответ                                                                           магазин
 Очередь Оплата по частям · 1 из 7 готово                              вся очередь: 0 с · 0 токенов
 ██████████████◆◆◆◆◆◆◆◆◆◆◆◆◆◆▓▓▓▓▓▓▓▓▓▓▓▓▓▓░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░
 ( Все 7 ) Нужны вы 1  Идут 1  Ждут других 2  Начать 2  Ваши дела 1  Бэклог 0  Готово 1    f фильтр
╭ Задачи проекта ──────────────────────────────────────────────────────────────────────────────────╮
│ Нужно от вас · 1 — ответьте на вопрос: Какую скидку брать, если подходят две?                    │
│▌● 14  Скидка по купону  ◆──○──○──○   Оплата по частям                                            │
│ Идёт · 1 — агент работает                                                                        │
│ ● 16  Возврат денег     ◉──○──○──○   Оплата по частям                                            │
│  ╰─ 18  История платежей покупателя за всё время                                                 │
│ Можно начать · 2                                                                                 │
│ ▶ 17  Чек на почту                                                               Оплата по частям│
│  ╰─ 19  Письмо о просрочке платежа                                                               │
╰──────────────────────────────────────────────────────────────────────────────────────────────────╯
╭ shop-14 ─────────────────────────────────────────────────────────────────────────────────────────╮
│● Какую скидку брать, если подходят две?                                                          │
│                                                                                                  │
│ Enter  Большую · советует агент                                                                  │
│ 2  Сложить обе                                                                                   │
│ a  Ответить своими словами                                                                       │
│                                                                                                  │
│Нет критериев приёмки                                                                             │
│                                                                                                  │
│Скидка по купону                                                                                  │
│                                                                                                  │
│Что сделать                                                                                       │
│В задаче сказано применить скидку, а у части товаров уже есть своя.                               │
│                                                                                                  │
╰──────────────────────────────────────────────────────────────────────────────────────────────────╯
  ↑↓  выбор   Enter  ответить   /  поиск   ?  ещё                      неделя 15%, сброс 26 декабря
";
    assert_eq!(snapshot(100, 30), expected);
}

#[test]
fn the_screen_at_80_by_24() {
    let expected = "\
\x20 Нужен ваш ответ                                                       магазин
 Очередь Оплата по частям · 1 из 7 готово          вся очередь: 0 с · 0 токенов
 ███████████◆◆◆◆◆◆◆◆◆◆◆▓▓▓▓▓▓▓▓▓▓▓░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░
 Все 7 · f
╭ Задачи проекта ──────────────────────────────────────────────────────────────╮
│ Нужно от вас · 1 — ответьте на вопрос: Какую скидку брать, если подходят две?│
│▌● 14  Скидка по купону  ◆──○──○──○   Оплата по частям                        │
│ Идёт · 1 — агент работает                                                    │
│ ● 16  Возврат денег     ◉──○──○──○   Оплата по частям                        │
│  ╰─ 18  История платежей покупателя за всё время                             │
│ Можно начать · 2                                                             │
╰──────────────────────────────────────────────────────────────────────────────╯
╭ shop-14 ─────────────────────────────────────────────────────────────────────╮
│● Какую скидку брать, если подходят две?                                      │
│                                                                              │
│ Enter  Большую · советует агент                                              │
│ 2  Сложить обе                                                               │
│ a  Ответить своими словами                                                   │
│                                                                              │
│Нет критериев приёмки                                                         │
│                                                                              │
│Скидка по купону                                                              │
╰──────────────────────────────────────────────────────────────────────────────╯
  ↑↓  выбор   Enter  ответить   /  поиск   ?  ещё  неделя 15%, сброс 26 декабря
";
    assert_eq!(snapshot(80, 24), expected);
}

#[test]
fn the_screen_at_50_by_40() {
    let expected = "\
\x20 Нужен ваш ответ                         магазин
 Очередь Оплата по частям · 1 из 7 готово
 ██████◆◆◆◆◆◆▓▓▓▓▓▓░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░
 Все 7 · f
╭ Задачи проекта ────────────────────────────────╮
│ Нужно от вас · 1 — ответьте на вопрос: Какую…  │
│▌● 14  Скидка по купону  ◆──○──○──○             │
│                                                │
│ Идёт · 1 — агент работает                      │
│ ● 16  Возврат денег     ◉──○──○──○             │
│  ╰─ 18  История платежей покупателя за всё…    │
│                                                │
│ Можно начать · 2                               │
│ ▶ 17  Чек на почту             Оплата по частям│
│  ╰─ 19  Письмо о просрочке платежа             │
│ ▶ 20  Напоминание за день до списания денег с… │
│                                                │
│ Ваши дела, агент их не сделает · 1             │
│ ◇ 7   Подписать договор с банком               │
│                                                │
│                                                │
│                                                │
│                                                │
│                                                │
│                                                │
│                                                │
│                                                │
│                                                │
│                                                │
│                                                │
│                                                │
│                                                │
│                                                │
│                                                │
│                                                │
│                                                │
│                                                │
│                                                │
╰────────────────────────────────────────────────╯
  Enter  ответить   →  карточка   ?  ещё
";
    assert_eq!(snapshot(50, 40), expected);
}

#[test]
fn the_screen_at_40_by_20() {
    let expected = "\
\x20 Нужен ваш ответ               магазин
 Очередь Оплата по… · 1 из 7 готово
 █████◆◆◆◆◆▓▓▓▓▓░░░░░░░░░░░░░░░░░░░░░░░
 Все 7 · f
╭ Задачи проекта ──────────────────────╮
│ Нужно от вас · 1 — ответьте на…      │
│▌● 14  Скидка по купону  ◆──○──○──○   │
│ Идёт · 1 — агент работает            │
│ ● 16  Возврат денег     ◉──○──○──○   │
│  ╰─ 18  История платежей покупателя… │
│ Можно начать · 2                     │
│ ▶ 17  Чек на почту   Оплата по частям│
│  ╰─ 19  Письмо о просрочке платежа   │
│ ▶ 20  Напоминание за день до…        │
│ Ваши дела, агент их не сделает · 1   │
│ ◇ 7   Подписать договор с банком     │
│                                      │
│                                      │
╰──────────────────────────────────────╯
  Enter  ответить   →  карточка   ?  ещё
";
    assert_eq!(snapshot(40, 20), expected);
}

#[test]
fn the_list_of_keys_keeps_whole_words_in_a_narrow_window() {
    let shot = shot();
    let labels = words::SERVICE_KEYS.iter().map(|(_, what)| *what);
    let labels: Vec<_> = labels
        .chain([words::setting_title("keys.pause"), words::setting_title("keys.copy"), words::HELP_CLOSES_SHORT])
        .collect();
    for (width, height) in [(50, 40), (40, 20), (80, 24)] {
        let mut ui = on("a");
        press(&mut ui, &shot, '?');
        // Что не уместилось, листают.
        let mut pages = seen_at(&shot, &mut ui, width, height);
        for _ in 0..3 {
            key(&mut ui, &shot, KeyCode::PageDown);
            pages += &seen_at(&shot, &mut ui, width, height);
        }
        assert!(ui.help, "листание список не закрывает");
        let said = pages.replace(['│', '\n'], " ").split_whitespace().collect::<Vec<_>>().join(" ");
        for label in &labels {
            let label = label.split_whitespace().collect::<Vec<_>>().join(" ");
            assert!(said.contains(&label), "{width}×{height}: {label}\n{pages}");
        }
    }
}

#[test]
fn a_call_without_a_description_is_not_named_by_the_tool_or_the_command() {
    let dir = tempfile::TempDir::new().unwrap();
    let at = dir.path().join("projects/p");
    std::fs::create_dir_all(&at).unwrap();
    let message = json!({"content": [{"type": "tool_use", "id": "c1", "name": "Bash",
        "input": {"command": "curl -H key=secret"}}]});
    let line = json!({"type": "assistant", "timestamp": t(29), "message": message}).to_string() + "\n";
    std::fs::write(at.join("bare.jsonl"), line).unwrap();
    let mut journal = Journal::default();
    journal.read(dir.path(), "bare");
    let mut shot = shot();
    shot.journals.insert("sa".into(), journal);
    let seen = card(&shot, "a");
    assert!(seen.contains("Работает: выполняет команду"), "{seen}");
    let list = halves(&seen_at(&shot, &mut on("c"), 140, 40)).0;
    assert!(list.contains("выполняет команду") && !list.contains("Bash"), "{list}");
    assert!(!seen.contains("secret") && !list.contains("secret"), "{seen}");
}

#[test]
fn the_stage_is_named_once_for_its_tasks_in_a_row() {
    let task = |id: &str, parent: &str| json!({"id": id, "title": format!("Задача {id}"), "status": "open", "parent": parent, "created_at": t(0)});
    let epic = |id: &str, title: &str| json!({"id": id, "title": title, "status": "open", "issue_type": "epic", "created_at": t(0)});
    let all = json!([
        epic("p-1", "Оплата"),
        task("p-1.1", "p-1"),
        task("p-1.2", "p-1"),
        task("p-1.3", "p-1"),
        epic("p-2", "Доставка"),
        task("p-2.1", "p-2")
    ]);
    let shot = Shot { forest: of(all), ..Shot::default() };
    let list = halves(&seen(&shot, &mut Ui::default())).0;
    assert_eq!(list.matches("Оплата").count(), 1, "{list}");
    assert_eq!(list.matches("Доставка").count(), 1, "{list}");
}

#[test]
fn a_long_word_is_cut_at_its_joints_and_not_dropped_whole() {
    for title in [
        "Тест queue_run_merge_conflict_of_two_tasks_at_once",
        "Тест tests/queue/run/merge/conflict/of/two/tasks/at/once",
        "Тест crate.queue.run.merge.conflict.of.two.tasks.at.once",
        "Тест queueRunMergeConflictOfTwoTasksAtOnceAndEvenMore",
    ] {
        let all = json!([{"id": "c", "title": title, "status": "open", "created_at": t(0)}]);
        let shot = Shot { forest: of(all), files: set_up(r#"{"ui":{"card":"right"}}"#), ..Shot::default() };
        let list = halves(&seen_at(&shot, &mut Ui::default(), 60, 20)).0;
        let row = list.lines().find(|l| l.contains("Тест")).unwrap().trim_matches(['│', ' ', '▌']);
        assert!(row.contains("Тест ") && row.ends_with('…'), "{title}: {row}");
    }
}

#[test]
fn the_card_of_a_going_task_counts_tokens_without_dollars() {
    let mut shot = shot();
    let spend = Spend {
        micros: 3_400_000,
        read: 1_400_000,
        paid: Paid { read: 3_400_000, ..Paid::default() },
        ..Spend::default()
    };
    let total = Total { calls: 3, spend, ..Total::default() };
    let run = Run { session: "sa".into(), issue: "a".into(), started: t(1), ended: None, total };
    shot.runs.push(run);
    let seen = card(&shot, "a");
    assert!(seen.contains("из кеша 1") && !seen.contains('$'), "{seen}");
}

#[test]
fn a_put_off_epic_without_tasks_is_on_the_screen() {
    let all = json!([{"id": "p-1", "title": "Английский язык", "status": "deferred", "issue_type": "epic",
        "created_at": t(0)}]);
    let shot = Shot { forest: of(all), ..Shot::default() };
    let mut ui = Ui { view: Fold { filter: Filter::Backlog, ..Fold::default() }, ..on("p-1") };
    let seen = seen(&shot, &mut ui);
    assert!(halves(&seen).0.contains("Английский язык") && seen.contains("без задач"), "{seen}");
}

/// Открытая задача, отложенный эпик с двумя задачами, пустой отложенный эпик и отложенные задача и баг.
fn shelved() -> Shot {
    let is = |id: &str, title: &str, status: &str, kind: &str| {
        json!({"id": id, "title": title, "status": status, "issue_type": kind, "created_at": t(0),
               "parent": id.split_once('.').map_or("", |x| x.0)})
    };
    let all = json!([
        is("p-1", "Открытая", "open", "task"),
        is("p-2", "Личный кабинет", "deferred", "epic"),
        is("p-2.1", "Вход по телефону", "open", "task"),
        is("p-2.2", "Выход", "open", "task"),
        is("p-3", "Английский язык", "deferred", "epic"),
        is("p-4", "Тёмная тема", "deferred", "task"),
        is("p-5", "Кнопка мимо", "deferred", "bug"),
    ]);
    Shot { forest: of(all), ..Shot::default() }
}

fn backlog(id: &str) -> Ui {
    Ui { view: Fold { filter: Filter::Backlog, ..Fold::default() }, ..on(id) }
}

/// Строка фильтров: та, что прямо над рамками.
fn chips(screen: &str) -> &str {
    let lines: Vec<&str> = screen.lines().collect();
    lines[lines.iter().position(|l| l.starts_with('╭')).unwrap() - 1].trim_end()
}

#[test]
fn f_goes_round_the_filters_and_shift_f_goes_back() {
    let shot = shelved();
    let mut ui = Ui::default();
    assert!(chips(&seen(&shot, &mut ui)).starts_with(" ( Все 1 ) Нужны вы 0 "));
    let mut round = Vec::new();
    for _ in 0..8 {
        press(&mut ui, &shot, 'f');
        let said = chips(&seen(&shot, &mut ui)).to_owned();
        let chosen = said.split_once("( ").and_then(|x| x.1.split_once(" )")).map(|x| x.0.to_owned());
        round.push(chosen.unwrap_or_else(|| panic!("{said}")));
    }
    let all = ["Нужны вы 0", "Идут 0", "Ждут других 0", "Начать 1", "Ваши дела 0", "Бэклог 5", "Готово 0", "Все 1"];
    assert_eq!(round, all);
    press(&mut ui, &shot, 'F');
    assert_eq!(ui.view.filter, Filter::Done);
    press(&mut ui, &shot, 'а');
    assert_eq!(ui.view.filter, Filter::All, "f в русской раскладке");
    // `g` и `z` — туда и обратно.
    for (key, filter) in [('g', Filter::Ready), ('z', Filter::Done)] {
        press(&mut ui, &shot, key);
        assert_eq!(ui.view.filter, filter);
        press(&mut ui, &shot, key);
        assert_eq!(ui.view.filter, Filter::All);
    }
    let screen = seen(&shot, &mut Ui { view: Fold { filter: Filter::Works, ..Fold::default() }, ..Ui::default() });
    assert!(halves(&screen).0.contains("Задач тут нет."), "{screen}");
}

#[test]
fn a_reassigned_filter_key_goes_back_with_shift() {
    let mut shot = shelved();
    shot.files = set_up(r#"{"keys":{"filter":"m"}}"#);
    let mut ui = Ui::default();
    press(&mut ui, &shot, 'f');
    press(&mut ui, &shot, 'F');
    assert_eq!(ui.view.filter, Filter::All, "прежняя клавиша ничего не делает");
    press(&mut ui, &shot, 'm');
    assert_eq!(ui.view.filter, Filter::Yours);
    press(&mut ui, &shot, 'M');
    assert_eq!(ui.view.filter, Filter::All);
    assert!(chips(&seen(&shot, &mut ui)).ends_with("m фильтр"), "{}", seen(&shot, &mut ui));
}

#[test]
fn the_filter_line_is_short_below_ninety_columns_and_the_filter_outlives_view_and_resize() {
    let shot = shelved();
    let mut ui = backlog("p-2");
    assert!(chips(&seen_at(&shot, &mut ui, 100, 30)).contains("( Бэклог 5 )"));
    assert_eq!(chips(&seen_at(&shot, &mut ui, 89, 30)), " Бэклог 5 · f");
    assert_eq!(chips(&seen_at(&shot, &mut ui, 60, 30)), " Бэклог 5 · f");
    press(&mut ui, &shot, 'v');
    assert!(chips(&seen(&shot, &mut ui)).contains("( Бэклог 5 )") && ui.view.filter == Filter::Backlog);
}

#[test]
fn the_search_looks_inside_the_chosen_filter() {
    let shot = shelved();
    let found = |mut ui: Ui, text: &str| {
        ui.view.find = text.into();
        halves(&seen(&shot, &mut ui)).0
    };
    assert!(found(backlog("p-2"), "телефон").contains("Личный кабинет"), "эпик — по задаче внутри");
    assert!(found(backlog("p-2"), "Открытая").contains("Ничего не найдено."));
    // Заголовок рамки повторяет запрос, поэтому смотрим на слова пустого списка.
    assert!(found(Ui::default(), "Тёмная").contains("Ничего не найдено."));
}

#[test]
fn the_backlog_returns_a_task_or_an_epic_on_the_second_press() {
    let shot = shelved();
    for id in ["p-2", "p-4", "p-5"] {
        let mut ui = backlog(id);
        assert_eq!(key(&mut ui, &shot, KeyCode::Enter), None, "{id}");
        let asked = ui.flash.clone().unwrap_or_default();
        assert!(asked.contains(&format!("вернуть {id} в работу")), "{id}: {asked}");
        assert_eq!(key(&mut ui, &shot, KeyCode::Enter), Some(Action::Undefer { issue: id.into() }));

        let mut ui = backlog(id);
        assert_eq!(press(&mut ui, &shot, 's'), None, "{id}");
        assert!(ui.flash.as_deref().is_some_and(|f| f.contains("начать")), "{id}: {:?}", ui.flash);
        assert_eq!(press(&mut ui, &shot, 's'), Some(Action::UndeferRun { issue: id.into() }));
    }
    // Пустой эпик сначала нарезают: ни вернуть Enter, ни начать.
    for enter in [true, false] {
        let mut ui = backlog("p-3");
        for _ in 0..2 {
            let act = if enter { key(&mut ui, &shot, KeyCode::Enter) } else { press(&mut ui, &shot, 's') };
            assert_eq!(act, None);
            assert!(ui.flash.as_deref().is_some_and(|f| f.contains("нарезать")), "{:?}", ui.flash);
        }
    }
    // Очередь уже есть: вторую поверх неё не начинают.
    let busy = Shot { queue: Some(Queue::new(Target::Project, t(0))), running: true, ..shelved() };
    let mut ui = backlog("p-4");
    assert_eq!((press(&mut ui, &busy, 's'), press(&mut ui, &busy, 's')), (None, None));
}

#[test]
fn the_backlog_at_140_by_40() {
    let screen = seen_at(&shelved(), &mut backlog("p-2"), 140, 40);
    assert_eq!(
        chips(&screen),
        "  Все 1  Нужны вы 0  Идут 0  Ждут других 0  Начать 1  Ваши дела 0 ( Бэклог 5 ) Готово 0                                            f фильтр"
    );
    let list: Vec<String> =
        halves(&screen).0.lines().take(12).map(|l| l.trim_end_matches([' ', '│']).to_owned()).collect();
    assert_eq!(
        list.join("\n"),
        "╭ Бэклог ──────────────────────────────────────────────────────────────────────────╮\n\
│ Эпики, отложены\n\
│▌‖ 2  Личный кабинет                                                      2 задачи\n\
│      нарезан, можно брать\n\
│ ‖ 3  Английский язык                                                    без задач\n\
│      сначала нарезать\n\
\n\
│ Отдельные задачи\n\
│ ‖ 4  Тёмная тема\n\
\n\
│ Баги\n\
│ ‖ 5  Кнопка мимо"
    );
}

#[test]
fn the_backlog_at_60_by_30() {
    let screen = seen_at(&shelved(), &mut backlog("p-2"), 60, 30);
    assert_eq!(chips(&screen), " Бэклог 5 · f");
    let list: Vec<&str> =
        screen.lines().skip_while(|l| !l.starts_with('╭')).take(12).map(|l| l.trim_end_matches([' ', '│'])).collect();
    assert_eq!(
        list.join("\n"),
        "╭ Бэклог ──────────────────────────────────────────────────╮\n\
│ Эпики, отложены\n\
│▌‖ 2  Личный кабинет                              2 задачи\n\
│      нарезан, можно брать\n\
│ ‖ 3  Английский язык                            без задач\n\
│      сначала нарезать\n\
\n\
│ Отдельные задачи\n\
│ ‖ 4  Тёмная тема\n\
\n\
│ Баги\n\
│ ‖ 5  Кнопка мимо"
    );
}

/// Канбан на задачах `shot()`: колонки по порядку экрана.
fn on_board(issue: &str) -> Ui {
    Ui { view: Fold { by: By::Board, ..Fold::default() }, ..on(issue) }
}

/// Номера карточек каждой колонки сверху вниз, как их видно на широком экране: колонки одной ширины.
fn columns(screen: &str, ids: &[&str]) -> Vec<Vec<String>> {
    let width = screen.lines().next().unwrap().chars().count() / 5;
    let top = screen.lines().position(|l| l.trim_start().starts_with("Нужны вы ")).unwrap();
    let mut out = vec![Vec::new(); 5];
    for line in screen
        .lines()
        .skip(top + 1)
        .take_while(|l| !l.starts_with('╭') || l.matches('╭').count() > 1 || l.chars().nth(width - 1) == Some('╮'))
    {
        let cells: Vec<char> = line.chars().collect();
        for (i, part) in cells.chunks(width).take(5).enumerate() {
            let text: String = part.iter().collect();
            let inside = text.trim_start_matches(['│', '┃', ' ']);
            let first = inside.split_whitespace().next().unwrap_or_default();
            if text.starts_with(['│', '┃']) && ids.contains(&first) {
                out[i].push(first.to_owned());
            }
        }
    }
    out
}

#[test]
fn every_open_task_stands_in_one_column_and_the_headings_count_them() {
    let shot = shot();
    let screen = seen_at(&shot, &mut on_board("a"), 200, 60);
    let heads = screen.lines().find(|l| l.trim_start().starts_with("Нужны вы ")).unwrap();
    for head in ["Нужны вы 2", "Дальше 2", "Пишет код 1", "Проверка 0", "Готово 1"] {
        assert!(heads.contains(head), "{head}: {screen}");
    }
    let want: [&[&str]; 5] = [&["b", "e"], &["c", "d"], &["a"], &[], &["g"]];
    assert_eq!(columns(&screen, &["a", "b", "c", "d", "e", "f", "g"]), want, "{screen}");
    // Нижние части подписаны; отложенная и убранная f — в бэклоге.
    assert!(screen.contains("Ваши дела") && !screen.contains("Задача f"), "{screen}");
    assert!(screen.contains("после c") && screen.contains("Синий или зелёный?"), "{screen}");
    assert!(screen.contains("пишет код · 29 мин") && screen.contains("готово "), "{screen}");
}

#[test]
fn a_task_being_checked_stands_with_the_checks_and_one_outside_the_queue_below() {
    let mut shot = shot();
    shot.marks.insert("a".into(), vec![Mark { at: t(26), phase: Phase::Checks }]);
    let screen = seen_at(&shot, &mut on_board("a"), 200, 60);
    assert!(screen.contains("Пишет код 0") && screen.contains("Проверка 1"), "{screen}");
    assert!(screen.contains("проверки · 4 мин"), "{screen}");

    // Очередь идёт по одной задаче: остальные — не в ней, а сделанное без неё — под «раньше».
    let q = shot.queue.as_mut().unwrap();
    q.target = Target::Epic("c".into());
    q.done.clear();
    let mut ui = on_board("c");
    let screen = seen_at(&shot, &mut ui, 200, 60);
    assert!(
        screen.contains("Не в очереди") && screen.contains("▸ раньше 1") && screen.contains("Готово 1"),
        "{screen}"
    );
    assert!(!screen.contains("Задача g"), "{screen}");
    key(&mut ui, &shot, KeyCode::Right);
    key(&mut ui, &shot, KeyCode::Right);
    assert_eq!(ui.selected.as_deref(), Some("more:"), "{screen}");
    key(&mut ui, &shot, KeyCode::Enter);
    let screen = seen_at(&shot, &mut ui, 200, 60);
    assert!(screen.contains("▾ раньше 1") && screen.contains("Задача g"), "{screen}");
}

#[test]
fn arrows_walk_cards_and_columns_and_the_other_keys_act_as_in_the_list() {
    let shot = shot();
    let mut ui = on_board("b");
    seen(&shot, &mut ui);
    let at = |ui: &Ui| ui.selected.clone().unwrap();
    key(&mut ui, &shot, KeyCode::Down);
    assert_eq!(at(&ui), "e", "вниз по колонке");
    key(&mut ui, &shot, KeyCode::Down);
    assert_eq!(at(&ui), "e", "в соседнюю колонку вниз не переходят");
    for (code, id) in [
        (KeyCode::Right, "d"),
        (KeyCode::Right, "a"),
        // Пустую «Проверку» проходят.
        (KeyCode::Right, "g"),
        (KeyCode::Right, "g"),
        (KeyCode::Left, "a"),
        (KeyCode::Char('h'), "c"),
        (KeyCode::Char('h'), "b"),
        (KeyCode::Left, "b"),
    ] {
        key(&mut ui, &shot, code);
        assert_eq!(at(&ui), id, "{code:?}");
    }
    let card = seen(&shot, &mut ui);
    assert!(card.contains("╭ b ─") && card.contains("Синий или зелёный?"), "карточка снизу: {card}");
    press(&mut ui, &shot, 'a');
    assert!(ui.input.is_some(), "ответ пишут, как из списка");
    key(&mut ui, &shot, KeyCode::Esc);
    let listed = |code| key(&mut on("a"), &shot, code);
    for code in [KeyCode::Enter, KeyCode::Char('y'), KeyCode::Char('x'), KeyCode::Char('o')] {
        let mut ui = on_board("a");
        assert_eq!(key(&mut ui, &shot, code), listed(code), "{code:?}");
    }
}

#[test]
fn the_chosen_task_and_the_search_stay_when_the_view_changes() {
    let shot = shot();
    let mut ui = Ui { view: Fold { by: By::Groups, find: "задача c".into(), ..Fold::default() }, ..on("c") };
    seen(&shot, &mut ui);
    assert_eq!(press(&mut ui, &shot, 'v'), Some(Action::View { by: By::Board }));
    let screen = seen(&shot, &mut ui);
    assert!(
        screen.contains("поиск «задача c»") && screen.contains("Дальше 1") && !screen.contains("Задача a"),
        "{screen}"
    );
    assert_eq!(press(&mut ui, &shot, 'v'), Some(Action::View { by: By::State }));
    assert_eq!((ui.selected.as_deref(), ui.view.find.as_str()), (Some("c"), "задача c"));
}

#[test]
fn a_column_longer_than_the_screen_scrolls_and_says_how_many_are_below() {
    let all: Vec<_> = (10..30).map(|i| json!({"id": format!("p-{i}"), "title": "Дело", "status": "open"})).collect();
    let shot = Shot { forest: of(json!(all)), now: t(30), today: t(0), ..Shot::default() };
    let mut ui = on_board("p-10");
    let screen = seen_at(&shot, &mut ui, 140, 30);
    assert!(screen.contains("Дальше 20") && screen.contains("↓ ещё 17") && !screen.contains("↑ выше"), "{screen}");
    for _ in 0..19 {
        key(&mut ui, &shot, KeyCode::Down);
    }
    let screen = seen_at(&shot, &mut ui, 140, 30);
    assert!(screen.contains("┃29") && screen.contains("↑ выше 17") && !screen.contains("↓ ещё"), "{screen}");
}

#[test]
fn a_narrow_window_squeezes_empty_columns_then_shows_one_and_then_keeps_the_list() {
    let shot = shot();
    let head = |s: &str| s.lines().find(|l| l.contains("Нужны вы 2") && !l.contains("Все ")).unwrap().to_owned();
    let screen = seen_at(&shot, &mut on_board("a"), 109, 30);
    // Пустая «Проверка» занимает только свой заголовок.
    assert!(head(&screen).contains("Проверка 0  Готово 1") && !head(&screen).contains('‹'), "{screen}");
    let mut ui = on_board("a");
    let screen = seen_at(&shot, &mut ui, 80, 30);
    assert!(head(&screen).contains("[Пишет код 1]"), "{screen}");
    assert!(screen.contains("Задача a") && !screen.contains("Задача c"), "{screen}");
    key(&mut ui, &shot, KeyCode::Left);
    let screen = seen_at(&shot, &mut ui, 80, 30);
    assert!(head(&screen).contains("[Дальше 2]") && screen.contains("Задача c"), "{screen}");

    // Уже 70 — список, а клавиша вида говорит почему и идёт по кругу дальше.
    let screen = seen_at(&shot, &mut ui, 69, 30);
    assert!(screen.contains("Задачи проекта"), "{screen}");
    let mut ui = Ui { view: Fold { by: By::Groups, ..Fold::default() }, ..on("a") };
    seen_at(&shot, &mut ui, 69, 30);
    assert_eq!(press(&mut ui, &shot, 'v'), Some(Action::View { by: By::State }));
    assert!(seen_at(&shot, &mut ui, 69, 30).contains("Окно узкое для канбана"), "{:?}", ui.flash);
}

#[test]
fn the_screen_opens_with_the_view_chosen_last_time() {
    let mut shot = shot();
    assert_eq!(Ui::opened(&shot).view.by, By::State);
    for by in [By::State, By::Specs, By::Groups, By::Board] {
        shot.files = set_up(&format!(r#"{{"ui": {{"view": "{}"}}}}"#, by.name()));
        assert_eq!(Ui::opened(&shot).view.by, by);
    }
}

/// Настройки лежат в файлах, а доска при старте ещё не читана: вид берут из них сразу.
#[test]
fn the_screen_reads_the_settings_before_it_takes_the_view() {
    let dir = tempfile::TempDir::new().unwrap();
    let path = bdvr::config::person(dir.path());
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, r#"{"ui": {"view": "board"}}"#).unwrap();
    let mut shot = Shot::default();
    assert_eq!(Ui::at_launch(&mut shot, dir.path(), dir.path()).view.by, By::Board);
    assert_eq!(shot.setting("ui.view").text(), Some("board"));
}

/// Вид `board` в узком окне — обычный список: раздела «Готово» под «Все» в нём нет.
#[test]
fn a_narrow_board_shows_no_done_tasks_in_the_list() {
    let shot = shot();
    for by in [By::State, By::Board] {
        let mut ui = Ui { view: Fold { by, ..Fold::default() }, ..on("a") };
        let screen = seen_at(&shot, &mut ui, 69, 30);
        assert!(!screen.contains("▸ Готово"), "{by:?}: {screen}");
    }
}

/// Карточка, открытая в узком окне, после расширения остаётся своей: `←` возвращает к списку.
#[test]
fn a_whole_card_on_the_board_does_not_walk_the_columns() {
    let shot = mock();
    for code in [KeyCode::Left, KeyCode::Char('h'), KeyCode::Right, KeyCode::Char('l')] {
        let mut ui = on_board("shop-16");
        seen_at(&shot, &mut ui, 60, 30);
        key(&mut ui, &shot, KeyCode::Right);
        assert!(ui.whole);
        let screen = seen_at(&shot, &mut ui, 120, 40);
        assert!(!screen.contains("←↑↓→"), "{screen}");
        key(&mut ui, &shot, code);
        assert_eq!(ui.selected.as_deref(), Some("shop-16"), "{code:?}");
        assert_eq!(ui.whole, matches!(code, KeyCode::Right | KeyCode::Char('l')), "{code:?}");
    }
}

/// Возвращать ради запуска нечего: отказ звучит до возврата, как у `s` на неотложенной.
#[test]
fn the_backlog_does_not_return_what_the_queue_would_not_take() {
    let is = |id: &str, status: &str, kind: &str, labels: &[&str]| {
        json!({"id": id, "title": id, "status": status, "issue_type": kind, "labels": labels, "created_at": t(0),
               "parent": id.split_once('.').map_or("", |x| x.0)})
    };
    let all = json!([
        is("p-1", "deferred", "task", &["ready-for-human"]),
        is("p-2", "deferred", "epic", &[]),
        is("p-2.1", "open", "task", &["ready-for-human"]),
        is("p-2.2", "deferred", "task", &[]),
        is("p-3", "deferred", "epic", &[]),
        is("p-3.1", "deferred", "task", &[]),
    ]);
    let shot = Shot { forest: of(all), ..Shot::default() };
    for id in ["p-1", "p-2", "p-3", "p-3.1"] {
        let mut ui = backlog(id);
        for _ in 0..2 {
            assert_eq!(press(&mut ui, &shot, 's'), None, "{id}");
        }
        assert!(ui.flash.is_some(), "{id}");
    }
    // Тот же эпик, уже возвращённый в работу, отвечает так же.
    let mut open: Vec<Issue> = shot.forest.as_ref().unwrap().issues().cloned().collect();
    open.iter_mut().filter(|x| x.id == "p-2").for_each(|x| x.status = Status::Open);
    let shot = Shot { forest: Some(Forest::new(open)), ..Shot::default() };
    let mut ui = on("p-2");
    ui.view.by = By::Specs;
    assert_eq!((press(&mut ui, &shot, 's'), press(&mut ui, &shot, 's')), (None, None));
    assert!(ui.flash.as_deref().is_some_and(|f| f.contains("нет готовых задач")), "{:?}", ui.flash);
}

fn board_snapshot(width: u16, height: u16) -> String {
    let screen = seen_at(&mock(), &mut on_board("shop-14"), width, height);
    screen.lines().map(|l| format!("{}\n", l.trim_end())).collect()
}

#[test]
fn the_board_at_200_by_60() {
    let expected = r#"  Нужен ваш ответ                                                                                                                                                                               магазин
 Очередь Оплата по частям · 1 из 7 готово                                                                                                                                  вся очередь: 0 с · 0 токенов
 ████████████████████████████◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░
 ( Все 7 ) Нужны вы 1  Идут 1  Ждут других 2  Начать 2  Ваши дела 1  Бэклог 0  Готово 1                                                                                                        f фильтр
 Нужны вы 2                              Дальше 4                                Пишет код 1                             Проверка 0                              Готово 1
┏━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━┓╭──────────────────────────────────────╮╭──────────────────────────────────────╮                                        ╭──────────────────────────────────────╮
┃14 Скидка по купону                   ┃│18 История платежей покупателя за всё ││16 Возврат денег                      │                                        │3 Корзина                             │
┃Какую скидку брать, если подходят две?┃│время                                 ││пишет код · 12 мин                    │                                        │сделана                               │
┗━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━┛│после 16                              │╰──────────────────────────────────────╯                                        ╰──────────────────────────────────────╯
 Ваши дела                              ╰──────────────────────────────────────╯
╭──────────────────────────────────────╮╭──────────────────────────────────────╮
│7 Подписать договор с банком          ││17 Чек на почту                       │
│сделайте сами и закройте              ││можно начать                          │
╰──────────────────────────────────────╯╰──────────────────────────────────────╯
                                        ╭──────────────────────────────────────╮
                                        │19 Письмо о просрочке платежа         │
                                        │после 17                              │
                                        ╰──────────────────────────────────────╯
                                        ╭──────────────────────────────────────╮
                                        │20 Напоминание за день до списания    │
                                        │денег с карты покупателя              │
                                        │можно начать                          │
                                        ╰──────────────────────────────────────╯














╭ shop-14 ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│● Какую скидку брать, если подходят две?                                                                                                                                                              │
│                                                                                                                                                                                                      │
│ Enter  Большую · советует агент                                                                                                                                                                      │
│ 2  Сложить обе                                                                                                                                                                                       │
│ a  Ответить своими словами                                                                                                                                                                           │
│                                                                                                                                                                                                      │
│Нет критериев приёмки                                                                                                                                                                                 │
│                                                                                                                                                                                                      │
│Скидка по купону                                                                                                                                                                                      │
│                                                                                                                                                                                                      │
│Что сделать                                                                                                                                                                                           │
│В задаче сказано применить скидку, а у части товаров уже есть своя.                                                                                                                                   │
│                                                                                                                                                                                                      │
│P0                                                                                                                                                                                                    │
│                                                                                                                                                                                                      │
│                                                                                                                                                                                                      │
│                                                                                                                                                                                                      │
│                                                                                                                                                                                                      │
│                                                                                                                                                                                                      │
│                                                                                                                                                                                                      │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
  ←↑↓→  выбор   Enter  ответить   /  поиск   ?  ещё                                                                                                                        неделя 15%, сброс 26 декабря
"#;
    assert_eq!(board_snapshot(200, 60), expected);
}

#[test]
fn the_board_at_140_by_40() {
    let expected = r#"  Нужен ваш ответ                                                                                                                   магазин
 Очередь Оплата по частям · 1 из 7 готово                                                                      вся очередь: 0 с · 0 токенов
 ███████████████████◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░
 ( Все 7 ) Нужны вы 1  Идут 1  Ждут других 2  Начать 2  Ваши дела 1  Бэклог 0  Готово 1                                            f фильтр
 Нужны вы 2                  Дальше 4                    Пишет код 1                 Проверка 0                  Готово 1
┏━━━━━━━━━━━━━━━━━━━━━━━━━━┓╭──────────────────────────╮╭──────────────────────────╮                            ╭──────────────────────────╮
┃14 Скидка по купону       ┃│18 История платежей       ││16 Возврат денег          │                            │3 Корзина                 │
┃Какую скидку брать, если …┃│покупателя за всё время   ││пишет код · 12 мин        │                            │сделана                   │
┗━━━━━━━━━━━━━━━━━━━━━━━━━━┛│после 16                  │╰──────────────────────────╯                            ╰──────────────────────────╯
 Ваши дела                  ╰──────────────────────────╯
╭──────────────────────────╮╭──────────────────────────╮
│7 Подписать договор с     ││17 Чек на почту           │
│банком                    ││можно начать              │
│сделайте сами и закройте  │╰──────────────────────────╯
╰──────────────────────────╯╭──────────────────────────╮
                            │19 Письмо о просрочке     │
                            │платежа                   │
                            │после 17                  │
                            ╰──────────────────────────╯
                            ╭──────────────────────────╮
                            │20 Напоминание за день до │
                            │списания денег с карты…   │
                            │можно начать              │
                            ╰──────────────────────────╯

╭ shop-14 ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╮
│● Какую скидку брать, если подходят две?                                                                                                  │
│                                                                                                                                          │
│ Enter  Большую · советует агент                                                                                                          │
│ 2  Сложить обе                                                                                                                           │
│ a  Ответить своими словами                                                                                                               │
│                                                                                                                                          │
│Нет критериев приёмки                                                                                                                     │
│                                                                                                                                          │
│Скидка по купону                                                                                                                          │
│                                                                                                                                          │
│Что сделать                                                                                                                               │
│В задаче сказано применить скидку, а у части товаров уже есть своя.                                                                       │
╰──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────╯
  ←↑↓→  выбор   Enter  ответить   /  поиск   ?  ещё                                                            неделя 15%, сброс 26 декабря
"#;
    assert_eq!(board_snapshot(140, 40), expected);
}

#[test]
fn the_board_at_100_by_30() {
    let expected = r#"  Нужен ваш ответ                                                                           магазин
 Очередь Оплата по частям · 1 из 7 готово                              вся очередь: 0 с · 0 токенов
 ██████████████◆◆◆◆◆◆◆◆◆◆◆◆◆◆▓▓▓▓▓▓▓▓▓▓▓▓▓▓░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░
 ( Все 7 ) Нужны вы 1  Идут 1  Ждут других 2  Начать 2  Ваши дела 1  Бэклог 0  Готово 1    f фильтр
 Нужны вы 2            Дальше 4              Пишет код 1           Проверка 0  Готово 1
┏━━━━━━━━━━━━━━━━━━━━┓╭────────────────────╮╭────────────────────╮            ╭────────────────────╮
┃14 Скидка по купону ┃│18 История платежей ││16 Возврат денег    │            │3 Корзина           │
┃Какую скидку брать,…┃│покупателя за всё…  ││пишет код · 12 мин  │            │сделана             │
┗━━━━━━━━━━━━━━━━━━━━┛│после 16            │╰────────────────────╯            ╰────────────────────╯
 Ваши дела            ╰────────────────────╯
╭────────────────────╮╭────────────────────╮
│7 Подписать договор ││17 Чек на почту     │
│с банком            ││можно начать        │
│сделайте сами и зак…│╰────────────────────╯
╰────────────────────╯



                       ↓ ещё 2
╭ shop-14 ─────────────────────────────────────────────────────────────────────────────────────────╮
│● Какую скидку брать, если подходят две?                                                          │
│                                                                                                  │
│ Enter  Большую · советует агент                                                                  │
│ 2  Сложить обе                                                                                   │
│ a  Ответить своими словами                                                                       │
│                                                                                                  │
│Нет критериев приёмки                                                                             │
│                                                                                                  │
╰──────────────────────────────────────────────────────────────────────────────────────────────────╯
  ←↑↓→  выбор   Enter  ответить   /  поиск   ?  ещё                    неделя 15%, сброс 26 декабря
"#;
    assert_eq!(board_snapshot(100, 30), expected);
}

/// Очередь на два места, 81 минута: 3 сделана, 14 после проверки спрашивает, 16 проверяется,
/// 17 упёрлась в лимит, с 40-й по 50-ю минуту была пауза.
fn timed() -> Shot {
    let mut shot = mock();
    shot.now = t(81);
    let q = shot.queue.as_mut().unwrap();
    q.jobs[0].since = t(20);
    q.jobs.push(Job { issue: "shop-17".into(), session: None, since: t(52), stopped: true, words: Words::GoOn });
    let marks = |all: &[(i64, Phase)]| all.iter().map(|&(at, phase)| Mark { at: t(at), phase }).collect();
    shot.marks = [
        (
            "shop-3".to_owned(),
            marks(&[
                (0, Phase::Works),
                (20, Phase::Checks),
                (26, Phase::Accept),
                (28, Phase::Merge),
                (30, Phase::Closed),
            ]),
        ),
        ("shop-14".to_owned(), marks(&[(0, Phase::Works), (25, Phase::Checks), (32, Phase::Human)])),
        ("shop-16".to_owned(), marks(&[(52, Phase::Works), (75, Phase::Accept)])),
        ("shop-17".to_owned(), marks(&[(52, Phase::Works), (62, Phase::Limit)])),
    ]
    .into();
    shot.settled.parallel = 2;
    shot.pauses = vec![(t(40), t(50))];
    shot.events = vec![
        Event { at: t(30), issue: Some("shop-3".into()), text: "сделана за 30 мин".into() },
        Event { at: t(50), issue: None, text: "ревью, круг 1: 2 замечания, $0.40, 30 с".into() },
    ];
    shot
}

/// Строка задачи в списке по началу названия.
fn row_of<'a>(screen: &'a str, title: &str) -> &'a str {
    screen.lines().find(|l| l.contains(title)).unwrap_or_else(|| panic!("{title}: {screen}"))
}

#[test]
fn a_task_of_the_queue_shows_its_path_in_its_row() {
    let shot = timed();
    let mut ui = Ui { view: Fold { filter: Filter::All, ..Fold::default() }, ..on("shop-14") };
    let screen = seen(&shot, &mut ui);
    assert!(row_of(&screen, "Скидка по купону").contains("●──◆──○──○"), "{screen}");
    assert!(row_of(&screen, "Возврат денег").contains("●──●──◉──○"), "{screen}");
    assert!(row_of(&screen, "Чек на почту").contains("◉──○──○──○"), "{screen}");
    // Задача, которую очередь ещё не брала, пути не имеет.
    let (list, _) = halves(&screen);
    assert!(!row_of(&list, "Напоминание за день").contains("──"), "{list}");
    let done = seen(&shot, &mut Ui { view: Fold { filter: Filter::Done, ..Fold::default() }, ..Ui::default() });
    assert!(row_of(&halves(&done).0, "Корзина").contains("●──●──●──●"), "{done}");

    // Шаг, где ждут человека, жёлтый.
    let buffer = frame(&shot, &mut on("shop-14"), 140);
    let color = |sign: &str| {
        let (x, y) = found(&buffer, sign);
        buffer.content()[y * 140 + x].fg
    };
    assert_ne!(color("◆──○"), color("◉──○"));
}

#[test]
fn the_path_goes_before_the_title_is_cut() {
    let mut shot = timed();
    let long = "Возврат денег покупателю на ту же карту, с которой платили";
    let task = json!({"id": "x-1", "title": long, "status": "in_progress", "created_at": t(0)});
    shot.forest = of(json!([task]));
    let q = shot.queue.as_mut().unwrap();
    q.target = Target::Project;
    q.jobs = vec![Job { issue: "x-1".into(), session: None, since: t(1), stopped: false, words: Words::GoOn }];
    q.parked.clear();
    let mut without = 0;
    for width in 40..=109 {
        let screen = seen_at(&shot, &mut on("x-1"), width, 24);
        let row = screen.lines().find(|l| l.contains("Возврат")).unwrap();
        if row.contains("──") {
            assert!(row.contains(long), "{width}: {row}");
        } else if row.contains(long) {
            without += 1;
        }
    }
    assert!(without > 0);
}

#[test]
fn up_from_the_first_task_chooses_the_queue_and_down_returns() {
    let shot = timed();
    let mut ui = on("shop-14");
    seen(&shot, &mut ui);
    key(&mut ui, &shot, KeyCode::Up);
    let screen = seen(&shot, &mut ui);
    assert!(screen.lines().nth(1).unwrap().starts_with("▸Очередь Оплата по частям"), "{screen}");
    for part in ["Место 1", "Место 2", "Вы", "Последние события", "круг 1: 2 замечания"]
    {
        assert!(screen.contains(part), "{part}: {screen}");
    }
    // Клавиши задач по строке очереди ничего не делают, и выбор остаётся.
    for c in ['s', 'b', 'x', 'a', ' ', 'y'] {
        assert_eq!(press(&mut ui, &shot, c), None, "{c}");
        assert!(seen(&shot, &mut ui).contains("▸Очередь"), "{c}");
    }
    key(&mut ui, &shot, KeyCode::Up);
    assert!(seen(&shot, &mut ui).contains("▸Очередь"));
    key(&mut ui, &shot, KeyCode::Down);
    key(&mut ui, &shot, KeyCode::Down);
    assert!(!seen(&shot, &mut ui).contains("▸Очередь"));
    assert_eq!(ui.selected.as_deref(), Some("shop-14"));

    // Где карточки рядом нет, шкала открывается по →.
    let mut narrow = on("shop-14");
    seen_at(&shot, &mut narrow, 60, 30);
    key(&mut narrow, &shot, KeyCode::Up);
    assert!(!seen_at(&shot, &mut narrow, 60, 30).contains("Место 1"));
    key(&mut narrow, &shot, KeyCode::Right);
    assert!(seen_at(&shot, &mut narrow, 60, 30).contains("Место 1"));
    key(&mut narrow, &shot, KeyCode::Left);
    assert!(!seen_at(&shot, &mut narrow, 60, 30).contains("Место 1"));

    // Без очереди выбирать нечего.
    let without = Shot { queue: None, ..timed() };
    let mut ui = on("shop-14");
    key(&mut ui, &without, KeyCode::Up);
    assert!(!seen(&without, &mut ui).contains("Место 1"));
}

/// Карточка очереди на весь экран: строки шкалы по подписям.
fn scale_of(shot: &Shot) -> Vec<String> {
    let mut ui = Ui { selected: Some("queue:".into()), queued: true, whole: true, ..Ui::default() };
    let screen = seen(shot, &mut ui);
    let rows = screen.lines().skip_while(|l| !l.contains("Место 1")).take_while(|l| !l.contains('│') || l.len() > 2);
    rows.map(str::to_owned).collect()
}

#[test]
fn nothing_on_the_scale_goes_past_now_and_waiting_leaves_the_places_empty() {
    let mut shot = timed();
    let screen = scale_of(&shot);
    let axis = screen.iter().find(|l| l.matches('│').count() == 3).unwrap();
    let now = axis.chars().collect::<Vec<_>>().iter().enumerate().filter(|(_, c)| **c == '│').nth(1).unwrap().0;
    for row in screen.iter().take_while(|l| *l != axis) {
        let last = row.chars().enumerate().filter(|(_, c)| ['▇', '░'].contains(c)).map(|(i, _)| i).last();
        assert!(last.is_none_or(|i| i < now), "{row}\n{axis}");
    }
    let lanes: Vec<&String> = screen.iter().filter(|l| l.contains("Место")).collect();
    assert_eq!(lanes.len(), 2, "{screen:?}");
    // Коды и проверки различимы без цвета.
    assert!(lanes[0].contains('▇') && lanes[0].contains('░'), "{screen:?}");
    // На пустых местах — пауза и лимит словами.
    assert!(lanes.iter().any(|l| l.contains("пауза")), "{screen:?}");
    // Первое место в это время занято другой задачей: подпись — только на пустом.
    assert!(lanes[1].contains("лимит") && !lanes[0].contains("лимит"), "{screen:?}");

    // Пауза идёт сейчас: от её начала до «сейчас» подпись, а не работа.
    shot.queue.as_mut().unwrap().pause = Some(Pause::User);
    shot.queue.as_mut().unwrap().jobs.clear();
    shot.stood = Some(t(62));
    shot.marks.insert(
        "shop-16".into(),
        vec![Mark { at: t(52), phase: Phase::Works }, Mark { at: t(62), phase: Phase::Closed }],
    );
    let screen = scale_of(&shot);
    assert!(screen.iter().filter(|l| l.contains("Место")).all(|l| l.matches("пауза").count() >= 1), "{screen:?}");
}

/// Снимок с выбранной очередью; часы зависят от пояса машины и заменены.
fn queue_snapshot(width: u16, height: u16) -> String {
    let shot = timed();
    let mut ui = on("shop-14");
    seen_at(&shot, &mut ui, width, height);
    key(&mut ui, &shot, KeyCode::Up);
    let screen = seen_at(&shot, &mut ui, width, height);
    let mut chars: Vec<char> =
        screen.lines().map(|l| format!("{}\n", l.trim_end())).collect::<String>().chars().collect();
    for i in 2..chars.len().saturating_sub(2) {
        if chars[i] == ':' && [i - 2, i - 1, i + 1, i + 2].iter().all(|&j| chars[j].is_ascii_digit()) {
            [chars[i - 2], chars[i - 1], chars[i + 1], chars[i + 2]] = ['0'; 4];
        }
    }
    chars.into_iter().collect()
}

#[test]
fn the_queue_with_its_scale_at_140_by_40() {
    let expected = r#"  Нужен ваш ответ                                                                                                                   магазин
▸Очередь Оплата по частям · 1 из 7 готово                                                                      вся очередь: 0 с · 0 токенов
 ███████████████████◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆◆▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░
 ( Все 7 ) Нужны вы 1  Идут 2  Ждут других 2  Начать 1  Ваши дела 1  Бэклог 0  Готово 1                                            f фильтр
╭ Задачи проекта ──────────────────────────────────────────────────────────────────╮╭ Очередь Оплата по частям ────────────────────────────╮
│ Нужно от вас · 1 — ответьте на вопрос: Какую скидку брать, если подходят две?    ││ Место 1 ▇▇▇▇14▇▇▇▇▇░░░░   пауза ▇▇▇▇16▇▇▇▇▇░░░       │
│ ● 14  Скидка по купону  ●──◆──○──○   Оплата по частям                            ││ Место 2 ▇▇▇▇3▇▇▇▇░░░░░    пауза ▇17▇▇  лимит         │
│                                                                                  ││ Вы                     ▇▇▇▇▇▇▇▇▇▇14▇▇▇▇▇▇▇▇▇▇▇       │
│ Идёт · 2                                                                         ││         00:00         00:00         00:00     │ 00:00│
│ ● 16  Возврат денег     ●──●──◉──○   очередь проверяет работу                    ││                                                      │
│  ╰─ 18  История платежей покупателя за всё время                 Оплата по частям││Последние события, новое сверху                       │
│ ● 17  Чек на почту      ◉──○──○──○   сессия запускается                          ││00:00        ревью, круг 1: 2 замечания, $0.40, 30 с  │
│  ╰─ 19  Письмо о просрочке платежа                                               ││00:00  3     сделана за 30 мин                        │
│                                                                                  ││                                                      │
│ Можно начать · 1                                                                 ││                                                      │
│ ▶ 20  Напоминание за день до списания денег с карты покупателя   Оплата по частям││                                                      │
│                                                                                  ││                                                      │
│ Ваши дела, агент их не сделает · 1                                               ││                                                      │
│ ◇ 7   Подписать договор с банком                                 Оплата по частям││                                                      │
│                                                                                  ││                                                      │
│                                                                                  ││                                                      │
│                                                                                  ││                                                      │
│                                                                                  ││                                                      │
│                                                                                  ││                                                      │
│                                                                                  ││                                                      │
│                                                                                  ││                                                      │
│                                                                                  ││                                                      │
│                                                                                  ││                                                      │
│                                                                                  ││                                                      │
│                                                                                  ││                                                      │
│                                                                                  ││                                                      │
│                                                                                  ││                                                      │
│                                                                                  ││                                                      │
│                                                                                  ││                                                      │
│                                                                                  ││                                                      │
│                                                                                  ││                                                      │
│                                                                                  ││                                                      │
│                                                                                  ││                                                      │
╰──────────────────────────────────────────────────────────────────────────────────╯╰──────────────────────────────────────────────────────╯
  ↓  к задачам   /  поиск   ?  ещё                                                                             неделя 15%, сброс 26 декабря
"#;
    assert_eq!(queue_snapshot(140, 40), expected);
}

#[test]
fn the_queue_with_its_scale_at_90_by_34() {
    let expected = r#"  Нужен ваш ответ                                                                 магазин
▸Очередь Оплата по частям · 1 из 7 готово                    вся очередь: 0 с · 0 токенов
 ████████████◆◆◆◆◆◆◆◆◆◆◆◆▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░
 ( Все 7 ) Нужны вы 1  Идут 2  Ждут других 2  Начать 1  Ваши дела 1  Бэклог 0  Готово 1
╭ Задачи проекта ────────────────────────────────────────────────────────────────────────╮
│ Нужно от вас · 1 — ответьте на вопрос: Какую скидку брать, если подходят две?          │
│ ● 14  Скидка по купону  ●──◆──○──○   Оплата по частям                                  │
│ Идёт · 2                                                                               │
│ ● 16  Возврат денег     ●──●──◉──○   очередь проверяет работу                          │
│  ╰─ 18  История платежей покупателя за всё время                       Оплата по частям│
│ ● 17  Чек на почту      ◉──○──○──○   сессия запускается                                │
│  ╰─ 19  Письмо о просрочке платежа                                                     │
│ Можно начать · 1                                                                       │
│ ▶ 20  Напоминание за день до списания денег с карты покупателя         Оплата по частям│
│ Ваши дела, агент их не сделает · 1                                                     │
╰────────────────────────────────────────────────────────────────────────────────────────╯
╭ Очередь Оплата по частям ──────────────────────────────────────────────────────────────╮
│ Место 1 ▇▇▇▇▇▇▇▇▇▇14▇▇▇▇▇▇▇▇▇▇░░░░░░         пауза    ▇▇▇▇▇▇▇▇▇16▇▇▇▇▇▇▇▇▇░░░░░░       │
│ Место 2 ▇▇▇▇▇▇▇▇3▇▇▇▇▇▇▇▇░░░░░░░░░           пауза    ▇▇▇17▇▇▇▇      лимит             │
│ Вы                                  ▇▇▇▇▇▇▇▇▇▇▇▇▇▇▇▇▇▇▇▇▇14▇▇▇▇▇▇▇▇▇▇▇▇▇▇▇▇▇▇▇▇▇       │
│         00:00        00:00        00:00         00:00        00:00        00:00 │ 00:00│
│                                                                                        │
│Последние события, новое сверху                                                         │
│00:00        ревью, круг 1: 2 замечания, $0.40, 30 с                                    │
│00:00  3     сделана за 30 мин                                                          │
│                                                                                        │
│                                                                                        │
│                                                                                        │
│                                                                                        │
│                                                                                        │
│                                                                                        │
│                                                                                        │
╰────────────────────────────────────────────────────────────────────────────────────────╯
  ↓  к задачам   /  поиск   ?  ещё                           неделя 15%, сброс 26 декабря
"#;
    assert_eq!(queue_snapshot(90, 34), expected);
}

#[test]
fn the_same_task_in_another_view_keeps_the_window() {
    let shot = shot();
    let mut ui = on("a");
    seen(&shot, &mut ui);
    press(&mut ui, &shot, 'o');
    chord(&mut ui, &shot, ']');
    // Та же задача в другом виде: шапка раздела у неё другая, а выбор — тот же.
    press(&mut ui, &shot, 'v');
    assert!(ui.attached.is_some(), "окошко закрылось при той же задаче: {:?}", ui.view);
    assert_eq!(ui.selected.as_deref(), Some("a"));
}

#[test]
fn a_short_window_with_typing_still_shows_the_window() {
    let shot = shot();
    let mut ui = on("a");
    seen(&shot, &mut ui);
    press(&mut ui, &shot, 'o');
    let screen = seen_at(&shot, &mut ui, 120, 9);
    assert!(screen.contains("Ctrl+]"), "ввод агенту, а окошка не видно: {screen}");
    assert_eq!(
        press(&mut ui, &shot, 'q'),
        Some(Action::Type { key: KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE) })
    );
}

fn type_in(ui: &mut Ui, shot: &Shot, text: &str) {
    text.chars().for_each(|c| assert_eq!(press(ui, shot, c), None, "набор ничего не делает"));
}

fn pushed(ui: &mut Ui, shot: &Shot, code: KeyCode) -> Option<Action> {
    ui.press(KeyEvent::new(code, KeyModifiers::NONE), shot)
}

#[test]
fn findings_are_typed_one_after_another() {
    let shot = shot();
    let mut ui = Ui::default();
    assert_eq!(press(&mut ui, &shot, 'n'), None);
    for text in ["q молчит", "б", "v"] {
        type_in(&mut ui, &shot, text);
        assert_eq!(pushed(&mut ui, &shot, KeyCode::Enter), Some(Action::Found { text: text.into(), shots: vec![] }));
        ui.saved();
    }
    let screen = seen(&shot, &mut ui);
    assert!(screen.contains("Находка ›") && screen.contains("записано: 3"), "{screen}");
    type_in(&mut ui, &shot, "  ");
    assert_eq!(pushed(&mut ui, &shot, KeyCode::Enter), None, "пустая не сохраняется");
}

#[test]
fn an_unsaved_finding_waits_for_the_field_to_be_opened_again() {
    let shot = shot();
    let mut ui = Ui::default();
    press(&mut ui, &shot, 'n');
    type_in(&mut ui, &shot, "не до");
    ui.paste("писано\r\nи вторая строка");
    assert_eq!(pushed(&mut ui, &shot, KeyCode::Esc), None, "Esc закрывает поле, а не экран");
    assert!(!seen(&shot, &mut ui).contains("Находка ›"));
    // Русская раскладка: та же клавиша — «т».
    press(&mut ui, &shot, 'т');
    assert!(seen(&shot, &mut ui).contains("не дописано⏎и вторая строка"));
    let text = "не дописано\nи вторая строка".into();
    assert_eq!(pushed(&mut ui, &shot, KeyCode::Enter), Some(Action::Found { text, shots: vec![] }));
}

#[test]
fn the_top_says_how_many_findings_wait() {
    let mut shot = shot();
    assert!(!seen(&shot, &mut Ui::default()).contains("Находок"));
    shot.found = 3;
    assert!(line(&seen(&shot, &mut Ui::default()), 0).contains("Находок 3 · N разобрать"));
    shot.files = set_up(r#"{"keys":{"found":"m"}}"#);
    assert!(line(&seen(&shot, &mut Ui::default()), 0).contains("Находок 3 · M разобрать"));
    let mut ui = Ui::default();
    press(&mut ui, &shot, 'n');
    assert!(!ui.jot.open, "прежняя клавиша поле не открывает");
    press(&mut ui, &shot, 'm');
    assert!(ui.jot.open);
}

#[test]
fn pictures_join_a_finding_from_the_clipboard_and_by_dragging() {
    let shot = shot();
    let mut ui = Ui::default();
    let paste_key = |ui: &mut Ui, c: char| ui.press(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL), &shot);
    assert_eq!(paste_key(&mut ui, 'v'), None, "вне поля Ctrl+V ничего не делает");
    press(&mut ui, &shot, 'n');
    assert_eq!(paste_key(&mut ui, 'v'), Some(Action::Picture));
    assert_eq!(paste_key(&mut ui, 'м'), Some(Action::Picture));
    let image = |tail: u8| bdvr::found::image(vec![0xff, 0xd8, 0xff, tail]).unwrap();
    ui.add_shot(image(1));
    assert_eq!(ui.jot.text, "[снимок 1]");

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("два слова.jpg");
    std::fs::write(&file, [0xff, 0xd8, 0xff, 2]).unwrap();
    ui.paste(&format!("{} ", file.display().to_string().replace(' ', "\\ ")));
    assert_eq!(ui.jot.text, "[снимок 1] [снимок 2]");
    std::fs::write(&file, "не картинка").unwrap();
    ui.paste(&file.display().to_string());
    let screen = seen(&shot, &mut ui);
    assert!(screen.contains("не картинка"), "{screen}");
    assert_eq!((ui.jot.text.as_str(), ui.jot.shots.len()), ("[снимок 1] [снимок 2]", 2), "поле цело");

    // Пометка стирается целиком вместе со снимком.
    pushed(&mut ui, &shot, KeyCode::Backspace);
    assert_eq!((ui.jot.text.as_str(), ui.jot.shots.len()), ("[снимок 1] ", 1));
    let sent = Some(Action::Found { text: "[снимок 1] ".into(), shots: vec![image(1)] });
    assert_eq!(pushed(&mut ui, &shot, KeyCode::Enter), sent);
    ui.saved();
    assert!(ui.jot.shots.is_empty() && ui.jot.text.is_empty());
}

fn drafted() -> Shot {
    let finding = |id: u64, text: &str| bdvr::found::Finding {
        id,
        at: t(0),
        text: text.into(),
        branch: None,
        commit: None,
        shots: vec![],
    };
    let entry = |kind, title: &str, findings: &[u64]| bdvr::found::Entry {
        kind,
        title: title.into(),
        findings: findings.to_vec(),
        files: vec![],
        complexity: Level::Simple,
        task: None,
        taken: None,
        picked: None,
    };
    use bdvr::found::Kind;
    let mut shot = shot();
    shot.notes = vec![finding(1, "кнопка молчит"), finding(2, "опять молчит"), finding(3, "а так и надо?")];
    shot.found = 3;
    shot.draft = vec![entry(Kind::Bug, "Оплата молчит", &[1, 2]), entry(Kind::Question, "Так и надо", &[3])];
    shot
}

#[test]
fn findings_are_sorted_from_the_screen_on_the_second_press() {
    let mut shot = shot();
    shot.found = 3;
    let mut ui = Ui::default();
    assert_eq!(press(&mut ui, &shot, 'N'), None);
    assert!(seen(&shot, &mut ui).contains("Разобрать находки: 3?"));
    assert_eq!(press(&mut ui, &shot, 'Т'), Some(Action::Sort), "русская раскладка");
    assert_eq!(press(&mut ui, &shot, 'N'), None);
    press(&mut ui, &shot, 'j');
    assert_eq!(press(&mut ui, &shot, 'N'), None, "другая клавиша отменила вопрос");

    shot.sorting = true;
    assert!(line(&seen(&shot, &mut ui), 0).contains("разбираю находки"));
    assert_eq!((press(&mut ui, &shot, 'N'), press(&mut ui, &shot, 'N')), (None, None), "второй разбор не начинается");

    shot.sorting = false;
    shot.found = 0;
    assert_eq!(press(&mut ui, &shot, 'N'), None);
    assert!(seen(&shot, &mut ui).contains("находок нет"));
}

#[test]
fn a_draft_is_reviewed_edited_and_taken_on_the_second_press() {
    let mut shot = drafted();
    let mut ui = Ui::default();
    assert!(line(&seen(&shot, &mut ui), 0).contains("Разобрано: 2 · N посмотреть"));
    press(&mut ui, &shot, 'N');
    let screen = seen(&shot, &mut ui);
    assert!(screen.contains("[x] 1. [баг, простая] Оплата молчит") && screen.contains("[ ] 2. [вопрос"), "{screen}");
    assert!(screen.contains("опять молчит"), "пункт рядом: {screen}");

    let Some(Action::Draft { number: 1, entry }) = press(&mut ui, &shot, ' ') else {
        panic!("пробел снимает")
    };
    assert_eq!(entry.picked, Some(false));
    let Some(Action::Draft { entry, .. }) = press(&mut ui, &shot, 'd') else { panic!("вид") };
    assert_eq!(entry.kind, bdvr::found::Kind::Improvement);

    press(&mut ui, &shot, 'e');
    for _ in 0..6 {
        pushed(&mut ui, &shot, KeyCode::Backspace);
    }
    press(&mut ui, &shot, 'q');
    ui.paste("и s");
    assert!(seen(&shot, &mut ui).contains("Название › Оплата qи s"));
    let Some(Action::Draft { entry, .. }) = pushed(&mut ui, &shot, KeyCode::Enter) else { panic!("название") };
    assert_eq!(entry.title, "Оплата qи s");

    // Похожее на секрет в черновик не попадает, как и в поле находки.
    press(&mut ui, &shot, 'e');
    ui.paste(" password=hunter2hunter2");
    let Some(Action::Draft { entry, .. }) = pushed(&mut ui, &shot, KeyCode::Enter) else { panic!("название") };
    assert!(!entry.title.contains("hunter2"), "{}", entry.title);

    pushed(&mut ui, &shot, KeyCode::Enter);
    let screen = seen(&shot, &mut ui);
    assert!(screen.contains("Пункт 1") && !screen.contains("Черновик:"), "пункт целиком: {screen}");
    pushed(&mut ui, &shot, KeyCode::Esc);

    assert_eq!(press(&mut ui, &shot, 's'), None);
    assert!(seen(&shot, &mut ui).contains("Завести задачи: 1"));
    assert_eq!(press(&mut ui, &shot, 's'), Some(Action::Take { numbers: vec![1] }));

    // Снятое всё — брать нечего.
    shot.draft[0].picked = Some(false);
    assert_eq!((press(&mut ui, &shot, 's'), press(&mut ui, &shot, 's')), (None, None));
    assert!(seen(&shot, &mut ui).contains("ничего не отмечено"));

    // Записанное после разбора разбирается из черновика.
    shot.notes.push(bdvr::found::Finding { id: 4, ..shot.notes[0].clone() });
    shot.found = 4;
    pushed(&mut ui, &shot, KeyCode::Down);
    assert!(seen(&shot, &mut ui).contains("После разбора записано: 1"));
    press(&mut ui, &shot, 'N');
    assert_eq!(press(&mut ui, &shot, 'N'), Some(Action::Sort));

    // Всё взято или убрано — черновика на экране нет.
    shot.draft[0].taken = Some("x-1".into());
    shot.notes.retain(|f| f.id != 3);
    let screen = seen(&shot, &mut ui);
    assert!(ui.review.is_none() && screen.contains("Находок 4 · N разобрать"), "{screen}");
}

#[test]
fn a_narrow_window_shows_the_draft_or_one_entry_and_a_low_one_a_line() {
    let shot = drafted();
    let mut ui = Ui::default();
    press(&mut ui, &shot, 'N');
    let list = seen_at(&shot, &mut ui, 109, 30);
    assert!(list.contains("Черновик:") && !list.contains("Пункт 1"), "{list}");
    assert!(seen_at(&shot, &mut ui, 110, 30).contains("Пункт 1"));
    pushed(&mut ui, &shot, KeyCode::Enter);
    let one = seen_at(&shot, &mut ui, 80, 30);
    assert!(one.contains("Пункт 1") && !one.contains("Черновик:"), "{one}");
    let low = seen_at(&shot, &mut ui, 140, 9);
    assert_eq!(low.lines().filter(|l| !l.trim().is_empty()).count(), 1, "{low}");
}

#[test]
fn ctrl_s_in_the_finding_field_fixes_it_now() {
    let shot = shot();
    let mut ui = Ui::default();
    let save = |ui: &mut Ui, c: char| ui.press(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL), &shot);
    assert_eq!(save(&mut ui, 's'), None, "вне поля ничего");
    press(&mut ui, &shot, 'n');
    assert_eq!(save(&mut ui, 's'), None, "пустое не заводится");
    ui.paste("кнопка молчит");
    let fix = Some(Action::Fix { text: "кнопка молчит".into(), shots: vec![] });
    assert_eq!(save(&mut ui, 's'), fix);
    assert_eq!(save(&mut ui, 'ы'), fix);
}

/// bdvr-look.14: убранную из кончившейся очереди видно убранной и возвращают клавишей.
#[test]
fn a_task_dropped_from_an_ended_queue_can_be_returned() {
    let mut ended = shot();
    ended.queue = None;
    ended.dropped.insert("c".into());
    assert_eq!(press(&mut on("c"), &ended, 'x'), Some(Action::Drop { issue: "c".into() }));
    let seen = card(&ended, "c");
    assert!(seen.contains("Убрана из очереди") && seen.contains("Вернуть в очередь"), "{seen}");

    // Идёт другая очередь: задача не из неё.
    let mut other = shot();
    other.queue = Some(Queue::new(Target::Group("search".into()), t(0)));
    other.dropped.insert("c".into());
    assert_eq!(press(&mut on("c"), &other, 'x'), Some(Action::Drop { issue: "c".into() }));
    let seen = card(&other, "c");
    assert!(seen.contains("Убрана из очереди"), "{seen}");
}

#[test]
fn a_shown_plan_is_read_whole_and_the_code_starts_by_the_second_enter() {
    let mut shot = shot();
    let steps = vec!["Таблица заказов".to_owned(), "Тест на пустой заказ".to_owned()];
    shot.queue.as_mut().unwrap().parked[0].why = Why::Plan { steps, left: 3 };
    let screen = card(&shot, "b");
    for part in ["Показывает план", "1. Таблица заказов", "2. Тест на пустой заказ"]
    {
        assert!(screen.contains(part), "{part}: {screen}");
    }
    let mut ui = on("b");
    assert_eq!(key(&mut ui, &shot, KeyCode::Enter), None);
    assert!(ui.flash.as_deref().is_some_and(|f| f.contains("писать код b")), "{:?}", ui.flash);
    assert_eq!(key(&mut ui, &shot, KeyCode::Enter), Some(Action::Retry { issue: "b".into() }));
}
