//! Меню программы, клавиши и отмена: всё берётся из одной таблицы команд.
#![cfg(target_os = "macos")]

mod common;

use std::collections::HashSet;

use anyhow::{Context as _, Result, ensure};
use bdvr_native::commands::{self, MENUS, Run};
use bdvr_native::keys;
use bdvr_native::parts::Place;
use bdvr_native::state::{Pane, Room};
use common::settings::App;
use common::{Desk, Real, Screen, over, real};
use gpui::{Keystroke, OperatingSystem, OwnedMenuItem, point, px};
use serde_json::json;

/// Строка меню, как её получила система: название, доступна ли, с галочкой ли.
type Line = (String, bool, bool);

fn flat(items: Vec<OwnedMenuItem>, into: &mut Vec<Line>) {
    for item in items {
        match item {
            OwnedMenuItem::Submenu(menu) => flat(menu.items, into),
            OwnedMenuItem::Action { name, checked, disabled, .. } => into.push((name, !disabled, checked)),
            _ => {}
        }
    }
}

fn bar(cx: &mut gpui::App) -> Vec<(String, Vec<Line>)> {
    let menus = cx.get_menus().unwrap_or_default().into_iter();
    menus
        .map(|menu| {
            let mut lines = Vec::new();
            flat(menu.items, &mut lines);
            (menu.name.to_string(), lines)
        })
        .collect()
}

fn open(name: &str) -> Result<Desk> {
    let mut desk = Desk::open(Screen::read(name)?, false, (1440, 900))?;
    desk.update(commands::install);
    desk.activate()?;
    Ok(desk)
}

fn line(desk: &mut Desk, name: &str) -> Result<Line> {
    let all: Vec<Line> = desk.update(bar).into_iter().flat_map(|m| m.1).collect();
    all.iter().find(|l| l.0 == name).cloned().with_context(|| format!("нет «{name}»: {all:?}"))
}

fn ready(desk: &mut Desk, name: &str) -> Result<bool> {
    Ok(line(desk, name)?.1)
}

/// Выбирает команду в меню.
fn choose(desk: &mut Desk, id: &'static str) -> Result<()> {
    desk.update(|cx| cx.dispatch_action(&Run(id)));
    desk.settle()
}

fn go(desk: &mut Desk, room: Room) -> Result<()> {
    let state = desk.shared()?.state;
    desk.update(|cx| {
        state.update(cx, |state, cx| {
            state.go_to(room);
            cx.notify();
        })
    });
    desk.settle()
}

fn labels(real: &Real) -> Result<Vec<Vec<String>>> {
    Ok(real.door.list()?.into_iter().map(|t| t.labels).collect())
}

fn statuses(real: &Real) -> Result<Vec<String>> {
    Ok(real.door.list()?.into_iter().map(|t| format!("{:?}", t.status)).collect())
}

#[test]
fn every_command_is_described_once_and_has_its_own_keys() -> Result<()> {
    let mut ids = HashSet::new();
    for command in commands::all() {
        assert!(ids.insert(command.id), "дважды: {}", command.id);
    }
    // На Windows вместо ⌘ — Ctrl, и разные на Mac клавиши могли бы совпасть.
    for os in [OperatingSystem::Mac, OperatingSystem::Windows] {
        let mut taken = HashSet::new();
        for command in commands::all().filter(|c| !c.keys.is_empty()) {
            let keys = Keystroke::parse_with_os(command.keys, os)?;
            assert!(taken.insert((keys.modifiers, keys.key)), "клавиши заняты: {}", command.keys);
        }
    }
    Ok(())
}

#[test]
fn the_bar_has_the_menus_of_the_program_in_order() -> Result<()> {
    let mut desk = open("Main")?;
    let names: Vec<String> = desk.update(bar).into_iter().map(|m| m.0).collect();
    assert_eq!(names, ["bdvr", "Файл", "Правка", "Вид", "Очередь", "Задача", "Git", "Окно", "Справка"]);
    Ok(())
}

