//! Кому клавиши и фокус, когда поверх окна открыты лист или меню.
#![cfg(target_os = "macos")]

mod common;
mod stand;

use anyhow::{Result, ensure};
use bdvr_native::parts::Place;
use bdvr_native::state::{Pane, Room};
use common::tty::Script;
use common::{Desk, Over, Screen, over};
use gpui::{Entity, FocusHandle, point, px};
use stand::Stand;

fn places() -> [Vec<Place>; 4] {
    let at = point(px(100.), px(100.));
    let (menu, sheet) = (Place::At(at), Place::Sheet(at));
    [vec![], vec![menu], vec![sheet], vec![sheet, menu]]
}

fn open(desk: &mut Desk, places: &[Place]) -> Result<Vec<Entity<Over>>> {
    let shared = desk.shared()?;
    let window = desk.window();
    let mut layers = Vec::new();
    for &place in places {
        let layer = desk.update(|cx| window.update(cx, |_, window, cx| over(&shared, place, window, cx)))?;
        desk.wait(400)?;
        layers.push(layer);
    }
    Ok(layers)
}

fn focus(desk: &mut Desk, on: &FocusHandle) -> Result<()> {
    let window = desk.window();
    desk.update(|cx| window.update(cx, |_, window, cx| window.focus(on, cx)))?;
    desk.settle()
}

fn hide(desk: &mut Desk, layer: &Entity<Over>) -> Result<()> {
    desk.update(|cx| {
        layer.update(cx, |layer, cx| {
            layer.shown = false;
            cx.notify();
        })
    });
    desk.settle()
}

/// Клавиши у верхнего из `open`, а если открытого нет — у окна.
fn held(desk: &mut Desk, open: &[Entity<Over>]) -> Result<bool> {
    let window = desk.window();
    let top = open.last().cloned();
    desk.update(|cx| {
        window.update(cx, |root, window, cx| match &top {
            Some(top) => top.read(cx).keys.is_focused(window),
            None => root.focus().is_focused(window),
        })
    })
}

#[test]
fn keys_from_a_gone_element_go_to_the_top_layer_and_to_the_window_only_without_layers() -> Result<()> {
    for places in places() {
        let mut desk = Desk::open(Screen::read("Main")?, false, (1440, 900))?;
        let layers = open(&mut desk, &places)?;
        // То, чего на экране нет: кнопка верхнего слоя гаснет под курсором, а без слоёв — любая в окне.
        match layers.last() {
            Some(top) => {
                let button = desk.update(|cx| top.read(cx).button.clone());
                focus(&mut desk, &button)?;
                hide(&mut desk, top)?;
            }
            None => {
                let gone = desk.update(|cx| cx.focus_handle());
                focus(&mut desk, &gone)?;
            }
        }
        ensure!(held(&mut desk, &layers)?, "{places:?}: клавиши не там");
        // `Esc` закрывает ровно верхний.
        for left in (0..layers.len()).rev() {
            desk.key("escape")?;
            desk.wait(400)?;
            ensure!(held(&mut desk, &layers[..left])?, "{places:?}: после Esc осталось {left}, клавиши не там");
        }
    }
    Ok(())
}

#[test]
fn a_closed_layer_whose_opener_is_gone_gives_keys_to_what_is_under_it() -> Result<()> {
    for places in places().into_iter().filter(|p| !p.is_empty()) {
        let mut desk = Desk::open(Screen::read("Main")?, false, (1440, 900))?;
        let (top, under) = places.split_last().expect("непустая");
        let under = open(&mut desk, under)?;
        // Курсор там, откуда открывают, и этого не будет, пока открыто.
        let back = match under.last() {
            Some(layer) => desk.update(|cx| layer.read(cx).button.clone()),
            None => desk.update(|cx| cx.focus_handle()),
        };
        let shared = desk.shared()?;
        let window = desk.window();
        // В одном кадре: пропавшее в окне не должно успеть отдать клавиши до открытия.
        desk.update(|cx| {
            window.update(cx, |_, window, cx| {
                window.focus(&back, cx);
                over(&shared, *top, window, cx);
            })
        })?;
        desk.wait(400)?;
        if let Some(layer) = under.last() {
            hide(&mut desk, layer)?;
        }
        desk.key("escape")?;
        desk.wait(400)?;
        ensure!(held(&mut desk, &under)?, "{places:?}: клавиши не там");
    }
    Ok(())
}

/// Что на экране: комната, вид очереди, выбранная задача и спрятан ли инспектор.
fn shown(desk: &mut Desk) -> Result<(Room, Pane, Option<String>, bool)> {
    let state = desk.shared()?.state;
    Ok(desk.update(|cx| {
        let state = state.read(cx);
        (state.room(), state.pane(), state.picked().map(str::to_owned), state.inspector_hidden())
    }))
}

