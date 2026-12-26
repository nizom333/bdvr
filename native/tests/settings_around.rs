//! «Уведомления», «Терминал» и «Уборка»: проверочное уведомление, новая клавиша и расписания.
mod common;

use anyhow::{Result, ensure};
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
