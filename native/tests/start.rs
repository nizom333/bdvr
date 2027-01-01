//! Экран «Начать»: как открывается, что говорит и что поручает.
mod common;

use std::process::Command;
use std::sync::{Arc, mpsc};

use anyhow::Result;
use bdvr::board::{Board, Plan};
use bdvr::forest::Target;
use bdvr::store::{New, Store};
use bdvr::tasks::Door;
use bdvr_native::app::Live;
use bdvr_native::start::Start;
use bdvr_native::state::{Place, Room};
use common::{Desk, Screen};
use gpui::Entity;

const SIZE: (u32, u32) = (1428, 866);
// Места на образце «Start».
const NEXT_ROW: (f32, f32) = (120., 509.);
const NIGHT: (f32, f32) = (509., 69.);
const CLOCK: (f32, f32) = (723., 69.);
const ONE: (f32, f32) = (770., 69.);
const MAIN: (f32, f32) = (985., 69.);
const TROUBLE: (f32, f32) = (418., 127.);
const SHOW: (f32, f32) = (872., 204.);
const TAKE: (f32, f32) = (993., 204.);
/// Поле своего времени под выбором срока.
const OWN_FIELD: (f32, f32) = (500., 105.);
/// Та же кнопка, когда под словами уже встал список.
const TAKE_SHOWN: (f32, f32) = (993., 213.);
const FIRST_ROW: (f32, f32) = (341., 296.);
/// «Поставить эпик» на пустой очереди.
const PUT: (f32, f32) = (920., 502.);

fn epic() -> Target {
    Target::Epic("shop-search".into())
}

fn open(desk: &mut Desk) -> Result<()> {
    desk.click(NEXT_ROW.0, NEXT_ROW.1)
}

fn started() -> Result<Desk> {
    let mut desk = Desk::open(Screen::read("Start")?, false, SIZE)?;
    open(&mut desk)?;
    Ok(desk)
}

fn click(desk: &mut Desk, at: (f32, f32)) -> Result<()> {
    desk.click(at.0, at.1)
}

fn where_now(desk: &mut Desk) -> Result<(Room, Option<Target>)> {
    let state = desk.shared()?.state;
    Ok(desk.update(|cx| {
        let state = state.read(cx);
        (state.room(), state.starting().target().cloned())
    }))
}

fn read<R>(desk: &mut Desk, read: impl FnOnce(&Start, &gpui::App) -> R) -> Result<R> {
    let window = desk.window();
    let start: Entity<Start> = desk.update(|cx| window.update(cx, |root, _, _| root.start().clone()))?;
    Ok(desk.update(|cx| read(start.read(cx), cx)))
}

fn button(desk: &mut Desk) -> Result<String> {
    read(desk, |start, cx| start.button(cx))
}

/// Конец прогноза и сколько раз позовут на каждой карточке и которая выбрана.
fn cards(desk: &mut Desk) -> Result<(Vec<String>, Option<usize>)> {
    read(desk, |start, cx| {
        let cards = start.cards(cx);
        let said = cards.iter().map(|c| format!("{}, {}", c.end, c.calls)).collect();
        (said, cards.iter().position(|c| c.chosen))
    })
}

#[test]
fn a_click_on_the_next_row_opens_its_start() -> Result<()> {
    let mut desk = Desk::open(Screen::read("Start")?, false, SIZE)?;
    assert_eq!(where_now(&mut desk)?.0, Room::Queue);
    open(&mut desk)?;
    assert_eq!(where_now(&mut desk)?, (Room::Start, Some(epic())));
    // Задача, которую очередь пропустит, выбрана сразу.
    assert_eq!(desk.picked()?.as_deref(), Some("shop-find.4"));
    let heading = read(&mut desk, |start, cx| start.heading(cx))?;
    assert_eq!(heading, ("Поиск по каталогу".into(), "6 задач, ещё не начат".into()));
    Ok(())
}

