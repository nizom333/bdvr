//! Экраны посередине окна и окно без очереди.
mod common;

use anyhow::Result;
use bdvr_native::state::{Pane, Place, Room, State};
use common::{Desk, Screen};

const SIZE: (u32, u32) = (1440, 900);
/// Инспектор по умолчанию с полем.
const INSPECTOR: f32 = 336.;
const ALL: &[Room] = &[Room::Queue, Room::Tasks, Room::Create, Room::Start, Room::Session];
/// Кнопки посреди пустого окна.
const NEW: (f32, f32) = (771., 505.);
const EPIC: (f32, f32) = (928., 505.);

fn open(name: &str) -> Result<Desk> {
    Desk::open(Screen::read(name)?, false, SIZE)
}

fn read<R>(desk: &mut Desk, read: impl FnOnce(&State) -> R) -> Result<R> {
    let state = desk.shared()?.state;
    Ok(desk.update(|cx| read(state.read(cx))))
}

fn change(desk: &mut Desk, change: impl FnOnce(&mut State)) -> Result<()> {
    let state = desk.shared()?.state;
    desk.update(|cx| {
        state.update(cx, |state, cx| {
            change(state);
            cx.notify();
        })
    });
    desk.settle()
}

fn at(desk: &mut Desk) -> Result<(Room, Pane)> {
    read(desk, |s| (s.room(), s.pane()))
}

#[test]
fn a_screen_that_is_not_drawn_yet_does_not_open() -> Result<()> {
    let mut desk = open("Main")?;
    // Нарисованы уже все экраны, поэтому окно, где есть только очередь, задаём сами.
    change(&mut desk, |s| s.furnish(&[Room::Queue]))?;
    change(&mut desk, |s| s.go_to(Room::Session))?;
    assert_eq!(at(&mut desk)?, (Room::Queue, Pane::Scheme));
    Ok(())
}

#[test]
fn back_and_forward_walk_the_screens_and_keep_the_view_of_the_queue() -> Result<()> {
    let mut desk = open("Main")?;
    let picked = desk.picked()?;
    change(&mut desk, |s| s.furnish(ALL))?;
    change(&mut desk, |s| s.open(Pane::Kanban))?;
    change(&mut desk, |s| s.go_to(Room::Tasks))?;
    assert_eq!(at(&mut desk)?, (Room::Tasks, Pane::Kanban));

    // Клавиши очереди на другом экране выбор не двигают.
    desk.key("down")?;
    desk.key("right")?;
    assert_eq!(desk.picked()?, picked);

    desk.key("cmd-[")?;
    assert_eq!(at(&mut desk)?, (Room::Queue, Pane::Kanban));
    desk.key("cmd-]")?;
    assert_eq!(at(&mut desk)?, (Room::Tasks, Pane::Kanban));
    // Вид очереди открывают и с другого экрана.
    desk.key("cmd-3")?;
    assert_eq!(at(&mut desk)?, (Room::Queue, Pane::List));
    desk.key("cmd-[")?;
    assert_eq!(at(&mut desk)?, (Room::Tasks, Pane::Kanban));
    Ok(())
}

#[test]
fn another_project_opens_on_its_queue() -> Result<()> {
    let mut desk = open("Main")?;
    change(&mut desk, |s| s.furnish(ALL))?;
    change(&mut desk, |s| s.open(Pane::List))?;
    change(&mut desk, |s| s.go_to(Room::Session))?;
    let (wake, _asked) = std::sync::mpsc::channel();
    change(&mut desk, |s| s.moved(wake, Place { home: "/nowhere".into(), project: "/nowhere/other".into() }))?;
    assert_eq!(at(&mut desk)?, (Room::Queue, Pane::List));
    assert!(!read(&mut desk, State::can_back)?);
    Ok(())
}

#[test]
fn screens_are_walked_without_any_task_too() -> Result<()> {
    let mut desk = open("Empty")?;
    change(&mut desk, |s| s.furnish(ALL))?;
    change(&mut desk, |s| s.go_to(Room::Create))?;
    desk.key("cmd-[")?;
    assert_eq!(at(&mut desk)?.0, Room::Queue);
    desk.key("cmd-]")?;
    assert_eq!(at(&mut desk)?.0, Room::Create);
    Ok(())
}

