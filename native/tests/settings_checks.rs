//! Разделы «Проверка» и «Ревью»: скрипт запускается только по нажатию, а проект ревью не ослабляет.
mod common;

use std::time::{Duration, Instant};

use anyhow::{Result, ensure};
use common::settings::{App, Pane, commit};

fn opened(name: &str, section: &str, check: Option<&str>) -> Result<(App, Pane)> {
    let mut app = App::new(name, "{}")?;
    if let Some(check) = check {
        std::fs::write(app.home.0.join("shop/.bdvr/check"), check)?;
        commit(&app.home.0.join("shop"))?;
    }
    app.main.key("cmd-,")?;
    let mut pane = app.settings()?;
    pane.resize(900., 1200.)?;
    pane.click(section)?;
    pane.wait(400)?;
    Ok((app, pane))
}

/// Проверка идёт в своём потоке, а окно узнаёт о ней при перечитывании раз в две секунды.
fn until(pane: &mut Pane, name: &str) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !pane.has(name)? {
        ensure!(Instant::now() < deadline, "не дождались «{name}»: {:?}", pane.names()?);
        std::thread::sleep(Duration::from_millis(100));
        pane.wait(2100)?;
    }
    Ok(())
}

#[test]
fn the_check_runs_only_when_pressed_shows_its_end_and_does_not_run_twice() -> Result<()> {
    let script = "#!/bin/sh\necho run >> runs\nsleep 1\necho boom\nexit 3\n";
    let (app, mut pane) = opened("check-run", "Проверка", Some(script))?;
    let runs = app.home.0.join("shop/runs");
    ensure!(pane.has(".bdvr/check")? && pane.has("закоммичен")?, "{:?}", pane.names()?);
    ensure!(!runs.exists(), "открытый раздел ничего не запускает");

    pane.click("Запустить сейчас")?;
    ensure!(pane.has("Идёт…")?, "{:?}", pane.names()?);
    pane.click("Идёт…")?;
    until(&mut pane, "Не прошла: код 3")?;
    ensure!(pane.has("boom")? && pane.has("Запустить сейчас")?, "{:?}", pane.names()?);
    assert_eq!(std::fs::read_to_string(&runs)?, "run\n");

    std::fs::write(app.home.0.join("shop/.bdvr/check"), "exit 0\n")?;
    until(&mut pane, "изменён, не закоммичен")?;
    pane.click("Запустить сейчас")?;
    until(&mut pane, "Прошла")?;
    Ok(())
}

#[test]
fn without_a_check_there_is_nothing_to_run_and_the_guarded_files_are_listed() -> Result<()> {
    let (app, mut pane) = opened("check-none", "Проверка", None)?;
    ensure!(!pane.has("Запустить сейчас")?, "{:?}", pane.names()?);
    ensure!(!pane.has("Переменные для сессии: добавить")?, "чужие списки не здесь");
    let guard = app.home.0.join("shop/.bdvr/guard");
    pane.click("Файлы под присмотром: добавить")?;
    pane.type_text("package.json")?;
    pane.key("enter")?;
    pane.settle()?;
    assert_eq!(std::fs::read_to_string(&guard)?, "package.json\n");
    pane.click("Убрать package.json")?;
    assert_eq!(std::fs::read_to_string(&guard)?, "");
    Ok(())
}

#[test]
fn one_project_cannot_make_the_review_or_the_merge_weaker() -> Result<()> {
    let (app, mut pane) = opened("review-weaker", "Ревью", None)?;
    pane.click("Только shop")?;
    pane.click("Кругов: 1")?;
    pane.click("Меньше: Больше 500 строк")?;
    pane.wait(400)?;
    ensure!(pane.has("Проект может это только усилить.")?, "{:?}", pane.names()?);
    ensure!(!app.home.project().exists(), "в проект не записано");

    pane.click("Усилие первого ревью: max")?;
    pane.wait(400)?;
    assert_eq!(app.project("review.effort")?, serde_json::json!("max"), "усилить можно");

    pane.click("Проверка")?;
    pane.wait(400)?;
    let names = pane.names()?;
    ensure!(!names.iter().any(|n| n == "Не ждать меня перед слиянием"), "переключателя у проекта нет: {names:?}");
    ensure!(names.iter().any(|n| n == "Не ждать меня перед слиянием, нет"), "значение видно: {names:?}");
    Ok(())
}