#[test]
fn history_returns_to_the_queue_and_back_to_the_start() -> Result<()> {
    let mut desk = started()?;
    desk.key("cmd-[")?;
    assert_eq!(where_now(&mut desk)?.0, Room::Queue);
    // В очереди выбрана её задача, а не задача начинаемого эпика.
    assert!(!desk.picked()?.is_some_and(|id| id.starts_with("shop-find")));
    desk.key("cmd-]")?;
    assert_eq!(where_now(&mut desk)?, (Room::Start, Some(epic())));
    Ok(())
}

#[test]
fn a_choice_changes_the_button_and_the_cards() -> Result<()> {
    let mut desk = started()?;
    // Идёт другая очередь: эта встанет следом.
    assert_eq!(button(&mut desk)?, "Поставить следующим");
    let said = ["18:46, не позовёт", "19:06, позовёт 2 раза", "19:06, позовёт 2 раза"];
    assert_eq!(cards(&mut desk)?, (said.map(String::from).to_vec(), Some(1)));
    click(&mut desk, TROUBLE)?;
    assert_eq!(cards(&mut desk)?.1, Some(0));
    click(&mut desk, NIGHT)?;
    assert_eq!(button(&mut desk)?, "Поставить на ночь");
    click(&mut desk, ONE)?;
    let state = desk.shared()?.state;
    assert_eq!(desk.update(|cx| state.read(cx).starting().parallel()), 1);
    Ok(())
}

#[test]
fn the_old_forecast_stays_while_a_new_one_is_counted() -> Result<()> {
    let mut desk = started()?;
    let before = cards(&mut desk)?;
    let state = desk.shared()?.state;
    // Выбрано, а расчёт ещё не пришёл: кадра между ними нет.
    let during = desk.update(|cx| {
        state.update(cx, |state, _| {
            state.choose_at(Some(state.now()));
            let starting = state.starting();
            (starting.start().is_some(), starting.view().is_some())
        })
    });
    assert_eq!(during, (true, true));
    assert_eq!(cards(&mut desk)?, before);
    Ok(())
}

#[test]
fn own_time_is_typed_and_nonsense_is_not_taken() -> Result<()> {
    let mut desk = started()?;
    click(&mut desk, CLOCK)?;
    desk.type_text("25:99")?;
    desk.key("enter")?;
    assert_eq!(button(&mut desk)?, "Поставить следующим");
    for _ in 0..5 {
        desk.key("backspace")?;
    }
    desk.type_text("22:15")?;
    desk.key("enter")?;
    assert_eq!(button(&mut desk)?, "Начать в 22:15");
    Ok(())
}

/// Набранный срок совпал с готовым: поле своего времени прячется вместе с курсором.
#[test]
fn keys_work_after_the_field_of_own_time_is_gone_with_the_cursor() -> Result<()> {
    let mut desk = started()?;
    click(&mut desk, CLOCK)?;
    desk.type_text("21:30")?;
    desk.key("enter")?;
    click(&mut desk, CLOCK)?;
    click(&mut desk, OWN_FIELD)?;
    desk.key("cmd-a")?;
    desk.type_text("23:00")?;
    desk.key("enter")?;
    assert_eq!(button(&mut desk)?, "Поставить на ночь");
    desk.key("cmd-[")?;
    assert_eq!(where_now(&mut desk)?.0, Room::Queue);
    Ok(())
}

#[test]
fn the_skipped_task_is_shown_and_offered_criteria() -> Result<()> {
    let mut desk = started()?;
    let banner = |desk: &mut Desk| read(desk, |start, cx| start.banner(cx));
    let said = "У «Подсказки при вводе» нет критериев.".to_string();
    assert_eq!(banner(&mut desk)?, Some((said.clone(), Vec::new())));
    click(&mut desk, FIRST_ROW)?;
    assert_eq!(desk.picked()?.as_deref(), Some("shop-find.1"));
    click(&mut desk, SHOW)?;
    assert_eq!(desk.picked()?.as_deref(), Some("shop-find.4"));
    click(&mut desk, TAKE)?;
    let offered = vec!["Подсказки после второй буквы, не больше 8".to_string()];
    assert_eq!(banner(&mut desk)?, Some((said, offered)));
    Ok(())
}

