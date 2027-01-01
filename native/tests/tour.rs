//! «Показать путь»: одна задача проходит все шаги, настоящий снимок не меняется. Окно не открывается на экране.
#![cfg(target_os = "macos")]
mod common;

use anyhow::Result;
use bdvr::view::{State as Done, View};
use bdvr_native::parts::Spot;
use common::reader::Reader;
use common::{Desk, Screen};

fn started() -> Result<Desk> {
    let mut desk = Desk::open(Screen::read("Main")?, false, (1428, 866))?;
    let state = desk.shared()?.state;
    desk.update(|cx| {
        state.update(cx, |state, cx| {
            state.start_tour(false);
            cx.notify();
        })
    });
    desk.settle()?;
    Ok(desk)
}

/// Номер нынешнего шага показа.
fn at(desk: &mut Desk) -> Result<Option<usize>> {
    let state = desk.shared()?.state;
    Ok(desk.update(|cx| state.read(cx).tour().map(|t| t.at)))
}

fn real(desk: &mut Desk) -> Result<(View, Option<String>)> {
    let state = desk.shared()?.state;
    Ok(desk.update(|cx| {
        let state = state.read(cx);
        (state.real().cloned().expect("снимок"), state.picked().map(str::to_owned))
    }))
}

#[test]
fn arrows_walk_every_step_and_escape_gives_the_real_queue_back() -> Result<()> {
    let mut desk = Desk::open(Screen::read("Main")?, false, (1428, 866))?;
    let before = real(&mut desk)?;
    let mut desk = started()?;
    let state = desk.shared()?.state;
    let steps = desk.update(|cx| state.read(cx).tour().map(|t| t.steps.len())).expect("показ идёт");
    assert!(steps > 3);

    for step in 0..steps {
        assert_eq!(at(&mut desk)?, Some(step));
        let (states, ahead) = desk.update(|cx| {
            let state = state.read(cx);
            let row = state.path_row().expect("задача показа");
            let now = row.steps.iter().position(|s| s.state != Done::Done);
            (now, row.steps.iter().skip(step + 1).all(|s| s.state == Done::Ahead))
        });
        assert_eq!((states, ahead), (Some(step), true), "шаг {step}");
        desk.key("right")?;
    }
    // Дальше последнего некуда.
    assert_eq!(at(&mut desk)?, Some(steps - 1));
    desk.key("left")?;
    assert_eq!(at(&mut desk)?, Some(steps - 2));
    assert_eq!(real(&mut desk)?, before);
    desk.key("escape")?;
    assert_eq!(at(&mut desk)?, None);
    assert_eq!(real(&mut desk)?, before);
    Ok(())
}

#[test]
fn space_plays_it_by_itself_and_stops_at_the_end() -> Result<()> {
    let mut desk = started()?;
    desk.wait(4000)?;
    assert_eq!(at(&mut desk)?, Some(0), "остановленный стоит");
    desk.key("space")?;
    desk.wait(3500)?;
    assert_eq!(at(&mut desk)?, Some(1));
    desk.key("space")?;
    desk.wait(7000)?;
    assert_eq!(at(&mut desk)?, Some(1), "пауза");
    desk.key("space")?;
    for _ in 0..20 {
        desk.wait(3500)?;
    }
    let state = desk.shared()?.state;
    let (at, last, play) = desk.update(|cx| {
        let tour = state.read(cx).tour().expect("показ не закрывается сам");
        (tour.at, tour.steps.len() - 1, tour.play)
    });
    assert_eq!((at, play), (last, false));
    Ok(())
}

#[test]
fn the_guide_walks_only_the_places_on_the_screen() -> Result<()> {
    let mut desk = Desk::open(Screen::read("Main")?, false, (1428, 866))?;
    desk.guide()?;
    let (first, there) = desk.guided()?.expect("обход открыт");
    assert_eq!((first, there.len()), (Spot::NewTask, 12), "{there:?}");
    for spot in &there {
        assert_eq!(desk.guided()?.map(|g| g.0), Some(*spot));
        desk.key("right")?;
    }
    // За последним шагом обход закрыт.
    assert!(desk.guided()?.is_none());

    desk.guide()?;
    desk.key("enter")?;
    desk.key("enter")?;
    desk.key("left")?;
    assert_eq!(desk.guided()?.map(|g| g.0), Some(there[1]));
    desk.key("escape")?;
    assert!(desk.guided()?.is_none());

    // Инспектор спрятан — шага про него нет.
    let state = desk.shared()?.state;
    desk.update(|cx| {
        state.update(cx, |state, cx| {
            state.toggle_inspector();
            cx.notify();
        })
    });
    desk.settle()?;
    desk.guide()?;
    let (_, there) = desk.guided()?.expect("обход открыт");
    assert!(!there.contains(&Spot::Inspector) && there.contains(&Spot::Timeline), "{there:?}");
    Ok(())
}

#[test]
fn the_guide_names_the_new_screens() -> Result<()> {
    let mut reader = Reader::open("Main", (1428, 866))?;
    reader.guide()?;
    let mut said = Vec::new();
    for _ in 0..12 {
        said.extend(reader.nodes()?.into_iter().map(|n| n.name));
        reader.press("right")?;
    }
    let pages = "Очередь: что идёт сейчас. Задачи: весь список. Итоги: что сделано за ночь. Уборка: что можно удалить.";
    assert!(said.iter().any(|s| s == pages), "{said:#?}");
    let set = "Автоматика: когда вас звать. Настройки: всё остальное,";
    assert!(said.iter().any(|s| s.starts_with(set)), "{said:#?}");
    Ok(())
}

#[test]
fn reduced_motion_starts_the_show_paused() -> Result<()> {
    for (still, plays) in [(true, false), (false, true)] {
        let mut desk = Desk::open(Screen::read("Main")?, false, (1428, 866))?;
        desk.activate()?;
        desk.update(|cx| {
            bdvr_native::commands::install(cx);
            cx.set_reduce_motion(still);
            cx.dispatch_action(&bdvr_native::commands::Run("tour"));
        });
        desk.settle()?;
        let state = desk.shared()?.state;
        let play = desk.update(|cx| state.read(cx).tour().map(|t| t.play));
        assert_eq!(play, Some(plays), "уменьшение движения: {still}");
    }
    Ok(())
}
