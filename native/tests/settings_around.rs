//! «Уведомления», «Терминал» и «Уборка»: проверочное уведомление, новая клавиша и расписания.
mod common;

use anyhow::{Context as _, Result, ensure};
use bdvr_native::state::Place;
use common::settings::{App, Pane};
use serde_json::{Value, json};

fn opened(app: &mut App, section: &str) -> Result<Pane> {
    app.main.key("cmd-,")?;
    let mut pane = app.settings()?;
    pane.click(section)?;
    // Раздел сменяется переходом: его надо переждать.
    pane.wait(400)?;
    Ok(pane)
}

fn says(pane: &mut Pane, part: &str) -> Result<bool> {
    Ok(pane.names()?.iter().any(|n| n.contains(part)))
}

#[cfg(unix)]
#[test]
fn the_test_notification_goes_out_and_a_failed_command_is_said() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut app = App::new("notify", r#"{"queue": {"call_command": "~/call"}}"#)?;
    let home = app.home.0.clone();
    let script = |name: &str, code: u8| -> Result<String> {
        let at = home.join(name);
        std::fs::write(&at, format!("#!/bin/sh\necho \"$2\" >> '{}.got'\nexit {code}\n", at.display()))?;
        std::fs::set_permissions(&at, std::fs::Permissions::from_mode(0o755))?;
        Ok(at.display().to_string())
    };
    script("call", 0)?;
    let system = script("system", 0)?;
    let mut pane = opened(&mut app, "Уведомления")?;
    let window = app.window().expect("окно настроек");
    app.main.update(|cx| window.update(cx, |this, _, cx| this.notify_with(system, cx)))?;
    ensure!(says(&mut pane, "~/call \"bdvr\"")?, "{:?}", pane.names()?);
    pane.click("Прислать проверочное")?;
    pane.wait(100)?;
    ensure!(says(&mut pane, "Отправлено.")?, "{:?}", pane.names()?);
    assert_eq!(std::fs::read_to_string(home.join("call.got"))?, "shop: проверочное уведомление\n");

    script("call", 3)?;
    pane.click("Прислать проверочное")?;
    pane.wait(100)?;
    ensure!(says(&mut pane, "Не отправлено: queue.call_command: ")? && says(&mut pane, "с кодом 3")?);
    Ok(())
}

#[test]
fn a_key_is_changed_by_pressing_the_new_one() -> Result<()> {
    let mut app = App::new("keys", "{}")?;
    let mut pane = opened(&mut app, "Терминал")?;
    // Клавиши ниже сгиба: в низком окне щелчок попал бы в подвал.
    pane.resize(900., 960.)?;
    pane.click("Пауза очереди: клавиша p")?;
    pane.key("m")?;
    pane.wait(100)?;
    assert_eq!(app.person("keys.pause")?, json!("m"));

    for (pressed, said) in [
        ("a", "клавиша «a» занята: «"),
        ("j", "служебная"),
        ("enter", "это служебная клавиша"),
        ("tab", "это служебная клавиша"),
    ] {
        pane.click("Пауза очереди: клавиша m")?;
        pane.key(pressed)?;
        pane.wait(100)?;
        ensure!(says(&mut pane, said)?, "{pressed}: {:?}", pane.names()?);
        assert_eq!(app.person("keys.pause")?, json!("m"), "{pressed}");
    }
    // Esc оставляет клавишу и окно не закрывает.
    pane.click("Пауза очереди: клавиша m")?;
    pane.key("escape")?;
    ensure!(app.window().is_some() && says(&mut pane, "Пауза очереди: клавиша m")?);
    Ok(())
}

