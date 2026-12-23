//! Экран на готовом снимке: что видно и что делают клавиши.

use bdvr::board::{Delay, Event, Reason, Run, Total};
use bdvr::claude::Agent;
use bdvr::engine::{Job, Parked, Pause, Queue, Why, Words};
use bdvr::finish::Flaw;
use bdvr::forest::{Forest, Target};
use bdvr::how::How;
use bdvr::journal::{Journal, Spend};
use bdvr::pace::{Limits, Span, Window};
use bdvr::prefs::saved;
use bdvr::screen::{Action, Shot, Tab, Ui, draw};
use bdvr::settings::{Layer, Origin, TABLE, Value, find, layer};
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

/// Половины экрана 140×40 без строки «Нужно от вас»: список и карточка.
fn halves(screen: &str) -> (String, String) {
    let lines = screen.lines().filter(|l| !l.contains("Нужно от вас")).take(36);
    let cut = |l: &str| (l.chars().take(60).collect::<String>(), l.chars().skip(60).collect::<String>());
    let (list, card): (Vec<_>, Vec<_>) = lines.map(cut).unzip();
    (list.join("\n"), card.join("\n"))
}

fn on(issue: &str) -> Ui {
    Ui { selected: Some(issue.into()), ..Ui::default() }
}

fn press(ui: &mut Ui, shot: &Shot, c: char) -> Option<Action> {
    ui.press(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE), shot)
}

#[test]
fn what_needs_a_person_is_named_on_top_with_its_key() {
    let mut shot = shot();
    let top = |shot: &Shot| seen(shot, &mut Ui::default()).lines().next().unwrap().trim_end().to_owned();
    assert_eq!(top(&shot), " Нужно от вас: 2 задачи: «Задача b» — ответьте на вопрос: Синий или зелёный? → a ответить");
    // Узкий экран режет слова, а не клавишу.
    let narrow = seen_at(&shot, &mut Ui::default(), 50, 20);
    let first = narrow.lines().next().unwrap().trim_end();
    assert!(first.ends_with("… → a ответить") && first.contains("2 задачи"), "{first}");

    let flaw = Flaw::TestsCut { tests: vec!["tests/b: файл удалён".into()], free: true };
    shot.queue.as_mut().unwrap().parked[0].why = Why::Check { flaw, repeated: false };
    assert!(top(&shot).ends_with("→ r согласиться"), "согласие — не ответ агенту: {}", top(&shot));

    shot.queue.as_mut().unwrap().parked.clear();
    assert!(top(&shot).contains("1 задача: «Задача e» — сделайте её сами и закройте → bd close e"), "{}", top(&shot));

    // Решать нечего — строки нет.
    let task = json!([{"id": "c", "title": "Задача c", "status": "open", "created_at": t(0)}]);
    shot.forest = Some(Forest::new(serde_json::from_value(task).unwrap()));
    shot.queue = None;
    let screen = seen(&shot, &mut Ui::default());
    assert!(!screen.contains("Нужно от вас") && screen.starts_with('╭'), "{screen}");
}

#[test]
fn a_small_terminal_shows_the_name_and_the_state_of_the_chosen_task() {
    let title = "Переписать расчёт доставки для заказов из нескольких складов сразу";
    let task = json!([{"id": "c", "title": title, "status": "open", "created_at": t(0)}]);
    let shot = Shot { forest: Some(Forest::new(serde_json::from_value(task).unwrap())), ..Shot::default() };
    let screen = seen_at(&shot, &mut Ui::default(), 80, 24);
    let list: Vec<String> = screen.lines().map(|l| l.chars().take(40).collect()).collect();
    let at = list.iter().position(|l| l.contains("▶ c ")).unwrap_or_else(|| panic!("{screen}"));
    assert!(list[at].contains("▶ c Переписать расчёт доставки для…"), "по словам: {screen}");
    assert!(list[at + 1].contains("готова к началу"), "{screen}");
}

