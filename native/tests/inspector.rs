//! Инспектор: ответ агенту, «Влить», отказ словами, ширина и ⌥⌘I.

mod common;
mod stand;

use bdvr::board::Demand;
use bdvr::engine::{Parked, Queue, Why, Words};
use bdvr::finish::Flaw;
use bdvr::forest::Target;
use bdvr::store::{Id, New, Store};
use bdvr::view::{AskKind, Card, View};
use bdvr_native::inspector::WIDTH;
use common::{Desk, Screen};
use gpui::MouseButton;
use image::RgbaImage;
use jiff::Timestamp;
use stand::{EXTENT, Stand, commit, git, held, landing, pick, read_one};

fn main_screen() -> Screen {
    Screen::read("Main").expect("экран")
}

fn answer(issue: &str, text: &str) -> Demand {
    Demand::Answer { issue: issue.into(), text: text.into() }
}

fn option(screen: &Screen, at: usize) -> String {
    screen.cards["shop-pay.3"].ask.as_ref().expect("вопрос").options[at].clone()
}

/// Снимок одной правой колонки.
fn column(desk: &mut Desk) -> RgbaImage {
    let whole = desk.picture().expect("снимок");
    image::imageops::crop_imm(&whole, EXTENT.0 - 336, 0, 336, EXTENT.1).to_image()
}

#[test]
fn a_digit_answers_the_agent_and_the_same_question_is_not_answered_twice() {
    let stand = Stand::new("digit");
    stand.ask("shop-pay.3");
    let screen = main_screen();
    let second = option(&screen, 1);
    let mut desk = stand.open(screen);

    desk.key("2").expect("цифра");
    assert_eq!(stand.told(), [answer("shop-pay.3", &second)]);

    let sent = column(&mut desk);
    desk.key("1").expect("цифра");
    assert_eq!(stand.told(), [answer("shop-pay.3", &second)]);
    assert_eq!(column(&mut desk), sent, "окно не шлёт второй раз: отказу взяться неоткуда");
}

#[test]
fn a_click_on_an_option_answers_with_it() {
    let stand = Stand::new("click");
    stand.ask("shop-pay.3");
    let screen = main_screen();
    let first = option(&screen, 0);
    let mut desk = stand.open(screen);

    desk.click(1254., 255.).expect("щелчок");

    assert_eq!(stand.told(), [answer("shop-pay.3", &first)]);
}

#[test]
fn own_words_go_on_enter_and_a_digit_typed_there_chooses_nothing() {
    let stand = Stand::new("words");
    stand.ask("shop-pay.3");
    let mut desk = stand.open(main_screen());

    desk.click(1190., 394.).expect("поле");
    desk.type_text("через 2 дня").expect("набор");
    assert_eq!(stand.told(), []);

    desk.key("enter").expect("ввод");
    assert_eq!(stand.told(), [answer("shop-pay.3", "через 2 дня")]);
}

#[test]
fn a_refusal_is_said_under_its_own_task_only() {
    let stand = Stand::new("refusal");
    // Очередь есть, но этой задачи в ней нет.
    stand.ask("другая");
    let mut desk = stand.open(main_screen());
    let before = column(&mut desk);
    let mut clean = stand.open(main_screen());
    pick(&mut clean, "shop-pay.4");
    let other = column(&mut clean);

    desk.key("1").expect("цифра");
    assert_eq!(stand.told(), []);
    assert_ne!(column(&mut desk), before, "отказ словами на карточке");

    pick(&mut desk, "shop-pay.4");
    assert_eq!(column(&mut desk), other, "под другой задачей отказа нет");
    // Ни справа, ни в панели слева, ни в шапке.
    assert_eq!(desk.picture().expect("снимок"), clean.picture().expect("снимок"));

    stand.ask("shop-pay.3");
    pick(&mut desk, "shop-pay.3");
    desk.key("1").expect("после отказа ответ уходит снова");
    assert_eq!(stand.told().len(), 1);
}

