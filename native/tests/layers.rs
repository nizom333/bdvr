//! Кому клавиши, когда то, где был курсор, пропало, а поверх окна открыты лист или меню.
#![cfg(target_os = "macos")]

mod common;

use anyhow::{Result, ensure};
use bdvr_native::parts::Place;
use common::{Desk, Over, Screen, over};
use gpui::{Entity, FocusHandle, point, px};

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