#[test]
fn every_action_of_the_queue_and_of_the_tasks_works_from_one_list() {
    let shot = shot();
    let mut ui = Ui::default();
    let screen = seen(&shot, &mut ui);
    assert!(screen.contains("Задачи проекта") && !screen.contains("Очередь ─"), "{screen}");
    key(&mut ui, &shot, KeyCode::Tab);
    assert_eq!(ui.tab, Tab::Settings, "вкладки две");
    key(&mut ui, &shot, KeyCode::Tab);
    assert_eq!(ui.tab, Tab::Tasks);
    for c in ['z', 'g', 'v'] {
        press(&mut ui, &shot, c);
    }
    assert!(ui.view.closed && ui.view.ready && ui.view.groups);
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
    let screen = seen(&shot, &mut ui);
    assert!(screen.contains("▸ сделано 1") && !screen.contains("Задача g"), "{screen}");
    // Вверх до строки «сделано»: она сразу под спекой.
    for _ in 0..10 {
        press(&mut ui, &shot, 'k');
    }
    press(&mut ui, &shot, 'j');
    key(&mut ui, &shot, KeyCode::Enter);
    assert!(halves(&seen(&shot, &mut ui)).0.contains("✓ g Задача g"));
    key(&mut ui, &shot, KeyCode::Left);
    assert!(!halves(&seen(&shot, &mut ui)).0.contains("✓ g Задача g"));
    // Влево от задачи — к спеке, ещё раз — свернуть: ждущие вас и идущие остаются видны.
    press(&mut ui, &shot, 'j');
    key(&mut ui, &shot, KeyCode::Left);
    key(&mut ui, &shot, KeyCode::Left);
    let screen = seen(&shot, &mut ui);
    let (list, _) = halves(&screen);
    assert!(list.contains("▸ Без спеки · можно начать 1 · ждут 2 · сделано 1"), "{screen}");
    assert!(list.contains("Задача b") && !list.contains("Задача d"), "{screen}");
}