/// Где курсор в слое: на самом слое и на каждой из двух его кнопок.
fn inside(desk: &mut Desk, layer: &Entity<Over>) -> Result<[bool; 3]> {
    let window = desk.window();
    let layer = layer.clone();
    desk.update(|cx| {
        window.update(cx, |_, window, cx| {
            let l = layer.read(cx);
            [&l.keys, &l.button, &l.second].map(|f| f.is_focused(window))
        })
    })
}

#[test]
fn window_commands_do_nothing_while_a_layer_is_open() -> Result<()> {
    for places in places().into_iter().filter(|p| !p.is_empty()) {
        let mut desk = Desk::open(Screen::read("SessionAsk")?, false, (1440, 900))?;
        desk.sit(Script::new("exec sleep 600"), false)?;
        let layers = open(&mut desk, &places)?;
        let top = layers.last().expect("слой");
        let (keys, button) = desk.update(|cx| (top.read(cx).keys.clone(), top.read(cx).button.clone()));
        let before = shown(&mut desk)?;
        // Курсор на самом слое и на его кнопке: с кнопки клавиши окна идут дальше.
        for on in [&keys, &button] {
            for key in ["cmd-t", "cmd-1", "cmd-2", "cmd-3", "cmd-n", "cmd-f", "cmd-[", "cmd-alt-i", "down"] {
                focus(&mut desk, on)?;
                // У меню `Esc`, `Tab` и стрелки свои; здесь его слоя нет, клавиша идёт до окна.
                desk.key(key)?;
                ensure!(shown(&mut desk)? == before, "{places:?}: {key} прошла мимо слоя");
            }
        }
    }
    Ok(())
}

#[test]
fn a_digit_on_a_button_of_a_layer_does_not_answer_the_agent() -> Result<()> {
    let stand = Stand::new("layer-digit");
    stand.ask("shop-pay.3");
    let mut desk = stand.open(Screen::read("Main")?);
    let layers = open(&mut desk, &places()[2])?;
    let button = desk.update(|cx| layers[0].read(cx).button.clone());
    focus(&mut desk, &button)?;
    desk.key("1")?;
    assert_eq!(stand.told(), []);
    Ok(())
}

#[test]
fn tab_walks_inside_the_top_layer() -> Result<()> {
    for places in places().into_iter().filter(|p| !p.is_empty()) {
        let mut desk = Desk::open(Screen::read("Main")?, false, (1440, 900))?;
        let layers = open(&mut desk, &places)?;
        let top = layers.last().expect("слой");
        const FIRST: [bool; 3] = [false, true, false];
        const SECOND: [bool; 3] = [false, false, true];
        for (key, at) in [("tab", FIRST), ("tab", SECOND), ("tab", FIRST), ("shift-tab", SECOND), ("shift-tab", FIRST)]
        {
            desk.key(key)?;
            assert_eq!(inside(&mut desk, top)?, at, "{places:?}: {key}");
        }
        // Нажимать в слое нечего — курсор остаётся, где был.
        let keys = desk.update(|cx| top.read(cx).keys.clone());
        focus(&mut desk, &keys)?;
        hide(&mut desk, top)?;
        desk.key("tab")?;
        assert_eq!(inside(&mut desk, top)?, [true, false, false], "{places:?}: пустой слой");
    }
    Ok(())
}

#[test]
fn a_terminal_opened_under_a_layer_takes_the_cursor_only_after_it() -> Result<()> {
    let mut desk = Desk::open(Screen::read("SessionAsk")?, false, (1440, 900))?;
    let layers = open(&mut desk, &places()[2])?;
    desk.sit(Script::new("exec sleep 600"), false)?;
    ensure!(held(&mut desk, &layers)?, "терминал забрал клавиши у листа");
    desk.key("escape")?;
    desk.wait(400)?;
    let terminal = desk.session(|s, cx| s.terminal().map(|t| t.read(cx).focus().clone()))?;
    let window = desk.window();
    let focused = desk.update(|cx| window.update(cx, |_, window, _| terminal.map(|t| t.is_focused(window))))?;
    assert_eq!(focused, Some(true));
    Ok(())
}

#[test]
fn a_new_task_asked_under_a_layer_takes_the_cursor_only_after_it() -> Result<()> {
    let mut desk = Desk::open(Screen::read("Main")?, false, (1440, 900))?;
    let layers = open(&mut desk, &places()[1])?;
    let state = desk.shared()?.state;
    desk.update(|cx| {
        state.update(cx, |state, cx| {
            state.new_task();
            cx.notify();
        })
    });
    desk.settle()?;
    ensure!(held(&mut desk, &layers)?, "поле названия забрало клавиши у меню");
    desk.key("escape")?;
    desk.wait(400)?;
    desk.type_text("чек")?;
    assert_eq!(desk.draft(|d, cx| d.named(cx))?, "чек");
    Ok(())
}