#[test]
fn alt_cmd_i_and_the_buttons_hide_the_inspector_and_it_is_remembered() {
    let stand = Stand::new("hide");
    let mut desk = stand.open(main_screen());
    let shown = column(&mut desk);

    desk.key("alt-cmd-i").expect("клавиши");
    assert!(stand.panel().hidden());
    assert_ne!(column(&mut desk), shown);
    assert_eq!(column(&mut stand.open(main_screen())), column(&mut desk), "новое окно помнит");

    desk.key("1").expect("цифра");
    assert_eq!(stand.told(), [], "спрятанный инспектор не отвечает");

    desk.click(1403., 26.).expect("кнопка инспектора в заголовке");
    assert!(!stand.panel().hidden());

    desk.wait(1000).expect("выезд");
    desk.click(1394., 27.).expect("кнопка «Спрятать инспектор»");
    assert!(stand.panel().hidden());
}

#[test]
fn the_left_edge_changes_the_width_and_a_double_click_returns_it() {
    let stand = Stand::new("edge");
    let mut desk = stand.open(main_screen());

    desk.drag(MouseButton::Left, (1094., 500.), (-100., 0.)).expect("край");
    // Край панели на 1092, её правый край на 1420: ширина — от курсора до него, плюс поле.
    assert_eq!(stand.panel().room(1428., 0.), 1420. - 994. + 8.);

    desk.double_click(996., 500.).expect("двойной щелчок");
    assert_eq!(stand.panel().room(1428., 0.), WIDTH + 8.);
}

#[test]
fn the_mode_is_changed_from_its_list() {
    let stand = Stand::new("mode");
    let store = own_tasks(&stand);
    let mut desk = stand.open(main_screen());

    desk.click(1362., 523.).expect("список режимов");
    desk.wait(1000).expect("меню");
    desk.click(1311., 578.).expect("«Сама»");

    assert_eq!(labels(&store), ["mode:auto"]);
}