#[test]
fn question_is_seen_whole_and_answered_in_place() {
    let (mut shot, mut ui) = (shot(), Ui::default());
    let report = "Сделал фон.\n## Changed\n- **фон** в `bg_main.css`\n## Needs a decision\nСиний или зелёный?\n\nREADY";
    let total = Total { model: "claude-opus-5-5".into(), report: report.into(), ..Total::default() };
    shot.runs.push(Run { session: "sb".into(), issue: "b".into(), started: t(2), ended: Some(t(4)), total });
    let text = seen(&shot, &mut ui);
    assert!(text.contains("● Ждёт ответа") && text.contains("┃ Вопрос") && text.contains("┃ Советую синий"), "{text}");
    assert_eq!(halves(&text).1.matches("Синий").count(), 1, "вопрос в карточке — один раз: {text}");
    assert!(text.contains("Изменено") && text.contains("• фон в bg_main.css") && !text.contains("**"), "{text}");
    assert!(!text.contains("Нужно решение") && !text.contains("READY"), "{text}");
    assert!(text.contains("спрашивает") && text.contains("a ответить") && !text.contains("bdvr answer"), "{text}");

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
fn unstarted_task_shows_its_text_and_what_it_waits_for() {
    let text = seen(&shot(), &mut on("d"));
    assert!(text.contains("ждёт «Задача c»") && text.contains("c Задача c") && text.contains("Описание d"), "{text}");
}

/// Задача с меткой для человека — не вопрос агента: клавиши очереди ей не помогут, а что делать — видно.
#[test]
fn a_task_for_a_person_says_what_to_do() {
    let (shot, mut ui) = (shot(), on("e"));
    let text = seen(&shot, &mut ui);
    assert!(text.contains("сделайте её сами и закройте") && text.contains("Её делает человек"), "{text}");
    assert!(text.contains("сделайте и закройте: bd close e"), "{text}");
    assert_eq!(press(&mut ui, &shot, 'r'), None);
    assert!(seen(&shot, &mut ui).contains("задача для вас: сделайте её и закройте командой bd close"));
}

#[test]
fn done_task_shows_its_price_and_last_words() {
    let text = seen(&shot(), &mut on("g"));
    assert!(
        text.contains("$3.40 · новое 0 · из кеша 1,4 млн · вызовов 48 · opus-5-5") && text.contains("Готово"),
        "{text}"
    );
    assert!(text.contains("закрыто 1 из 7 · за очередь 1,4 млн токенов, 7 мин работы сессий │"), "{text}");
    assert!(text.contains("неделя 30% при норме 15%"), "{text}");
    assert!(text.contains("при норме 15% │ $3,40 по прайсу API"), "{text}");
}

#[test]
fn keys_do_only_what_makes_sense() {
    let shot = shot();
    assert_eq!(press(&mut on("a"), &shot, 'o'), Some(Action::Open { session: "sa".into() }));
    assert_eq!(press(&mut on("f"), &shot, 'x'), Some(Action::Drop { issue: "f".into() }));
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
    assert!(seen(&shot, &mut on("b")).contains("Нужно от вас: 2 задачи"), "b и e, но не c");
    assert!(seen(&shot, &mut on("b")).contains("Стоит уже $41.00, больше потолка"));
}

#[test]
fn standing_queue_says_why_and_how_to_go_on() {
    let mut shot = shot();
    let q = shot.queue.as_mut().unwrap();
    q.jobs.clear();
    q.pause = Some(Pause::Ask { issue: "c".into() });
    let text = seen(&shot, &mut Ui::default());
    assert!(text.contains("Очередь стоит: следующая — c") && text.contains("p продолжить очередь"), "{text}");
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
    assert!(text.contains("начатые доводит") && text.contains("‖ доводит начатое"), "{text}");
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
    assert!(text.contains("Задачи проекта") && text.contains("Описание c") && text.contains("очереди нет"), "{text}");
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
    let all = json!([task("my-shop-2.1"), task("my-shop-3")]);
    let shot = Shot { forest: Some(Forest::new(serde_json::from_value(all).unwrap())), ..Shot::default() };
    let text = seen(&shot, &mut Ui::default());
    assert!(text.contains("▶ 2.1 Чат") && text.contains("▶ 3 Чат") && text.contains(" my-shop-2.1 Чат "), "{text}");
}

#[test]
fn finished_queue_says_how_it_ended() {
    let mut shot = Shot { queue: None, running: false, ..shot() };
    shot.events.push(Event { at: t(20), issue: None, text: "всё сделано".into() });
    assert!(seen(&shot, &mut Ui::default()).contains("Всё сделано"));
    shot.today = t(25);
    assert!(!seen(&shot, &mut Ui::default()).contains("Всё сделано"), "вчерашнее не новость");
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
    for state in [Some("done"), None] {
        shot.agents =
            state.map(|s| Agent { id: "sa".into(), state: s.into(), ..Agent::default() }).into_iter().collect();
        let text = seen_at(&shot, &mut on("a"), 220, 40);
        assert!(text.contains(words::QUEUE_CHECKS), "{state:?}: {text}");
    }
    assert!(text.contains("работала 10 мин") && !text.contains("тихо"), "{text}");
}

#[test]
fn price_of_the_queue_does_not_vanish_at_midnight() {
    let mut shot = shot();
    shot.today = t(20);
    assert!(seen(&shot, &mut on("a")).contains("│ $3,40 по прайсу"));
    // Сессия прошлой очереди — не её расход.
    shot.queue.as_mut().unwrap().started = t(5);
    assert!(seen(&shot, &mut on("a")).contains("за очередь 0 токенов, 0 с работы сессий"));
    let shot = Shot { queue: None, today: t(0), ..shot };
    assert!(seen(&shot, &mut Ui::default()).contains("сегодня 1,4 млн токенов, 7 мин работы сессий"));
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
    assert!(text.contains("c проверить как есть"), "{text}");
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
    shot.spent_by.insert("p-1.1".into(), 1_250_000);
    shot.checks.insert("p-1.1".into(), 2);
    shot.comments = Some(("p-1.1".into(), vec!["QUESTION: какая валюта?".into()]));
    shot
}

#[test]
fn specs_and_their_tasks_are_seen_with_reasons_and_the_numbers_only_in_the_card() {
    let shot = project();
    let mut ui = Ui::default();
    let screen = seen(&shot, &mut ui);
    let (list, card) = halves(&screen);
    assert!(list.contains("▾ Оплата") && list.contains("▸ Потом · ждут 1"), "{screen}");
    assert!(list.contains("▶ 1.1 Схема") && list.contains("ждёт «Схема»"), "{screen}");
    for hidden in ["P1", "hard", "$1.25", "opus"] {
        assert!(!list.contains(hidden), "{hidden} — только в карточке: {screen}");
    }
    assert!(card.contains("Готова: очередь её возьмёт · P1 · hard · рискованная"), "{screen}");
    assert!(card.contains("$1.25 по прайсу API · приёмочных проверок: 2"), "{screen}");
    assert!(card.contains("модель opus, усилие medium, без советника"), "{screen}");
    assert!(card.contains("блокирует   p-1.2"), "{screen}");
    assert!(card.contains("Критерии приёмки") && card.contains("1. total считается"), "{screen}");
    assert!(card.contains("Комментарии · 1") && card.contains("какая валюта"), "{screen}");
    assert_eq!(ui.looking(&shot).as_deref(), Some("p-1.1"), "его комментарии и читать");
    press(&mut ui, &shot, 'j');
    assert!(seen(&shot, &mut ui).contains("Ждёт p-1.1"), "причина словами");
    key(&mut ui, &shot, KeyCode::Left);
    assert!(seen(&shot, &mut ui).contains("Очередь берёт задачи внутри"), "карточка спеки");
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
    let mut ui = Ui::default();
    for c in "/экран".chars() {
        key(&mut ui, &shot, KeyCode::Char(c));
    }
    key(&mut ui, &shot, KeyCode::Enter);
    let (list, _) = halves(&seen(&shot, &mut ui));
    assert!(list.contains("1.2 Экран") && !list.contains("1.1 Схема") && !list.contains("Потом"), "{list}");
    key(&mut ui, &shot, KeyCode::Esc);
    assert!(ui.view.find.is_empty());
    key(&mut ui, &shot, KeyCode::Left);
    assert_eq!(press(&mut ui, &shot, 's'), None);
    assert!(ui.flash.as_deref().is_some_and(|f| f.contains("с вопросом")), "{:?}", ui.flash);
    assert_eq!(press(&mut ui, &shot, 's'), Some(Action::Run { epic: "p-1".into() }));
    for _ in 0..3 {
        assert_eq!(press(&mut ui, &shot, 'j'), None);
    }
    assert_eq!(press(&mut ui, &shot, 's'), None, "отложенный эпик не запускается");
    assert!(ui.flash.as_deref().is_some_and(|f| f.contains("отложена")), "{:?}", ui.flash);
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
    assert!(seen(&shot, &mut ui).contains("Оплата"), "обратно по спекам");
}

#[test]
fn the_status_line_names_what_the_queue_runs_with() {
    let mut shot = shot();
    let named = [("queue.parallel", Value::Int(3)), ("queue.ask", Value::Bool(true))];
    shot.how = Some(How::new(Layer::flags(named), vec![]));
    shot.queue.as_mut().unwrap().budget = Some(90_000_000);
    let text = seen(&shot, &mut Ui::default());
    assert!(text.contains("по 3 сразу, спрашивает, задача до $40, запуск до $90"), "{text}");
    shot.queue = None;
    assert!(!seen(&shot, &mut Ui::default()).contains("сразу"), "без очереди — нечего");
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
    let screen = seen_at(&shot, &mut ui, 140, 60);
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
    assert!(seen_at(&shot, &mut ui, 140, 60).contains("P пишу: этот проект"));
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
    let screen = seen_at(&shot, &mut ui, 140, 60);
    let at = |word: &str| screen.lines().position(|l| l.contains(word)).unwrap_or_else(|| panic!("{word}: {screen}"));
    assert!(at("○ fable") > at("Средняя задача") && at("○ fable") < at("Сложная задача"), "{screen}");
    assert!(screen.contains("● sonnet"), "отмечено нынешнее: {screen}");
    assert_eq!(key(&mut ui, &shot, KeyCode::Esc), None);
    assert!(!seen_at(&shot, &mut ui, 140, 60).contains("○ fable"));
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
    let screen = seen_at(&shot, &mut ui, 140, 60);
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
    // Все настройки и открытый список тем: на 60 строках образцы последних уже не видны.
    let mut terminal = Terminal::new(TestBackend::new(width, 70)).unwrap();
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
            let reversed = cells.iter().any(|c| c.modifier.contains(Modifier::REVERSED));
            let as_terminal = name == "terminal";
            assert_eq!((plain, themed, reversed), (as_terminal, !as_terminal, as_terminal), "{name}, {tab}");
            // Рамка: бледная у терминала, своим цветом у темы.
            let corner = cells.iter().find(|c| c.symbol() == "╭").unwrap();
            assert_eq!(corner.modifier.contains(Modifier::DIM), as_terminal, "{name}, {tab}");
            key(&mut ui, &shot, KeyCode::Tab);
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
        found(&buffer, "╭ b Задача b")
    };
    // Над списком — строка «Нужно от вас».
    assert_eq!(auto(&shot), (60, 1));
    shot.files = set_up(r#"{"ui":{"list_width":20}}"#);
    assert_eq!(auto(&shot), (40, 1));
    shot.files = set_up(r#"{"ui":{"card":"bottom","list_width":20}}"#);
    let (x, y) = auto(&shot);
    assert!(x == 0 && y > 5, "{x} {y}");
}

#[test]
fn the_hint_tells_where_the_session_opens() {
    let mut shot = shot();
    let mut ui = on("a");
    shot.tabs = true;
    assert!(seen(&shot, &mut ui).contains("o открыть сессию (назад — Ctrl+Z)"), "без настройки — поверх");
    shot.files = set_up(r#"{"ui":{"open":"tab"}}"#);
    assert!(shot.opens_tab() && seen(&shot, &mut ui).contains("o сессия вкладкой"));
    shot.tabs = false;
    assert!(!shot.opens_tab() && seen(&shot, &mut ui).contains("Ctrl+Z"), "терминал без вкладок — поверх");
}

#[test]
fn a_new_key_is_awaited_on_enter_and_reset_by_u() {
    let (mut shot, mut ui) = prefs(&[]);
    go_to(&mut ui, &shot, "keys.drop");
    let screen = seen_at(&shot, &mut ui, 140, 90);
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
        assert!(seen_at(&shot, &mut ui, 140, 90).contains("Нажмите новую клавишу"));
        assert_eq!(key(&mut ui, &shot, code), None, "{code:?}");
        assert!(ui.flash.as_deref().is_some_and(|f| f.contains(whose)), "{code:?}: {:?}", ui.flash);
        assert_eq!(ui.tab, Tab::Settings);
    }
    key(&mut ui, &shot, KeyCode::Enter);
    assert_eq!(key(&mut ui, &shot, KeyCode::Esc), None);
    assert!(!seen_at(&shot, &mut ui, 140, 90).contains("Нажмите новую клавишу"));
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
        r#"{"keys":{"drop":"d","pause":"x","answer":"e","search":"f","start":"n","closed":"s","ready":"m","groups":"w"}}"#,
    );
    let mut ui = on("b");
    let screen = seen(&shot, &mut ui);
    for hint in ["e ответить", "d убрать", "x пауза"] {
        assert!(screen.contains(hint), "{hint}: {screen}");
    }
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
    for hint in ["f поиск", "n начать очередь", "s закрытые", "m только готовые", "w по группам"]
    {
        assert!(screen.contains(hint), "{hint}: {screen}");
    }
    for old in ['/', '.', 'z', 'g', 'v'] {
        press(&mut ui, &shot, old);
        assert!(!ui.finding && !ui.view.closed && !ui.view.ready && !ui.view.groups, "{old}");
    }
    press(&mut ui, &shot, 's');
    assert!(ui.view.closed && ui.confirm.is_none(), "s теперь показывает закрытые");
    (ui.selected, ui.under) = (Some("c".into()), String::new());
    press(&mut ui, &shot, 'n');
    assert!(ui.flash.as_deref().is_some_and(|f| f.contains("n — да")), "{:?}", ui.flash);
    assert_eq!(press(&mut ui, &shot, 'т'), Some(Action::Run { epic: "c".into() }));
    press(&mut ui, &shot, 'f');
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
    let working = seen(&shot, &mut on("a"));
    assert!(working.contains("Работает") && !working.contains("олчит"), "{working}");
    assert!(working.contains("идёт 3 мин") && working.contains("писал в журнал 3 мин назад"), "{working}");

    shot.now = t(50);
    let (list, card) = halves(&seen(&shot, &mut on("a")));
    assert!(list.contains("молчит 30 мин") && !list.contains("агент работает"), "{list}");
    assert!(card.contains("Молчит 30 мин") && !card.contains("Работает"), "{card}");

    // Из получаса молчания компьютер спал 27 минут.
    shot.sleeps = vec![(t(21), t(48))];
    let woke = seen(&shot, &mut on("a"));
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
    ] {
        let (list, _) = halves(&seen(&delayed(why), &mut Ui::default()));
        assert!(list.contains(&said) && !list.contains("готова к началу"), "{said}\n{list}");
    }
}