#[test]
fn a_theme_is_picked_and_the_width_goes_back_to_fitting() -> Result<()> {
    let mut app = App::new("theme", r#"{"ui": {"list_width": 25}}"#)?;
    let mut pane = opened(&mut app, "Терминал")?;
    pane.click("Тема: gruvbox")?;
    pane.wait(100)?;
    assert_eq!(app.person("ui.theme")?, json!("gruvbox"));
    ensure!(says(&mut pane, "Вид экрана: gruvbox")?);
    pane.click("Меньше: Ширина списка")?;
    pane.wait(100)?;
    assert_eq!(app.person("ui.list_width")?, json!(20));
    pane.click("Меньше: Ширина списка")?;
    pane.wait(100)?;
    assert_eq!(app.person("ui.list_width")?, Value::Null);
    ensure!(says(&mut pane, "Ширина списка, по месту")?, "{:?}", pane.names()?);
    Ok(())
}

#[test]
fn schedules_and_keeping_are_set_with_the_buttons() -> Result<()> {
    let mut app = App::new("clean", "{}")?;
    let mut pane = opened(&mut app, "Уборка")?;
    ensure!(says(&mut pane, "Искать плохие места в коде, никогда")?, "{:?}", pane.names()?);
    pane.click("Больше: Искать плохие места в коде")?;
    pane.wait(100)?;
    pane.click("Больше: Разбирать ошибки")?;
    pane.click("Меньше: Хранить журналы очереди")?;
    pane.wait(100)?;
    assert_eq!(app.person("retro.every")?, json!(1));
    assert_eq!(app.person("queue.log_days")?, json!(25));
    ensure!(says(&mut pane, "Искать плохие места в коде, каждый эпик")?, "{:?}", pane.names()?);
    let place = app.home.place();
    assert_eq!(bdvr_desk::settings::facts(&place.home, &place.project).every, Some([1, 0]));
    Ok(())
}

/// Главное окно переходит в соседний проект; окно настроек идёт за ним.
fn elsewhere(app: &mut App) -> Result<impl FnOnce(&mut gpui::Window, &mut gpui::App) + use<>> {
    let other = Place { project: app.home.0.join("other"), ..app.home.place() };
    std::fs::create_dir_all(&other.project)?;
    let state = app.state();
    Ok(move |_: &mut gpui::Window, cx: &mut gpui::App| {
        state.update(cx, |state, cx| {
            state.moved(std::sync::mpsc::channel().0, other);
            cx.notify();
        })
    })
}

/// Папку проекта подменяет файл: ни одна программа в ней уже не запустится, и платного не случится.
fn broken(app: &App) -> Result<()> {
    let project = app.home.place().project;
    std::fs::remove_dir_all(&project)?;
    std::fs::write(project, "")?;
    Ok(())
}

#[cfg(unix)]
#[test]
fn an_answer_about_the_former_project_is_not_said_in_the_new_one() -> Result<()> {
    // Замер: отказ остался бы в разделе соседнего проекта.
    let mut app = App::new("late-measure", "{}")?;
    let mut pane = opened(&mut app, "Сессия")?;
    broken(&app)?;
    let button = pane.names()?.into_iter().find(|n| n.starts_with("Замерить")).context("нет замера")?;
    let switch = elsewhere(&mut app)?;
    let said = pane.click_then(&button, switch).and_then(|()| pane.settle()).and_then(|()| pane.names())?;
    ensure!(!said.iter().any(|n| n.contains("не запуск") || n.contains("ot a directory")), "{said:?}");

    // Проверочное уведомление.
    let mut app = App::new("late-notify", r#"{"queue": {"call_command": "/nowhere/call"}}"#)?;
    let mut pane = opened(&mut app, "Уведомления")?;
    let window = app.window().context("окно настроек")?;
    app.main.update(|cx| window.update(cx, |this, _, cx| this.notify_with("/nowhere/system".into(), cx)))?;
    let switch = elsewhere(&mut app)?;
    pane.click_then("Прислать проверочное", switch)?;
    pane.settle()?;
    ensure!(!says(&mut pane, "Не отправлено")? && !says(&mut pane, "Отправлено.")?, "{:?}", pane.names()?);

    // Починка из проверки проекта.
    let mut app = App::new("late-cure", "{}")?;
    let mut pane = opened(&mut app, "Проект")?;
    pane.wait(1000)?;
    let place = pane.names()?.into_iter().find(|n| n.starts_with("Поставить: ")).context("ставить нечего")?;
    std::fs::write(app.home.0.join("shop/.claude"), "")?;
    let switch = elsewhere(&mut app)?;
    pane.click_then(&place, switch)?;
    pane.settle()?;
    ensure!(!says(&mut pane, "ot a directory")? && !says(&mut pane, "File exists")?, "{:?}", pane.names()?);

    // Платная сессия.
    let mut app = App::new("late-session", "{}")?;
    let mut pane = opened(&mut app, "Проект")?;
    pane.wait(1000)?;
    pane.click("Исправить всё одной сессией, до $3")?;
    broken(&app)?;
    let switch = elsewhere(&mut app)?;
    pane.click_then("Запустить", switch)?;
    pane.settle()?;
    ensure!(!says(&mut pane, "не запуст")? && !says(&mut pane, "исправлять нечего")?, "{:?}", pane.names()?);
    Ok(())
}
