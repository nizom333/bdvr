//! Отдельные окна и палитра поиска: открыть, пройти, закрыть. Мигает — когда названное в первом кадре потом
//! сдвинулось или пропало, а также когда от клавиши окно или палитра не появились и не ушли сразу.

use std::sync::Arc;

use anyhow::{Context as _, Result, ensure};
use bdvr_native::settings::SECTIONS;
use bdvr_native::{commands, find, first, keys, quick};
use gpui::{AnyWindowHandle, App as Cx};

use super::Seen;
use super::common::settings::{self, App, Pane};
use super::common::{Desk, Screen};

/// Названное этих ролей. Где оно, сборка `--release` не помнит: сверяются только имена.
fn named(pane: &mut Pane, roles: &[&str]) -> Result<Vec<String>> {
    Ok(pane.nodes()?.into_iter().filter(|n| roles.contains(&n.role.as_str())).map(|n| n.name).collect())
}

/// Кадры, пока всё не устоится; `still` — названное, что всё это время на экране.
fn play(pane: &mut Pane, seen: &mut Seen, place: &str, still: &[&str]) -> Result<()> {
    let before = named(pane, still)?;
    ensure!(still.is_empty() || !before.is_empty(), "{place}: ничего не названо");
    for _ in 0..30 {
        let took = pane.frame()?;
        seen.frame(took, place);
        let now = named(pane, still)?;
        if let Some(name) = before.iter().find(|was| !now.contains(was)) {
            seen.flickered.push(format!("{place}: «{name}» пропало"));
            break;
        }
    }
    Ok(())
}

/// Окно, открытое только что, и закрытое клавишей: его не должно остаться ни на кадр.
fn opened(app: &mut App, find: impl Fn(&mut Cx) -> Option<AnyWindowHandle>, extent: (f32, f32)) -> Result<Pane> {
    app.main.settle()?;
    let window = app.main.update(find).context("окно не открылось")?;
    let mut pane = app.pane(window)?;
    pane.resize(extent.0, extent.1)?;
    Ok(pane)
}

fn close(app: &mut App, pane: &mut Pane, find: impl Fn(&mut Cx) -> bool, seen: &mut Seen, place: &str) -> Result<()> {
    pane.key("escape")?;
    if app.main.update(find) {
        seen.flickered.push(format!("{place}: не закрылось сразу"));
    }
    seen.frame(app.main.frame()?, place);
    Ok(())
}

fn settings_window(app: &mut App, seen: &mut Seen) -> Result<()> {
    for extent in [(760., 480.), (900., 640.), (2560., 1440.)] {
        let mut pane = app.open_with(SECTIONS)?;
        pane.resize(extent.0, extent.1)?;
        let place = format!("настройки {extent:?}");
        play(&mut pane, seen, &place, &["Tab", "TextInput", "Button"])?;
        let window = app.window().context("окно настроек не открылось")?;
        for section in SECTIONS {
            let place = format!("{place}, {}", section.name);
            // Тем же переходом, что и щелчок по разделу: щёлкать по имени в `--release` не по чему.
            let facts = settings::sample_facts()?;
            app.main.update(|cx| {
                window.update(cx, |this, _, cx| {
                    this.show(section.name, "", facts, cx);
                    this.show_project(settings::sample_project(), cx);
                })
            })?;
            play(&mut pane, seen, &place, &["Tab"])?;
            for by in [-200., -200., 400.] {
                pane.scroll(by)?;
                seen.frame(pane.frame()?, &place);
            }
        }
        pane.key("cmd-f")?;
        pane.type_text("кругов")?;
        play(&mut pane, seen, &format!("{place}, найденное"), &["Tab"])?;
        pane.key("enter")?;
        play(&mut pane, seen, &format!("{place}, переход к найденному"), &["Tab"])?;
        close(app, &mut pane, |cx| bdvr_native::settings::window(cx).is_some(), seen, &place)?;
    }
    Ok(())
}

fn first_run(app: &mut App, seen: &mut Seen) -> Result<()> {
    let state = app.state();
    for extent in [(640., 320.), (640., 560.), (2560., 1440.)] {
        let state = state.clone();
        app.main.update(|cx| first::open_with(&state, Some(false), settings::folder(), cx));
        let mut pane = opened(app, |cx| first::window(cx).map(Into::into), extent)?;
        let place = format!("первый запуск {extent:?}");
        play(&mut pane, seen, &place, &["Button", "RadioButton"])?;
        for by in [-200., 200.] {
            pane.scroll(by)?;
            seen.frame(pane.frame()?, &place);
        }
        close(app, &mut pane, |cx| first::window(cx).is_some(), seen, &place)?;
    }
    Ok(())
}

fn keys_window(app: &mut App, seen: &mut Seen) -> Result<()> {
    for extent in [(760., 320.), (880., 690.), (2560., 1440.)] {
        app.main.update(|cx| keys::open(Some(false), cx));
        let mut pane = opened(app, |cx| keys::window(cx).map(Into::into), extent)?;
        let place = format!("сочетания {extent:?}");
        for by in [-200., -200., 400.] {
            play(&mut pane, seen, &place, &[])?;
            pane.scroll(by)?;
        }
        close(app, &mut pane, |cx| keys::window(cx).is_some(), seen, &place)?;
    }
    Ok(())
}

fn quick_line(app: &mut App, seen: &mut Seen) -> Result<()> {
    let root = app.home.0.clone();
    app.main.update(|cx| {
        quick::install(root, Arc::new(|_, _, _| Ok(Vec::new())), cx);
        quick::call(cx);
    });
    let mut pane = opened(app, |cx| quick::window(cx).map(Into::into), quick::EXTENT)?;
    play(&mut pane, seen, "быстрая задача", &["TextInput", "RadioButton"])?;
    for letter in ["о", "с", "т", "а", "т", "о", "к"] {
        pane.type_text(letter)?;
        seen.frame(pane.frame()?, "быстрая задача, набор");
    }
    close(app, &mut pane, |cx| quick::window(cx).is_some(), seen, "быстрая задача")
}

/// Окна, что открываются отдельно от главного.
pub fn pass(seen: &mut Seen) -> Result<()> {
    let mut app = App::new("feel", "{}")?;
    app.main.update(commands::install);
    settings_window(&mut app, seen)?;
    first_run(&mut app, seen)?;
    keys_window(&mut app, seen)?;
    quick_line(&mut app, seen)
}

/// Палитра по ⌘K поверх очереди: то, что под ней, не двигается.
pub fn search(extent: (u32, u32), seen: &mut Seen) -> Result<()> {
    let mut desk = Desk::open(Screen::read("Main")?, false, extent)?;
    desk.update(commands::install);
    desk.activate()?;
    desk.wait(600)?;
    desk.frames.clear();
    desk.wait(16)?;
    let first = *desk.frames.last().context("кадров нет")?;
    let place = format!("{extent:?}, поиск");
    for _ in 0..3 {
        desk.key("cmd-k")?;
        ensure!(desk.update(|cx| find::shown(cx)).is_some(), "{place}: палитра не открылась");
        for letter in ["п", "л", "а", "т"] {
            desk.type_text(letter)?;
            desk.wait(16)?;
        }
        for _ in 0..4 {
            desk.key("down")?;
            desk.wait(16)?;
        }
        desk.key("escape")?;
        if desk.update(|cx| find::shown(cx)).is_some() {
            seen.flickered.push(format!("{place}: палитра не ушла сразу"));
        }
        for _ in 0..24 {
            desk.wait(16)?;
        }
    }
    seen.take(&std::mem::take(&mut desk.frames), first, &place);
    Ok(())
}
