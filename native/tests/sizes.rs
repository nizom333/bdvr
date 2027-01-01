//! Любой размер окна и переходы между видами: где инспектор и полоса задачи, и что остаётся после движения.

mod common;

use anyhow::{Context as _, Result};
use bdvr_native::state::{Pane, Room};
use common::reader::Reader;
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
    let names = ["Tasks", "TasksKanban", "NewTask", "NewHot", "Start", "Read", "SessionAsk", "SessionFull"];
    let auto = ["Digest", "Clean", "AutoWhen", "AutoFix", "AutoTime", "AutoLog", "Night", "Calm"];
    for name in names.into_iter().chain(auto) {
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
fn tab_brings_into_view_what_it_walks_to_in_the_smallest_window() -> Result<()> {
    for name in ["Digest", "Clean", "AutoWhen", "AutoFix", "AutoLog"] {
        let mut reader = Reader::open(name, (720, 520))?;
        let mut below = Vec::new();
        for _ in 0..60 {
            // Нажать и отпустить: прокрутка идёт по отпусканию.
            reader.press("tab")?;
            let Some(said) = reader.focused()? else { continue };
            let nodes = reader.nodes()?;
            let Some(at) = nodes.iter().find(|n| n.name == said).and_then(|n| n.bounds) else { continue };
            if f32::from(at.top()) < 0. || f32::from(at.bottom()) > 520. {
                below.push(format!("{said}: {at:?}"));
            }
        }
        assert!(below.is_empty(), "{name}: под клавиатурой не видно: {below:?}");
    }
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

#[test]
fn a_task_picked_in_a_narrow_window_leaves_the_tasks_where_they_were() -> Result<()> {
    let mut desk = Desk::open(Screen::read("Tasks")?, false, (720, 520))?;
    let state = desk.shared()?.state;
    desk.update(|cx| {
        state.update(cx, |state, cx| {
            state.go_to(Room::Tasks);
            cx.notify();
        })
    });
    desk.settle()?;
    let before = desk.frames.last().context("кадров нет")?.middle;
    desk.key("down")?;
    assert!(desk.update(|cx| state.read(cx).picked().is_some()), "стрелка выбирает задачу");
    assert_eq!(desk.frames.last().context("кадров нет")?.middle, before);
    Ok(())
}