#[test]
fn without_a_queue_the_middle_takes_the_whole_width_and_height() -> Result<()> {
    let mut desk = open("Empty")?;
    let full = open("Main")?.frames.pop().expect("кадр");
    let empty = desk.frames.last().copied().expect("кадр");
    assert_eq!(empty.layout.inspector, 0.);
    assert_eq!(empty.layout.middle, full.layout.middle + INSPECTOR);
    assert!(!empty.layout.bar && !empty.layout.over);
    // Ни переключателя с путём сверху, ни шкалы снизу.
    assert!(empty.middle.top() < full.middle.top());
    assert!(empty.middle.bottom() > full.middle.bottom());

    // Прятать нечего: нажатое не всплывает, когда задача появится.
    desk.key("alt-cmd-i")?;
    desk.key("cmd-f")?;
    desk.show(Screen::read("Main")?.view)?;
    assert_eq!(desk.layout().inspector, INSPECTOR);
    assert_eq!(desk.layout().middle, full.layout.middle);
    assert_eq!(at(&mut desk)?, (Room::Queue, Pane::Scheme));

    // Очередь кончилась на глазах.
    desk.show(Screen::read("Empty")?.view)?;
    assert_eq!(desk.layout().inspector, 0.);
    Ok(())
}

#[test]
fn a_narrow_empty_window_has_no_bar_and_nothing_over_it() -> Result<()> {
    let mut desk = Desk::open(Screen::read("Main")?, false, (900, 700))?;
    desk.key("alt-cmd-i")?;
    assert!(desk.layout().over);
    desk.show(Screen::read("Empty")?.view)?;
    assert!(!desk.layout().over && !desk.layout().bar);
    Ok(())
}

#[test]
fn the_button_in_the_middle_starts_a_new_task() -> Result<()> {
    let mut desk = open("Empty")?;
    let typing = |desk: &mut Desk| -> Result<bool> {
        let window = desk.window();
        desk.update(|cx| window.update(cx, |root, window, _| !root.focus().is_focused(window)))
    };
    assert!(!typing(&mut desk)?);
    desk.click(NEW.0, NEW.1)?;
    assert!(typing(&mut desk)?);
    Ok(())
}

#[test]
fn an_epic_is_put_from_the_middle_once_there_is_a_screen_for_it() -> Result<()> {
    let mut desk = open("Empty")?;
    // Как было, пока экрана не было: кнопка погашена.
    change(&mut desk, |s| s.furnish(&[Room::Queue]))?;
    desk.click(EPIC.0, EPIC.1)?;
    assert_eq!(at(&mut desk)?.0, Room::Queue);
    change(&mut desk, |s| s.furnish(ALL))?;
    desk.click(EPIC.0, EPIC.1)?;
    assert_eq!(at(&mut desk)?.0, Room::Start);
    Ok(())
}

/// Отказ поручения виден на том экране, где нажали, а не только под шапкой очереди.
#[test]
fn a_refused_errand_is_said_on_every_screen() -> Result<()> {
    for (name, room) in
        [("Tasks", Room::Tasks), ("NewTask", Room::Create), ("Start", Room::Start), ("SessionAsk", Room::Session)]
    {
        let mut desk = Desk::open(Screen::read(name)?, false, (1440, 900))?;
        let state = desk.shared()?.state;
        desk.update(|cx| {
            state.update(cx, |state, cx| {
                state.go_to(room);
                cx.notify();
            })
        });
        desk.settle()?;
        assert_eq!(desk.update(|cx| state.read(cx).room()), room, "{name}");
        assert_eq!(desk.spot("refused")?, None, "{name}");
        desk.update(|cx| state.update(cx, |state, cx| state.refuse(Some("Нельзя".into()), cx)));
        desk.settle()?;
        assert!(desk.spot("refused")?.is_some(), "{name}: отказ не нарисован");
    }
    Ok(())
}
