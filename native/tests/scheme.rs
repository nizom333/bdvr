//! «Схема»: где стоят подписи и кубики, как камера слушается мыши и клавиш и что говорит наведение.
#![cfg(target_os = "macos")]

mod common;

use anyhow::{Context as _, Result};
use bdvr_native::scheme::{Key, Look, Painted, Rect};
use common::{Desk, Screen};
use gpui::MouseButton;

const WINDOW: (u32, u32) = (1440, 900);

fn main_screen() -> Result<Desk> {
    Desk::open(Screen::read("Main")?, false, WINDOW)
}

fn painted(desk: &mut Desk) -> Result<Painted> {
    desk.scheme(|s| s.painted())
}

fn goal(desk: &mut Desk) -> Result<Look> {
    desk.scheme(|s| s.goal())
}

fn middle(r: Rect) -> (f32, f32) {
    ((r.l + r.r) / 2., (r.t + r.b) / 2.)
}

fn of(list: &[(String, Rect)], id: &str) -> Result<Rect> {
    list.iter().find(|x| x.0 == id).map(|x| x.1).with_context(|| format!("нет {id}"))
}

/// Пустое место схемы: её левый нижний угол над кнопками.
fn empty(desk: &mut Desk) -> Result<(f32, f32)> {
    let floors = painted(desk)?.floors;
    let task = floors.iter().find(|f| f.0 == Key::Task).context("нет этажа задачи")?.1;
    let live = floors.iter().find(|f| f.0 == Key::Live).context("нет этажа покупателей")?.1;
    Ok((task.0, live.1))
}

#[test]
fn labels_cover_neither_each_other_nor_the_one_who_waits() -> Result<()> {
    for extent in [(1000, 640), (1440, 900), (1728, 1080)] {
        let mut desk = Desk::open(Screen::read("Main")?, false, extent)?;
        let painted = painted(&mut desk)?;
        let ids: Vec<&str> = painted.labels.iter().map(|l| l.0.as_str()).collect();
        assert!(ids.contains(&"shop-pay.3"), "{extent:?}: ждущий человека подписан, а есть {ids:?}");
        for (i, a) in painted.labels.iter().enumerate() {
            for b in &painted.labels[i + 1..] {
                assert!(!a.1.meets(&b.1), "{extent:?}: подписи {} и {} друг на друге", a.0, b.0);
            }
        }
        let you = of(&painted.cubes, "shop-pay.3")?;
        for (id, label) in &painted.labels {
            assert!(!label.meets(&you), "{extent:?}: подпись {id} закрывает ждущего человека");
        }
    }
    Ok(())
}

#[test]
fn a_drag_turns_within_limits_and_space_or_the_middle_button_moves() -> Result<()> {
    let mut desk = main_screen()?;
    let start = goal(&mut desk)?;
    let at = empty(&mut desk)?;
    desk.drag(MouseButton::Left, at, (400., -300.))?;
    let turned = goal(&mut desk)?;
    assert_eq!((turned.yaw - start.yaw, turned.pitch - start.pitch), (34., 14.), "дальше пределов не вращается");
    desk.drag(MouseButton::Left, at, (-900., 900.))?;
    let turned = goal(&mut desk)?;
    assert_eq!((turned.yaw - start.yaw, turned.pitch - start.pitch), (-28., -27.));
    desk.drag(MouseButton::Middle, at, (30., -20.))?;
    let moved = goal(&mut desk)?;
    assert_eq!((moved.pan, moved.yaw), ((30., -20.), turned.yaw), "средняя кнопка двигает и не вращает");
    desk.key("space")?;
    desk.drag(MouseButton::Left, at, (10., 5.))?;
    desk.key_up("space")?;
    assert_eq!(goal(&mut desk)?.pan, (40., -15.), "с пробелом перетаскивание двигает");
    desk.drag(MouseButton::Left, at, (10., 0.))?;
    let after = goal(&mut desk)?;
    assert_eq!((after.pan, after.yaw > turned.yaw), ((40., -15.), true), "пробел отпущен — снова вращает");
    Ok(())
}