/// Проект со своими задачами и доской: настоящие `bd` и очередь тест не зовёт.
fn project(name: &str) -> Result<(std::path::PathBuf, Live)> {
    let home = std::env::temp_dir().join(format!("bdvr-start-{name}-{}", std::process::id()));
    let project = home.join("shop");
    std::fs::create_dir_all(&project)?;
    std::fs::create_dir_all(home.join(".config/bdvr"))?;
    std::fs::write(home.join(".config/bdvr/config.json"), r#"{"tasks": {"store": "own"}}"#)?;
    anyhow::ensure!(Command::new("git").args(["init", "-q"]).current_dir(&project).status()?.success());
    Store::create(&home.join(".config/bdvr"), &project, "shop", "t")?;
    Board::open(&home.join(".config/bdvr"), &project)?;
    let (wake, _) = mpsc::channel();
    let place = Place { home: home.clone(), project };
    Ok((home, Live { wake, alive: Arc::new(()), place, source: None }))
}

#[test]
fn the_offered_criteria_are_written_on_the_second_click() -> Result<()> {
    let (home, live) = project("criteria")?;
    let door = Door::of(&home, &live.place.project)?;
    let id = door.create(&New { title: "Подсказки при вводе", ..New::default() })?;
    // Задача макета становится настоящей задачей этого проекта.
    let mut screen = Screen::read("Start")?;
    let ahead = screen.ahead.take().expect("ahead макета").to_string().replace("shop-find.4", &id);
    screen.ahead = Some(serde_json::from_str(&ahead)?);
    let mut desk = Desk::open_with(screen, false, SIZE, Some(live), None)?;
    open(&mut desk)?;
    let written = || -> Result<String> {
        let task = door.list()?.into_iter().find(|i| i.id == id).expect("задача");
        Ok(task.acceptance_criteria)
    };
    click(&mut desk, TAKE)?;
    // Сначала только показаны: пишется то, что человек видел.
    assert_eq!(written()?, "");
    click(&mut desk, TAKE_SHOWN)?;
    assert_eq!(written()?, "- [ ] Подсказки после второй буквы, не больше 8");
    std::fs::remove_dir_all(&home)?;
    Ok(())
}

#[test]
fn the_main_button_sets_the_start_and_the_same_place_cancels_it() -> Result<()> {
    let (home, live) = project("plan")?;
    let board = Board::open(&home.join(".config/bdvr"), &live.place.project)?;
    let mut desk = Desk::open_with(Screen::read("Start")?, false, SIZE, Some(live), None)?;
    open(&mut desk)?;
    click(&mut desk, NIGHT)?;
    click(&mut desk, MAIN)?;
    let plan = board.plan()?.expect("назначенный запуск");
    assert_eq!((plan.target, plan.parallel, plan.accept, plan.always), (epic(), 2, false, false));
    assert_eq!(plan.at, Some("2026-12-24T23:00:00+05:00".parse()?));
    std::fs::remove_dir_all(&home)?;
    Ok(())
}

#[test]
fn a_set_start_is_cancelled_by_the_same_button() -> Result<()> {
    let (home, live) = project("cancel")?;
    let board = Board::open(&home.join(".config/bdvr"), &live.place.project)?;
    let plan = Plan { target: epic(), at: None, parallel: 2, accept: false, always: false, alone: false };
    board.set_plan(Some(&plan))?;
    let mut screen = Screen::read("Start")?;
    screen.ahead.as_mut().expect("ahead макета")["plan"] = serde_json::to_value(&plan)?;
    let mut desk = Desk::open_with(screen, false, SIZE, Some(live), None)?;
    open(&mut desk)?;
    assert_eq!(button(&mut desk)?, "Отменить запуск");
    click(&mut desk, MAIN)?;
    assert_eq!(board.plan()?, None);
    std::fs::remove_dir_all(&home)?;
    Ok(())
}

#[test]
fn a_refusal_is_said_in_words() -> Result<()> {
    let (home, live) = project("refused")?;
    // Проект сам требует звать человека: «только в беде» тут нельзя.
    std::fs::create_dir_all(live.place.project.join(".bdvr"))?;
    let keep = r#"{"queue": {"accept_changes": false}}"#;
    std::fs::write(live.place.project.join(".bdvr/config.json"), keep)?;
    let board = Board::open(&home.join(".config/bdvr"), &live.place.project)?;
    let mut desk = Desk::open_with(Screen::read("Start")?, false, SIZE, Some(live), None)?;
    open(&mut desk)?;
    click(&mut desk, TROUBLE)?;
    click(&mut desk, MAIN)?;
    let state = desk.shared()?.state;
    let refused = desk.update(|cx| state.read(cx).starting().refused().map(str::to_owned));
    assert!(refused.is_some_and(|said| !said.is_empty()));
    assert_eq!(board.plan()?.map(|p| p.target), None);
    std::fs::remove_dir_all(&home)?;
    Ok(())
}

#[test]
fn an_empty_queue_puts_the_nearest_epic_from_its_middle() -> Result<()> {
    let mut desk = Desk::open(Screen::read("Empty")?, false, SIZE)?;
    click(&mut desk, PUT)?;
    assert_eq!(where_now(&mut desk)?, (Room::Start, Some(epic())));
    Ok(())
}

/// Ответ на «Начать» по прежней цели не пишется под новой и не снимает её ожидание.
#[test]
fn a_late_refusal_is_not_said_under_another_target() -> Result<()> {
    let (home, live) = project("late")?;
    std::fs::create_dir_all(live.place.project.join(".bdvr"))?;
    let keep = r#"{"queue": {"accept_changes": false}}"#;
    std::fs::write(live.place.project.join(".bdvr/config.json"), keep)?;
    let mut desk = Desk::open_with(Screen::read("Start")?, false, SIZE, Some(live), None)?;
    open(&mut desk)?;
    click(&mut desk, TROUBLE)?;
    let state = desk.shared()?.state;
    desk.update(|cx| {
        state.update(cx, |state, cx| {
            state.begin(cx);
            state.start_of(Target::Group("tidy".into()));
            cx.notify();
        })
    });
    desk.settle()?;
    let said = desk.update(|cx| state.read(cx).starting().refused().map(str::to_owned));
    assert_eq!(said, None);
    std::fs::remove_dir_all(&home)?;
    Ok(())
}

/// Место «Ночью решать самой» на образце «Night».
const ALONE: (f32, f32) = (996., 215.);

#[test]
fn deciding_alone_at_night_is_said_and_goes_into_the_start() -> Result<()> {
    let (home, live) = project("alone")?;
    let board = Board::open(&home.join(".config/bdvr"), &live.place.project)?;
    let mut desk = Desk::open_with(Screen::read("Night")?, false, SIZE, Some(live), None)?;
    open(&mut desk)?;
    let said = |desk: &mut Desk| read(desk, |start, cx| start.night_banner(cx));
    let waits = "Одна остановка придётся на ночь, задача подождёт до 08:00";
    assert_eq!(said(&mut desk)?, Some((waits.into(), Some("Ночью решать самой"))));
    click(&mut desk, ALONE)?;
    assert_eq!(said(&mut desk)?, Some(("Ночью решит сама".into(), Some("Вернуть остановки"))));
    click(&mut desk, MAIN)?;
    assert!(board.plan()?.is_some_and(|plan| plan.alone));
    std::fs::remove_dir_all(&home)?;
    Ok(())
}
