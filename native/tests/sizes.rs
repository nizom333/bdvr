//! Любой размер окна и переходы между видами: где инспектор и полоса задачи, и что остаётся после движения.

mod common;

use anyhow::Result;
use bdvr_native::state::Pane;
use common::{Desk, Screen};

fn open(extent: (u32, u32)) -> Result<Desk> {
    Desk::open(Screen::read("Main")?, false, extent)
}

#[test]
fn the_inspector_stands_beside_while_the_middle_keeps_its_width() -> Result<()> {
    for wide in [2560, 1440, 1185] {
        let layout = open((wide, 900))?.layout();
        assert!(layout.inspector > 0. && !layout.bar, "{wide}: {layout:?}");
    }
    let layout = open((1000, 700))?.layout();
    assert_eq!((layout.inspector, layout.over, layout.bar), (0., false, true));
    Ok(())
}

#[test]
fn the_strip_opens_the_inspector_over_the_middle_and_escape_closes_it() -> Result<()> {
    let mut desk = open((1000, 700))?;
    let before = desk.layout();
    // Кнопка у правого края полосы внизу.
    desk.click(950., 672.)?;
    assert!(desk.layout().over);
    assert_eq!(desk.layout().middle, before.middle, "середина под ним не меняется");
    desk.key("escape")?;
    assert!(!desk.layout().over);
    // Открытое поверх не остаётся, когда окно растянули: инспектор просто рядом.
    desk.click(950., 672.)?;
    desk.resize((1440, 900))?;
    assert!(!desk.layout().over && desk.layout().inspector > 0.);
    Ok(())
}

#[test]
fn views_flow_into_each_other_only_for_a_click_in_an_active_window() -> Result<()> {
    let mut desk = open((1440, 900))?;
    let flow = desk.shared()?.flow;

    desk.open_pane(Pane::Kanban)?;
    assert_eq!(flow.flying(), 0, "окно не активно — движения нет");

    desk.activate()?;
    desk.open_pane(Pane::Scheme)?;
    assert!(flow.flying() > 0, "задачи едут из карточек в кубики");

    // Десять переключений подряд: лишнего не остаётся.
    for pane in [Pane::Kanban, Pane::List, Pane::Scheme, Pane::Kanban, Pane::List].repeat(2) {
        desk.open_pane(pane)?;
    }
    desk.wait(1000)?;
    desk.wait(16)?;
    assert_eq!(flow.flying(), 0);
    assert!(!flow.moving());

    desk.key("cmd-1")?;
    let state = desk.shared()?.state;
    assert_eq!(desk.update(|cx| state.read(cx).pane()), Pane::Scheme);
    assert_eq!(flow.flying(), 0, "клавишей — сразу");
    Ok(())
}

#[test]
fn escape_closes_the_inspector_over_the_middle_while_its_reply_field_has_the_keys() -> Result<()> {
    let mut desk = open((720, 520))?;
    // «Ответить» в полосе внизу.
    desk.click(670., 492.)?;
    // «Или своими словами».
    desk.click(480., 394.)?;
    desk.type_text("да")?;
    assert!(desk.layout().over);

    desk.key("escape")?;

    assert!(!desk.layout().over);
    Ok(())
}

#[test]
fn the_merge_of_an_epic_has_its_strip_and_the_arrows_go_on_from_it() -> Result<()> {
    let mut desk = Desk::open(Screen::read("Land")?, false, (1000, 700))?;
    let state = desk.shared()?.state;
    desk.update(|cx| {
        state.update(cx, |state, cx| {
            state.pick("shop-pay".into());
            cx.notify();
        })
    });
    desk.settle()?;
    assert!(desk.layout().bar);

    desk.click(950., 672.)?;
    assert!(desk.layout().over);
    desk.key("escape")?;
    desk.key("down")?;

    assert_eq!(desk.picked()?.as_deref(), Some("shop-pay.1"));
    Ok(())
}
