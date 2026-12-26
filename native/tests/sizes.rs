//! Любой размер окна и переходы между видами: где инспектор и полоса задачи, и что остаётся после движения.

mod common;

use std::collections::BTreeSet;
use std::sync::Arc;

use anyhow::{Context as _, Result};
use bdvr_native::quick;
use bdvr_native::settings::SECTIONS;
use bdvr_native::state::{Pane, Room};
use common::reader::{Node, Reader};
use common::settings::{self, App, Pane as Window};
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

/// Что в листе изменений своё.
const SHEET: [&str; 5] = ["Закрыть", "Открыть в ", "app/", "Прочитал", "Влить"];
const HEADS: [&str; 5] = ["Нужны вы", "В работе", "Делаете вы", "Можно начать", "Ждут других"];

#[test]
fn the_new_screens_keep_every_control_inside_the_window_and_apart() -> Result<()> {
    let mut wrong = Vec::new();
    for name in ["Tasks", "TasksKanban", "NewTask", "NewHot", "Start", "Read", "SessionAsk", "SessionFull"] {
        for extent @ (width, height) in [(720, 520), (1000, 700), (1440, 900), (2560, 1440)] {
            let mut reader = Reader::open(name, extent)?;
            let controls: Vec<_> = reader
                .nodes()?
                .into_iter()
                .filter(|n| matches!(n.role.as_str(), "Button" | "RadioButton" | "TextInput" | "Switch"))
                .filter_map(|n| {
                    let b = n.bounds?;
                    let [x, y, w, h] = [b.origin.x, b.origin.y, b.size.width, b.size.height].map(f32::from);
                    Some((n.name, [x, y, x + w, y + h]))
                })
                // Лист лежит поверх окна: под ним всё накрыто нарочно, сверяется только он.
                .filter(|(said, _)| name != "Read" || SHEET.iter().any(|own| said.starts_with(own)))
                .collect();
            assert!(!controls.is_empty(), "{name}: на экране ничего не названо");
            for (at, (said, one)) in controls.iter().enumerate() {
                // Доски прокручиваются вбок, а всё остальное обязано помещаться по ширине.
                if name != "TasksKanban" && (one[0] < 0. || one[2] > width as f32 + 0.5 || one[2] - one[0] < 12.) {
                    wrong.push(format!("{name} {width}×{height}: «{said}» не помещается: {one:?}"));
                }
                for (other, two) in &controls[at + 1..] {
                    let wide = one[2].min(two[2]) - one[0].max(two[0]);
                    let tall = one[3].min(two[3]) - one[1].max(two[1]);
                    // Панель выбранных лежит поверх прокрученной таблицы: заголовок группы из-под неё выезжает.
                    let under = HEADS.contains(&said.as_str()) && name == "Tasks";
                    if wide > 1. && tall > 1. && said != other && !under {
                        wrong.push(format!("{name} {width}×{height}: «{said}» налезает на «{other}»"));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    Ok(())
}

#[test]
fn another_screen_fades_in_for_the_mouse_and_at_once_for_a_key() -> Result<()> {
    let mut desk = open((1440, 900))?;
    let state = desk.shared()?.state;
    let go = |desk: &mut Desk, room| {
        desk.update(|cx| {
            state.update(cx, |state, cx| {
                state.go_to(room);
                cx.notify();
            })
        });
        desk.settle()
    };
    let covered = |desk: &mut Desk| -> Result<f32> {
        let window = desk.window();
        desk.update(|cx| window.update(cx, |root, _, cx| root.covered(cx)))
    };

    go(&mut desk, Room::Tasks)?;
    assert_eq!(covered(&mut desk)?, 0., "окно не активно — движения нет");

    desk.activate()?;
    go(&mut desk, Room::Queue)?;
    assert!(covered(&mut desk)? > 0.9, "новый экран проявляется");
    desk.wait(100)?;
    let half = covered(&mut desk)?;
    assert!(half > 0. && half < 0.9, "{half}");
    // Переход в пределах 250–350 мс: в 250 ещё идёт, после 350 кончен.
    desk.wait(150)?;
    assert!(covered(&mut desk)? > 0.);
    desk.wait(100)?;
    assert_eq!(covered(&mut desk)?, 0.);

    // ⌘N — на «Новую задачу» с клавиатуры.
    desk.key("cmd-n")?;
    assert_eq!(desk.update(|cx| state.read(cx).room()), Room::Create);
    assert_eq!(covered(&mut desk)?, 0., "клавишей — сразу");
    Ok(())
}

/// Названные органы управления с их прямоугольниками: левый, верхний, правый, нижний край.
fn controls(nodes: Vec<Node>) -> Vec<(String, [f32; 4])> {
    const ROLES: [&str; 8] =
        ["Button", "RadioButton", "TextInput", "Switch", "Tab", "CheckBox", "Slider", "ListBoxOption"];
    let placed = nodes.into_iter().filter(|n| ROLES.contains(&n.role.as_str())).filter_map(|n| {
        let b = n.bounds?;
        let [x, y, w, h] = [b.origin.x, b.origin.y, b.size.width, b.size.height].map(f32::from);
        Some((n.name, [x, y, x + w, y + h]))
    });
    placed.collect()
}

/// Шире окна, сплющено или одно на другом. Под краем окна ничего не видно и сравнивать нечего.
fn crowded(at: &str, controls: &[(String, [f32; 4])], (width, height): (f32, f32), wrong: &mut BTreeSet<String>) {
    for (i, (said, one)) in controls.iter().enumerate() {
        if one[0] < 0. || one[2] > width + 0.5 || one[2] - one[0] < 12. {
            wrong.insert(format!("{at}: «{said}» не помещается: {one:?}"));
        }
        for (other, two) in &controls[i + 1..] {
            let wide = one[2].min(two[2]) - one[0].max(two[0]);
            let tall = one[3].min(two[3]).min(height) - one[1].max(two[1]).max(0.);
            if wide > 1. && tall > 1. && said != other {
                wrong.insert(format!("{at}: «{said}» налезает на «{other}»"));
            }
        }
    }
}

/// Докрутить до конца: всё, что названо, оказывается не ниже края окна.
fn reachable(at: &str, pane: &mut Window, height: f32, wrong: &mut BTreeSet<String>) -> Result<()> {
    pane.scroll(-20_000.)?;
    for (said, one) in controls(pane.nodes()?) {
        if one[3] > height + 0.5 {
            wrong.insert(format!("{at}: до «{said}» не докрутить: {one:?}"));
        }
    }
    pane.scroll(20_000.)
}

#[test]
fn every_section_of_the_settings_fits_from_the_narrowest_window_to_the_widest() -> Result<()> {
    let mut app = App::new("sizes", "{}")?;
    let mut pane = app.open_with(SECTIONS)?;
    let mut wrong = BTreeSet::new();
    for extent @ (width, height) in [(760., 480.), (900., 640.), (2560., 1440.)] {
        pane.resize(width, height)?;
        for section in SECTIONS {
            pane.click(section.name)?;
            // Прежний раздел уходит по часам окна.
            pane.wait(400)?;
            let at = format!("{} {width}×{height}", section.name);
            let shown = controls(pane.nodes()?);
            assert!(shown.len() > SECTIONS.len(), "{at}: в разделе ничего не названо");
            crowded(&at, &shown, extent, &mut wrong);
            reachable(&at, &mut pane, height, &mut wrong)?;
        }
    }
    assert!(wrong.is_empty(), "{}", Vec::from_iter(wrong).join("\n"));
    Ok(())
}

#[test]
fn the_search_the_first_run_and_the_quick_line_fit_every_window() -> Result<()> {
    let mut app = App::new("sizes-rest", "{}")?;
    let mut wrong = BTreeSet::new();
    app.main.update(bdvr_native::commands::install);

    for (width, height) in [(720., 520.), (2560., 1440.)] {
        app.main.resize(width, height)?;
        app.main.key("cmd-k")?;
        app.main.type_text("а")?;
        // Под палитрой лежит окно очереди: сверяются только найденные строки.
        let mut found = app.main.nodes()?;
        found.retain(|n| n.role == "ListBoxOption");
        let found = controls(found);
        assert!(!found.is_empty(), "поиск ничего не нашёл");
        // Список прокручивается: ниже края — не беда, шире окна или одна на другой — беда.
        crowded(&format!("поиск {width}×{height}"), &found, (width, height), &mut wrong);
        app.main.key("escape")?;
        app.main.wait(400)?;
    }

    let state = app.state();
    app.main.update(|cx| bdvr_native::first::open_with(&state, Some(false), settings::folder(), cx));
    app.main.settle()?;
    let window = app.main.update(bdvr_native::first::window).context("окно первого запуска не открылось")?;
    let mut pane = app.pane(window.into())?;
    for extent @ (width, height) in [(640., 320.), (640., 560.), (2560., 1440.)] {
        pane.resize(width, height)?;
        let at = format!("первый запуск {width}×{height}");
        let shown = controls(pane.nodes()?);
        assert!(!shown.is_empty(), "{at}: ничего не названо");
        crowded(&at, &shown, extent, &mut wrong);
        reachable(&at, &mut pane, height, &mut wrong)?;
    }

    // Размер у строки быстрой задачи один.
    let root = app.home.0.clone();
    app.main.update(|cx| {
        quick::install(root, Arc::new(|_, _, _| Ok(Vec::new())), cx);
        quick::call(cx);
    });
    app.main.settle()?;
    let window = app.main.update(|cx| quick::window(cx)).context("строка не открылась")?;
    let mut pane = app.pane(window.into())?;
    pane.resize(quick::EXTENT.0, quick::EXTENT.1)?;
    let shown = controls(pane.nodes()?);
    assert!(!shown.is_empty(), "быстрая задача: ничего не названо");
    crowded("быстрая задача", &shown, quick::EXTENT, &mut wrong);
    assert!(shown.iter().all(|(_, b)| b[3] <= quick::EXTENT.1), "{shown:?}");

    assert!(wrong.is_empty(), "{}", Vec::from_iter(wrong).join("\n"));
    Ok(())
}

#[test]
fn nothing_of_the_keys_window_runs_past_its_side_edges() -> Result<()> {
    for wide in [760, 880, 2560] {
        let shot = settings::keys(false, (wide, 320))?;
        for x in [0, 1, wide - 2, wide - 1] {
            // Ниже шапки, где поле окна одного цвета.
            let edge: BTreeSet<_> = (60..320).map(|y| shot.get_pixel(x, y).0).collect();
            assert_eq!(edge.len(), 1, "{wide}: у края x={x} что-то нарисовано: {edge:?}");
        }
    }
    Ok(())
}