/// Свои задачи проекта, среди них `shop-pay.3`.
fn own_tasks(stand: &Stand) -> Store {
    let settings = stand.home.join(".config/bdvr");
    std::fs::write(settings.join("config.json"), r#"{"tasks":{"store":"own"}}"#).expect("настройки");
    git(&stand.project, &["init", "-q"]);
    let store = Store::create(&settings, &stand.project, "shop", "t").expect("хранилище");
    let add = |id| store.add(&New { id, title: "Задача", ..New::default() }).expect("задача");
    add(Id::Named("pay"));
    let added: Vec<String> = (1..=3).map(|_| add(Id::In("shop-pay"))).collect();
    assert_eq!(added.last().map(String::as_str), Some("shop-pay.3"));
    store
}

fn labels(store: &Store) -> Vec<String> {
    let all = store.list().expect("задачи");
    all.into_iter().find(|i| i.id == "shop-pay.3").expect("задача").labels
}

#[test]
fn land_waits_until_the_risky_place_is_read() {
    let stand = Stand::new("land");
    // Очередь ведут: замок занят.
    let _lead = stand.board.lock().expect("замок");
    let mut desk = stand.open(held(&stand));
    pick(&mut desk, "a");

    desk.point_at(1320., 358.).expect("указатель");
    let closed = column(&mut desk);
    desk.click(1320., 358.).expect("«Влить»");
    assert_eq!(stand.told(), [], "непрочитанное не вливают");
    assert_eq!(column(&mut desk), closed, "кнопка выключена: поручение не уходило");

    read_one(&mut desk);
    // Всё прочитано: та же кнопка включилась.
    desk.click(1320., 358.).expect("«Влить»");
    desk.click(1320., 358.).expect("второй раз");

    assert_eq!(stand.told(), [Demand::Retry { issue: "a".into() }]);
}

/// Та же задача встала перед слиянием ещё раз: агент добавил рискованный файл.
fn stands_again(stand: &Stand, mut card: Card, view: View, desk: &mut Desk) {
    git(&stand.project, &["switch", "-q", "a"]);
    commit(&stand.project, "app/auth/token.rs", "deny()\n");
    git(&stand.project, &["switch", "-q", "develop"]);
    let since = Timestamp::from_second(3600).expect("время");
    let mut queue = stand.board.queue().expect("доска").expect("очередь");
    queue.parked[0].since = since;
    let mark = bdvr_desk::diff::review(&stand.home, &stand.project, "a").expect("разница").tip;
    queue.parked[0].why = Why::Check { flaw: Flaw::Held { mark, before: bdvr::kinds::Before::Merge }, repeated: false };
    stand.board.save(&queue).expect("очередь");
    card.ask.as_mut().expect("вопрос").since = Some(since);
    desk.know(card).expect("карточка");
    desk.show(view).expect("снимок");
}

#[test]
fn a_task_that_stands_again_shows_its_new_places_and_lands() {
    let stand = Stand::new("stands-again");
    let _lead = stand.board.lock().expect("замок");
    let screen = held(&stand);
    let (card, view) = (screen.cards["a"].clone(), screen.view.clone());
    let mut desk = stand.open(screen);
    pick(&mut desk, "a");
    read_one(&mut desk);

    stands_again(&stand, card, view, &mut desk);

    read_one(&mut desk);
    desk.click(1320., 408.).expect("«Влить»");
    assert_eq!(stand.told(), [Demand::Retry { issue: "a".into() }]);
}

#[test]
fn a_refused_merge_reads_the_branch_again() {
    let stand = Stand::new("moved");
    let _lead = stand.board.lock().expect("замок");
    let mut desk = stand.open(held(&stand));
    pick(&mut desk, "a");
    read_one(&mut desk);

    // Коммит без новой остановки: номер и час ожидания прежние.
    git(&stand.project, &["switch", "-q", "a"]);
    commit(&stand.project, "app/auth/token.rs", "deny()\n");
    git(&stand.project, &["switch", "-q", "develop"]);
    desk.click(1320., 358.).expect("«Влить»: отказ");
    assert_eq!(stand.told(), []);

    // В карточке теперь и новое место, под ней — слова отказа.
    read_one(&mut desk);
    desk.click(1320., 408.).expect("«Влить»");
    assert_eq!(stand.told(), [Demand::Retry { issue: "a".into() }]);
}

#[test]
fn a_branch_that_did_not_read_once_is_read_again() {
    let stand = Stand::new("unread");
    let _lead = stand.board.lock().expect("замок");
    let screen = held(&stand);
    let view = screen.view.clone();
    // git на время не отвечает. Задача выбрана сразу: окно читает ветку, открываясь.
    let (repo, hidden) = (stand.project.join(".git"), stand.project.join("hidden"));
    std::fs::rename(&repo, &hidden).expect("репозиторий");
    let mut desk = stand.open(screen);
    std::fs::rename(&hidden, &repo).expect("репозиторий");

    desk.show(view).expect("новый снимок");

    read_one(&mut desk);
    desk.click(1320., 358.).expect("«Влить»");
    assert_eq!(stand.told(), [Demand::Retry { issue: "a".into() }]);
}

#[test]
fn the_merge_of_an_epic_is_read_and_approved_in_the_inspector() {
    let stand = Stand::new("epic");
    let _lead = stand.board.lock().expect("замок");
    let mut desk = stand.open(landing(&stand));
    pick(&mut desk, "shop-pay");

    desk.click(1320., 292.).expect("«Влить в develop»");
    assert_eq!(stand.told(), [], "непрочитанное не вливают");

    read_one(&mut desk);
    desk.click(1320., 292.).expect("«Влить в develop»");
    desk.click(1320., 292.).expect("второй раз");

    assert!(matches!(stand.told()[..], [Demand::Resume { .. }]), "{:?}", stand.told());
}

#[test]
fn let_it_decide_is_an_answer_too() {
    let stand = Stand::new("decide");
    stand.ask("shop-pay.3");
    let mut desk = stand.open(main_screen());

    desk.click(1150., 443.).expect("«Пусть решит сама»");

    let text = "Реши сама, как считаешь лучше, и запиши решение в комментарии задачи.";
    assert_eq!(stand.told(), [answer("shop-pay.3", text)]);
}

#[test]
fn check_again_returns_the_failed_task_once() {
    let stand = Stand::new("again");
    let since = Timestamp::UNIX_EPOCH;
    let mut queue = Queue::new(Target::Project, since);
    queue.parked.push(Parked { issue: "shop-pay.4".into(), session: None, since, why: Why::Ended, words: Words::GoOn });
    stand.board.save(&queue).expect("очередь");
    let mut screen = Screen::read("Stopped").expect("экран");
    screen.cards.get_mut("shop-pay.4").and_then(|c| c.ask.as_mut()).expect("вопрос").since = Some(since);
    let mut desk = stand.open(screen);
    pick(&mut desk, "shop-pay.4");

    desk.click(1256., 437.).expect("«Проверить ещё раз»");
    desk.click(1256., 437.).expect("второй раз");

    assert_eq!(stand.told(), [Demand::Retry { issue: "shop-pay.4".into() }]);
}

#[test]
fn a_task_whose_session_just_ended_is_started_again_by_its_button() {
    let stand = Stand::new("restart");
    let since = Timestamp::UNIX_EPOCH;
    let mut queue = Queue::new(Target::Project, since);
    queue.parked.push(Parked { issue: "shop-pay.4".into(), session: None, since, why: Why::Ended, words: Words::GoOn });
    stand.board.save(&queue).expect("очередь");
    let mut screen = Screen::read("Stopped").expect("экран");
    let ask = screen.cards.get_mut("shop-pay.4").and_then(|c| c.ask.as_mut()).expect("вопрос");
    (ask.kind, ask.since) = (AskKind::Other, Some(since));
    let mut desk = stand.open(screen);
    pick(&mut desk, "shop-pay.4");

    desk.click(1256., 306.).expect("«Начать заново»");

    assert_eq!(stand.told(), [Demand::Retry { issue: "shop-pay.4".into() }]);
}

#[test]
fn a_queue_nobody_leads_names_the_command_to_go_on() {
    let stand = Stand::new("resume");
    let mut screen = main_screen();
    screen.view.resume = Some("bdvr resume".into());
    screen.view.running = false;
    let mut desk = stand.open(screen);

    desk.click(1395., 493.).expect("значок копирования у команды");

    let copied = desk.update(|cx| cx.read_from_clipboard()).and_then(|i| i.text());
    assert_eq!(copied.as_deref(), Some("bdvr resume"));
}

#[test]
fn a_model_of_a_task_not_started_is_chosen_from_its_list() {
    let stand = Stand::new("model");
    let store = own_tasks(&stand);
    let mut screen = main_screen();
    let card = screen.cards.get_mut("shop-pay.3").expect("карточка");
    card.ask = None;
    card.started = false;
    let mut desk = stand.open(screen);

    desk.click(1363., 400.).expect("список усилий");
    desk.wait(1000).expect("меню");
    desk.click(1308., 478.).expect("«high»");

    assert_eq!(labels(&store), ["effort:high"], "модель не выбирали — она не закреплена");
}

#[test]
fn a_full_model_name_in_the_settings_does_not_stop_the_effort_from_being_chosen() {
    let stand = Stand::new("full-name");
    let store = own_tasks(&stand);
    let mut screen = main_screen();
    let card = screen.cards.get_mut("shop-pay.3").expect("карточка");
    card.ask = None;
    card.started = false;
    card.planned.model = Some("claude-sonnet-5-6".into());
    let mut desk = stand.open(screen);

    desk.click(1363., 400.).expect("список усилий");
    desk.wait(1000).expect("меню");
    desk.click(1308., 478.).expect("«high»");

    assert_eq!(labels(&store), ["effort:high"]);
}

#[test]
fn the_terminal_script_removes_itself_and_stays_open() {
    let script = bdvr_native::inspector::script("cd /p && claude --resume ab12");

    assert_eq!(script, "#!/bin/sh\nrm -f \"$0\"\ncd /p && claude --resume ab12\nexec \"${SHELL:-/bin/sh}\"\n");
}