#[test]
fn a_delay_is_named_where_the_queue_explains_itself_with_the_count() {
    let mut shot = delayed(week());
    shot.delays[0].tasks.push("c2".into());
    let text = seen_at(&shot, &mut Ui::default(), 80, 24);
    let news = text.lines().find(|l| l.contains("Ждут 2")).unwrap_or_else(|| panic!("{text}"));
    assert!(news.contains("предел недели 85%"), "{news}");
    assert!(news.contains("bdvr config set queue.week_limit <N>, bdvr resume"), "{news}");
    assert!(news.trim_end().ends_with('…'), "{news}");
    assert!(text.contains("Задачи проекта") && text.contains("Задача c"), "список на месте: {text}");

    let text = seen(&delayed(Reason::Disk { free: 1_000_000_000, need: 5_000_000_000 }), &mut Ui::default());
    assert!(text.contains("Ждёт 1: на диске свободно 1.0 ГБ"), "{text}");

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
        assert!(text.contains("готова к началу"), "{text}");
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
    let screen = seen(&shot, &mut ui);
    assert!(screen.contains("▣ ▶ c Задача c") && screen.contains("▣ ○ d Задача d"), "{screen}");
    assert!(screen.contains(" отмечено: 2 · "), "{screen}");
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
    let mut ui = on("p-1");
    press(&mut ui, &shot, ' ');
    assert!(marked(&ui).is_empty() && said(&ui).contains("p-1 — эпик"), "{}", said(&ui));
    assert_eq!(press(&mut ui, &shot, 't'), None);
    assert!(ui.naming.is_none() && said(&ui).contains("p-1 — эпик"), "{}", said(&ui));

    let mut shot = self::shot();
    shot.queue = None;
    let mut ui = Ui { selected: Some("g".into()), ..Ui::default() };
    ui.view.closed = true;
    ui.view.ready = false;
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
    let mut ui = on("p-1");
    press(&mut ui, &shot, 'b');
    assert_eq!(press(&mut ui, &shot, 'b'), Some(Action::Defer { issue: "p-1".into() }));
    let mut ui = on("p-2");
    press(&mut ui, &shot, 'b');
    assert!(ui.flash.as_deref().is_some_and(|f| f.contains("Вернуть p-2 из отложенных?")), "{:?}", ui.flash);
    assert_eq!(press(&mut ui, &shot, 'b'), Some(Action::Undefer { issue: "p-2".into() }));
    assert!(seen_at(&shot, &mut on("p-1.1"), 220, 40).contains("b отложить"));
    assert!(seen_at(&shot, &mut on("p-2"), 220, 40).contains("b вернуть из отложенных"));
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
        ui.view.closed = true;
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
    // Строка «Без спеки» — не задача.
    let mut ui = on("");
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
    assert_eq!(press(&mut on("p-1"), &shot, 'н'), Some(Action::Copy { issue: "p-1".into() }));
    assert!(seen_at(&shot, &mut on("p-1.1"), 220, 40).contains("y скопировать ID"));
    let bad = json!([{"id": "x\u{1b}]0;y\u{7}", "title": "Злая", "status": "open", "created_at": t(0)}]);
    shot.forest = Some(Forest::new(serde_json::from_value(bad).unwrap()));
    let mut ui = on("x\u{1b}]0;y\u{7}");
    assert_eq!(press(&mut ui, &shot, 'y'), None);
    let said = ui.flash.unwrap_or_default();
    assert!(said.contains("не копируется") && !said.chars().any(char::is_control), "{said:?}");
}