#[test]
fn a_name_follows_the_state_and_what_cannot_be_done_now_is_grey() -> Result<()> {
    let mut desk = open("Main")?;
    ensure!(ready(&mut desk, "Поставить на паузу")?);
    ensure!(!ready(&mut desk, "Отменить")?, "отменять ещё нечего");
    ensure!(!ready(&mut desk, "Сессия на весь экран")?, "сессия не открыта");
    ensure!(line(&mut desk, "Схема")?.2, "показана схема");
    choose(&mut desk, "side")?;
    ensure!(ready(&mut desk, "Показать боковую панель")?);
    choose(&mut desk, "list")?;
    ensure!(line(&mut desk, "Список")?.2 && !line(&mut desk, "Схема")?.2);

    let state = desk.shared()?.state;
    let mut view = desk.update(|cx| state.read(cx).view().cloned()).context("нет доски")?;
    view.paused = true;
    desk.show(view)?;
    ensure!(ready(&mut desk, "Продолжить")?);
    ensure!(line(&mut desk, "Поставить на паузу").is_err(), "одно из двух названий");
    Ok(())
}

#[test]
fn nothing_under_an_open_sheet_is_done_from_the_menu() -> Result<()> {
    let mut desk = open("Main")?;
    let (shared, window) = (desk.shared()?, desk.window());
    let sheet = Place::Sheet(point(px(100.), px(100.)));
    desk.update(|cx| window.update(cx, |_, window, cx| over(&shared, sheet, window, cx)))?;
    desk.wait(400)?;
    for name in ["Новая задача…", "Поставить на паузу", "Список", "Закрыть окно", "По шагам"]
    {
        ensure!(!ready(&mut desk, name)?, "{name}");
    }
    ensure!(ready(&mut desk, "Завершить bdvr")?);
    // Меню могло не успеть посереть.
    choose(&mut desk, "list")?;
    let state = desk.shared()?.state;
    assert_eq!(desk.update(|cx| state.read(cx).pane()), Pane::Scheme);
    Ok(())
}

#[test]
fn a_mode_and_putting_off_are_taken_back_and_done_again() -> Result<()> {
    let mut desk = open("Tasks")?;
    let (real, _) = real(&mut desk, "undo")?;
    let first = vec![real.ids[0].clone()];
    desk.choose(&first)?;
    let was = labels(&real)?;
    choose(&mut desk, "step")?;
    let stepped = labels(&real)?;
    assert_ne!(stepped, was);
    ensure!(ready(&mut desk, "Отменить: режим задачи pay.3")?, "{:?}", desk.update(bar));
    choose(&mut desk, "defer")?;
    assert_eq!(statuses(&real)?, ["Deferred", "Open"]);

    desk.key("cmd-z")?;
    assert_eq!(statuses(&real)?, ["Open", "Open"]);
    ensure!(ready(&mut desk, "Повторить: отложить задачу pay.3")?);
    desk.key("cmd-z")?;
    assert_ne!(labels(&real)?, stepped);
    ensure!(!ready(&mut desk, "Отменить")?, "больше нечего");

    desk.key("cmd-shift-z")?;
    assert_eq!(labels(&real)?, stepped);
    desk.key("cmd-shift-z")?;
    assert_eq!(statuses(&real)?, ["Deferred", "Open"]);
    ensure!(!ready(&mut desk, "Повторить")?);

    // После нового действия отменённое уже не повторить.
    desk.key("cmd-z")?;
    choose(&mut desk, "auto")?;
    ensure!(!ready(&mut desk, "Повторить")?);
    Ok(())
}