#[test]
fn wheel_pinch_and_keys_zoom_within_limits_and_a_double_click_resets() -> Result<()> {
    let mut desk = main_screen()?;
    let id = "shop-pay.3";
    let at = middle(of(&painted(&mut desk)?.cubes, id)?);
    desk.scroll(at, (0., 80.), true)?;
    desk.wait(2000)?;
    assert!(goal(&mut desk)?.zoom > 1.3, "колесо с ⌘ приближает");
    let near = middle(of(&painted(&mut desk)?.cubes, id)?);
    assert!((near.0 - at.0).hypot(near.1 - at.1) < 8., "к указателю: кубик под ним остался, {at:?} → {near:?}");
    desk.scroll(at, (0., 4000.), true)?;
    assert_eq!(goal(&mut desk)?.zoom, 3.);
    desk.scroll(at, (0., -9000.), true)?;
    assert_eq!(goal(&mut desk)?.zoom, 0.6);
    desk.pinch(at, 0.5)?;
    assert!((goal(&mut desk)?.zoom - 0.9).abs() < 0.001, "щипок приближает");
    desk.key("0")?;
    assert_eq!(goal(&mut desk)?.zoom, 1.);
    desk.key("+")?;
    assert_eq!(goal(&mut desk)?.zoom, 1.25);
    desk.key("-")?;
    desk.key("-")?;
    assert!((goal(&mut desk)?.zoom - 0.8).abs() < 0.001);
    let free = empty(&mut desk)?;
    desk.double_click(free.0, free.1)?;
    let reset = goal(&mut desk)?;
    assert_eq!((reset.zoom, reset.pan, reset.yaw), (1., (0., 0.), Look::default().yaw));
    Ok(())
}

#[test]
fn one_floor_at_least_stays_in_sight() -> Result<()> {
    let mut desk = main_screen()?;
    let at = empty(&mut desk)?;
    for by in [(9000., 9000.), (-30000., -30000.)] {
        desk.scroll(at, by, false)?;
        desk.wait(2000)?;
        let floors = painted(&mut desk)?.floors;
        let seen = floors.iter().any(|(_, p)| p.0 > -200. && p.1 > -200. && p.0 < 1640. && p.1 < 1100.);
        assert!(seen, "после {by:?} этажи уехали: {floors:?}");
    }
    Ok(())
}

#[test]
fn pointing_tells_about_a_cube_and_a_floor_and_a_click_opens_the_floor() -> Result<()> {
    let mut desk = main_screen()?;
    let cube = middle(of(&painted(&mut desk)?.cubes, "shop-pay.4")?);
    desk.point_at(cube.0, cube.1)?;
    desk.wait(400)?;
    let lines = desk.tip()?.context("нет подсказки о кубике")?;
    let said = ["4  Письмо с чеком", "Шаг: Код", "Агент: пишет код", "идёт 3 мин, ещё 3 мин"];
    assert_eq!(lines, said.map(String::from));
    let raised = of(&painted(&mut desk)?.cubes, "shop-pay.4")?;
    assert!(middle(raised).1 < cube.1 - 2., "кубик приподнялся");

    let (_, floor) = *painted(&mut desk)?.floors.iter().find(|f| f.0 == Key::Base).context("нет этажа")?;
    desk.point_at(floor.0, floor.1)?;
    desk.wait(400)?;
    assert_eq!(desk.tip()?.context("нет подсказки об этаже")?, ["develop", "задач нет"].map(String::from));
    desk.click(floor.0, floor.1)?;
    desk.wait(400)?;
    let lines = desk.tip()?.context("щелчок по этажу молчит")?;
    assert!(lines.iter().any(|l| l == "4\u{a0}бага"), "{lines:?}");
    Ok(())
}

#[test]
fn a_new_step_carries_the_cube_for_720_ms_and_rest_asks_for_no_frames() -> Result<()> {
    let mut desk = main_screen()?;
    // В неактивном окне всё встаёт сразу, без движения.
    desk.activate()?;
    desk.wait(2000)?;
    assert!(!desk.scheme(|s| s.moving())?, "в покое кадров нет");
    let id = "shop-pay.4";
    let from = middle(of(&painted(&mut desk)?.cubes, id)?);
    let mut view = Screen::read("Main")?.view;
    let row = view.queue.iter_mut().find(|r| r.id == id).context("нет задачи")?;
    row.step = Some(1);
    desk.show(view)?;
    desk.wait(300)?;
    assert!(desk.scheme(|s| s.moving())?, "кубик ещё в пути");
    let mid = middle(of(&painted(&mut desk)?.cubes, id)?);
    desk.wait(500)?;
    desk.wait(100)?;
    let to = middle(of(&painted(&mut desk)?.cubes, id)?);
    assert!(to.0 > from.0 + 20., "переехал на клетку проверки: {from:?} → {to:?}");
    assert!(mid.0 > from.0 + 2. && mid.0 < to.0 - 2., "на середине пути: {from:?} {mid:?} {to:?}");
    assert!(mid.1 < from.1.min(to.1) - 8., "поднят над этажом: {from:?} {mid:?} {to:?}");
    assert!(!desk.scheme(|s| s.moving())?, "приехал — кадров больше нет");
    Ok(())
}
