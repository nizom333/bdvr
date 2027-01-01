//! Верх окна: заголовок, виды и путь. Окно не открывается на экране.
#![cfg(target_os = "macos")]
mod common;

use anyhow::Result;
use bdvr::board::{Board, Demand, Plan};
use bdvr::engine::Queue;
use bdvr::forest::Target;
use bdvr_native::state::{Call, Pane, Place, Room, State};
use common::{Desk, Screen};
use gpui::{AppContext, TestAppContext};
use jiff::Timestamp;

const ALL: &[Pane] = &[Pane::Scheme, Pane::Kanban, Pane::List];

fn main_screen() -> Result<Desk> {
    Desk::open(Screen::read("Main")?, false, (1428, 866))
}

fn pane(desk: &mut Desk) -> Result<Pane> {
    let state = desk.shared()?.state;
    Ok(desk.update(|cx| state.read(cx).pane()))
}

fn home(name: &str) -> Result<Place> {
    let home = std::env::temp_dir().join(format!("bdvr-native-top-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let project = home.join("shop");
    std::fs::create_dir_all(&project)?;
    Ok(Place { home, project })
}

#[gpui::test]
fn a_press_shows_at_once_and_a_refusal_brings_the_old_back(cx: &mut TestAppContext) {
    let place = home("press").expect("папка проекта");
    let board = Board::open(&place.home.join(".config/bdvr"), &place.project).expect("доска");
    let state = cx.new(|_| State::new(None, Some(place.clone()), None));
    board.save(&Queue::new(Target::Project, Timestamp::UNIX_EPOCH)).expect("очередь");
    let led = Board::hold(board.dir()).expect("очередь идёт");

    state.update(cx, |state, cx| {
        state.call(Call::Always, cx);
        assert_eq!(state.called(), Call::Always);
    });
    cx.run_until_parked();
    let told: Vec<Demand> = board.demands().expect("поручения").into_iter().map(|(_, d)| d).collect();
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(state.read_with(cx, |state, _| (state.called(), state.refused().is_none())), (Call::Always, true));

    // Очередь не идёт: ставить на паузу нечего.
    drop(led);
    state.update(cx, |state, cx| {
        state.pause(true, cx);
        assert!(state.paused());
    });
    cx.run_until_parked();
    state.read_with(cx, |state, _| {
        assert!(!state.paused());
        assert!(state.refused().is_some_and(|why| !why.is_empty()));
    });
    // Другой проект: нажатое и отказ прежнего остаются там.
    state.update(cx, |state, cx| {
        state.call(Call::Trouble, cx);
        state.moved(std::sync::mpsc::channel().0, place.clone());
        assert_eq!((state.called(), state.refused()), (Call::Important, None));
    });
    cx.run_until_parked();
    std::fs::remove_dir_all(&place.home).expect("уборка");
}

#[gpui::test]
fn the_chosen_view_is_remembered(cx: &mut TestAppContext) {
    let place = home("view").expect("папка проекта");
    let open = |cx: &mut TestAppContext| cx.new(|_| State::new(None, Some(place.clone()), None));
    open(cx).update(cx, |state, _| {
        state.draw(ALL);
        state.open(Pane::List);
    });
    open(cx).update(cx, |state, _| {
        // Пока вида нет, его не видно и открыть нельзя.
        state.draw(&[Pane::Scheme]);
        assert_eq!(state.pane(), Pane::Scheme);
        state.draw(ALL);
        assert_eq!(state.pane(), Pane::List);
    });
    std::fs::remove_dir_all(&place.home).expect("уборка");
}

#[test]
fn command_digits_switch_only_the_views_that_exist() -> Result<()> {
    let mut desk = main_screen()?;
    // Ненарисованный вид клавиша не открывает.
    let state = desk.shared()?.state;
    desk.update(|cx| state.update(cx, |state, _| state.draw(&[Pane::Scheme, Pane::Kanban])));
    desk.key("cmd-3")?;
    assert_eq!(pane(&mut desk)?, Pane::Scheme);
    desk.key("cmd-2")?;
    assert_eq!(pane(&mut desk)?, Pane::Kanban);

    desk.update(|cx| state.update(cx, |state, _| state.draw(ALL)));
    for (key, want) in [("2", Pane::Kanban), ("3", Pane::List), ("1", Pane::Scheme)] {
        desk.key(&format!("cmd-{key}"))?;
        assert_eq!(pane(&mut desk)?, want);
    }
    Ok(())
}

#[test]
fn back_and_forward_walk_the_picked_tasks() -> Result<()> {
    let mut desk = main_screen()?;
    let state = desk.shared()?.state;
    desk.update(|cx| {
        state.update(cx, |state, cx| {
            state.pick("shop-pay.4".into());
            cx.notify();
        })
    });
    desk.settle()?;

    desk.key("cmd-[")?;
    assert_eq!(desk.picked()?.as_deref(), Some("shop-pay.3"));
    desk.key("cmd-]")?;
    assert_eq!(desk.picked()?.as_deref(), Some("shop-pay.4"));
    // Те же кнопки в заголовке.
    desk.click(281., 26.)?;
    assert_eq!(desk.picked()?.as_deref(), Some("shop-pay.3"));
    desk.click(309., 26.)?;
    assert_eq!(desk.picked()?.as_deref(), Some("shop-pay.4"));
    Ok(())
}

#[test]
fn back_returns_to_the_landing_of_an_epic() -> Result<()> {
    let mut desk = Desk::open(Screen::read("Land")?, false, (1440, 900))?;
    let state = desk.shared()?.state;
    // Сначала эпик, потом его задача — посмотреть перед влитием.
    for id in ["shop-pay", "shop-pay.2"] {
        desk.update(|cx| state.update(cx, |state, _| state.pick(id.into())));
        desk.settle()?;
    }

    desk.key("cmd-[")?;
    assert_eq!(desk.picked()?.as_deref(), Some("shop-pay"));
    desk.key("cmd-]")?;
    assert_eq!(desk.picked()?.as_deref(), Some("shop-pay.2"));
    Ok(())
}

#[test]
fn the_header_button_hides_the_inspector() -> Result<()> {
    let mut desk = main_screen()?;
    let state = desk.shared()?.state;
    desk.click(1067., 26.)?;
    assert!(desk.update(|cx| state.read(cx).inspector_hidden()));
    // Без инспектора середина шире, и кнопка уезжает к краю окна.
    desk.click(1403., 26.)?;
    assert!(!desk.update(|cx| state.read(cx).inspector_hidden()));
    Ok(())
}

#[test]
fn every_step_of_the_path_says_what_it_is() -> Result<()> {
    let mut desk = main_screen()?;
    let mut tip = |x: f32| -> Result<Vec<String>> {
        desk.point_at(x, 123.)?;
        desk.wait(1000)?;
        Ok(desk.tip()?.unwrap_or_default())
    };
    assert_eq!(tip(306.)?, ["Код", "ждёт вас"]);
    assert_eq!(tip(388.)?, ["Проверка", "впереди"]);
    assert_eq!(tip(552.)?, ["Слияние", "впереди", "остановка перед шагом"]);
    assert_eq!(tip(1025.)?.first().map(String::as_str), Some("У покупателей"));
    Ok(())
}

#[test]
fn the_planned_start_stands_under_the_title_and_opens_it() -> Result<()> {
    let mut desk = main_screen()?;
    let mut view = Screen::read("Main")?.view;
    let target = Target::Group("speed".into());
    let at = Some(Timestamp::from_second(4_000_000_000)?);
    view.begins = Some(Plan { target: target.clone(), at, parallel: 1, accept: false, always: false, alone: false });
    desk.show(view)?;
    let state = desk.shared()?.state;
    desk.click(BEGINS.0, BEGINS.1)?;
    let now = desk.update(|cx| (state.read(cx).room(), state.read(cx).starting().target().cloned()));
    assert_eq!(now, (Room::Start, Some(target)));
    Ok(())
}

/// Подпись под названием очереди.
const BEGINS: (f32, f32) = (370., 37.);

#[test]
fn a_long_first_read_says_what_it_waits_for() -> Result<()> {
    let mut desk = main_screen()?;
    let read = Screen::read("Main")?.view;
    let mut unread = read.clone();
    (unread.reading, unread.queue, unread.land) = (true, Vec::new(), None);
    desk.show(unread)?;
    // Быстрое чтение объяснять незачем.
    desk.wait(300)?;
    assert!(desk.spot("access")?.is_none());
    desk.wait(300)?;
    assert!(desk.spot("access")?.is_some());
    desk.show(read)?;
    assert!(desk.spot("access")?.is_none());
    Ok(())
}