#[test]
fn in_a_field_undo_edits_the_text_and_not_the_tasks() -> Result<()> {
    let mut desk = open("Tasks")?;
    let (real, _) = real(&mut desk, "field")?;
    desk.choose(&[real.ids[0].clone()])?;
    choose(&mut desk, "defer")?;
    assert_eq!(statuses(&real)?, ["Deferred", "Open"]);
    choose(&mut desk, "find")?;
    // Такого нет ни в одной задаче: пустой список и есть набранный текст.
    desk.type_text("яяя")?;
    let nothing = |desk: &mut Desk| desk.tasks(|t, cx| t.shown(cx).is_empty());
    ensure!(nothing(&mut desk)?);
    ensure!(ready(&mut desk, "Отменить")?, "в поле — просто «Отменить»");
    desk.key("cmd-z")?;
    ensure!(!nothing(&mut desk)?);
    // Из меню — то же, что с клавиатуры.
    choose(&mut desk, "redo")?;
    ensure!(nothing(&mut desk)?);
    assert_eq!(statuses(&real)?, ["Deferred", "Open"], "задача отложена, как и была");
    Ok(())
}

#[test]
fn a_setting_is_taken_back_from_either_window() -> Result<()> {
    let mut app = App::new("undo-set", r#"{"queue": {"parallel": 2}}"#)?;
    app.main.update(commands::install);
    app.main.key("cmd-,")?;
    let mut pane = app.settings()?;
    pane.click("Задач сразу: 3")?;
    assert_eq!(app.person("queue.parallel")?, json!(3));
    pane.key("cmd-z")?;
    pane.settle()?;
    assert_eq!(app.person("queue.parallel")?, json!(2));
    ensure!(pane.has("Все проекты, 2")?, "{:?}", pane.names()?);
    app.main.key("cmd-shift-z")?;
    app.main.settle()?;
    assert_eq!(app.person("queue.parallel")?, json!(3));
    Ok(())
}

#[test]
fn command_slash_opens_the_list_of_keys_and_escape_closes_it() -> Result<()> {
    let mut desk = open("Main")?;
    desk.key("cmd-/")?;
    let window = desk.update(keys::window).context("окно не открылось")?;
    let columns = desk.update(|cx| window.read(cx).map(|keys| keys.columns().to_vec()))?;
    let sections: Vec<_> = columns.into_iter().flatten().collect();
    let names: Vec<&str> = sections.iter().map(|s| s.name).collect();
    assert_eq!(names, ["bdvr", "Файл", "Правка", "Вид", "Очередь", "Задача", "Окно", "Справка", "В списке задач"]);
    let shown: Vec<(&str, &str)> = sections.iter().flat_map(|s| &s.rows).map(|r| (r.0, r.1.as_str())).collect();
    for row in [
        ("Новая задача…", "⌘N"),
        ("Срочный баг…", "⇧⌘N"),
        ("Скрыть остальные", "⌥⌘H"),
        ("Убрать из очереди", "⌘⌫"),
        ("Взять следующей", "⌥⌘↑"),
        ("Скрыть боковую панель", "⌃⌘S"),
        ("Сочетания клавиш", "⌘/"),
    ] {
        ensure!(shown.contains(&row), "нет {row:?}: {shown:?}");
    }
    let known = MENUS.len() + commands::all().filter(|c| !c.keys.is_empty()).count();
    assert_eq!(shown.len() + MENUS.len(), known + 4, "все команды с клавишами и четыре клавиши списка");

    desk.key("cmd-/")?;
    assert_eq!(desk.update(keys::window), Some(window), "окно одно");
    desk.key_in(window.into(), "escape")?;
    ensure!(desk.update(keys::window).is_none(), "Esc закрывает");
    Ok(())
}

#[test]
fn a_finished_task_has_no_mode_to_change() -> Result<()> {
    let mut desk = open("Tasks")?;
    go(&mut desk, Room::Tasks)?;
    let done = desk.shared()?.state;
    let done = desk.update(|cx| done.read(cx).view().and_then(|v| v.done.first().map(|r| r.id.clone())));
    let done = done.context("на образце есть сделанное")?;
    desk.choose(&[done])?;
    ensure!(!ready(&mut desk, "По шагам")?);
    ensure!(ready(&mut desk, "Скопировать номер задачи")?);
    Ok(())
}
