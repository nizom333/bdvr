//! Настройки, поиск, сочетания, первый запуск и быстрая задача в любом размере окна: ничего не налезает и не
//! обрезано, до всего можно докрутить.

mod common;

use std::collections::BTreeSet;
use std::sync::Arc;

use anyhow::{Context as _, Result};
use bdvr_native::quick;
use bdvr_native::settings::SECTIONS;
use common::reader::Node;
use common::settings::{self, App, Pane as Window};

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
