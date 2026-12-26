//! «Расходы» и «Аккаунты»: черта недели, расход у потолков, список аккаунтов и слова о лимитах.
mod common;

use std::path::Path;

use anyhow::{Context as _, Result, ensure};
use bdvr::pace::{Limits, Span, Window};
use common::settings::{App, Pane};
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};

const PERSON: &str = r#"{"queue": {"parallel": 2}}"#;

/// Снятые `ago` минут назад неделя и 5 часов.
fn reading(home: &Path, dir: &str, ago: i64, week: f64, five: f64) -> Result<()> {
    let now = Timestamp::now();
    let window =
        |span, used, hours| Window { span, model: None, used, resets: now + SignedDuration::from_hours(hours) };
    let limits = Limits(vec![window(Span::Week, week, 50), window(Span::Session, five, 2)]);
    bdvr::config::remember_reading(home, &home.join(dir), now - SignedDuration::from_mins(ago), &limits)
}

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

#[test]
fn the_week_line_is_moved_with_the_arrows_and_the_mouse() -> Result<()> {
    let mut app = App::new("week", PERSON)?;
    reading(&app.home.0, ".claude", 4, 61., 42.)?;
    let mut pane = opened(&mut app, "Расходы")?;
    for words in ["Остановиться на 85% недели", "Осталось 24% недели до остановки", "Потрачено 61%", "Сброс "]
    {
        ensure!(says(&mut pane, words)?, "нет «{words}»: {:?}", pane.names()?);
    }
    pane.click("Черта остановки: 85%")?;
    // Щелчок по середине ставит черту туда.
    assert_eq!(app.person("queue.week_limit")?, json!(50));
    ensure!(says(&mut pane, "Черта пройдена")?);
    pane.key("right")?;
    pane.key("right")?;
    pane.key("left")?;
    pane.wait(100)?;
    assert_eq!(app.person("queue.week_limit")?, json!(51));
    pane.drag("Черта остановки: 51%", 0.51, 0.7)?;
    pane.wait(100)?;
    assert_eq!(app.person("queue.week_limit")?, json!(70));
    ensure!(says(&mut pane, "Осталось 9% недели до остановки")?);
    Ok(())
}

#[test]
fn old_and_unread_limits_are_said_in_words() -> Result<()> {
    let mut app = App::new("stale", PERSON)?;
    let mut pane = opened(&mut app, "Расходы")?;
    ensure!(says(&mut pane, "Лимиты не прочитались")? && !says(&mut pane, "Потрачено")?);
    // Папки `~/.claude` в доме нет, поэтому claude здесь не спрашивают.
    reading(&app.home.0, ".claude", 90, 61., 42.)?;
    pane.wait(2100)?;
    ensure!(says(&mut pane, "Лимиты не прочитались")?, "{:?}", pane.names()?);
    ensure!(says(&mut pane, "Было 61% — снято 1 ч назад")? && !says(&mut pane, "Осталось")?);
    pane.click("Аккаунты")?;
    pane.wait(400)?;
    ensure!(says(&mut pane, "Лимиты не прочитались")? && says(&mut pane, "прежние, сняты 1 ч назад")?);
    Ok(())
}

#[test]
fn every_cap_says_what_is_spent() -> Result<()> {
    let mut app = App::new("caps", PERSON)?;
    let mut pane = opened(&mut app, "Расходы")?;
    for words in ["Задач в работе нет", "Багов в работе нет", "Запусков ещё не было", "Сегодня: $0"]
    {
        ensure!(says(&mut pane, words)?, "нет «{words}»: {:?}", pane.names()?);
    }
    Ok(())
}

#[test]
fn accounts_are_added_chosen_and_unlisted_and_the_folder_stays() -> Result<()> {
    let mut app = App::new("accounts", PERSON)?;
    let home = app.home.0.clone();
    std::fs::create_dir_all(home.join(".claude-work"))?;
    std::fs::write(home.join(".claude-work/kept"), "x")?;
    reading(&home, ".claude", 4, 61., 42.)?;
    reading(&home, ".claude-work", 4, 18., 0.)?;
    let mut pane = opened(&mut app, "Аккаунты")?;
    ensure!(pane.has("main, Неделя: 61%")? && !says(&mut pane, "work")?, "{:?}", pane.names()?);

    let window = app.window().context("окно настроек")?;
    let dir = home.join(".claude-work");
    app.main.update(|cx| window.update(cx, |this, _, cx| this.add_account(dir.clone(), cx)))?;
    pane.wait(100)?;
    assert_eq!(app.person("accounts")?, json!([{"name": "work", "dir": "~/.claude-work"}]));
    for words in ["work, Неделя: 18%", "work, 5 часов: 0%", "снято 4 мин назад", "сброс: "]
    {
        ensure!(says(&mut pane, words)?, "нет «{words}»: {:?}", pane.names()?);
    }
    ensure!(!pane.has("Убрать аккаунт main из списка")?);

    app.main.update(|cx| window.update(cx, |this, _, cx| this.add_account(dir.clone(), cx)))?;
    pane.wait(100)?;
    ensure!(says(&mut pane, "уже в списке")?, "{:?}", pane.names()?);

    pane.click("Аккаунт очереди: work")?;
    pane.wait(100)?;
    assert_eq!(app.person("queue.account")?, json!("work"));

    pane.click("Убрать аккаунт work из списка")?;
    pane.wait(100)?;
    assert_eq!(app.person("accounts")?, Value::Null);
    assert_eq!(app.person("queue.account")?, Value::Null);
    ensure!(!pane.has("Аккаунт очереди: work")? && dir.join("kept").exists(), "папка на месте");
    Ok(())
}

#[test]
fn in_a_window_480_high_the_last_rows_are_reached_by_scrolling() -> Result<()> {
    let mut app = App::new("low-money", PERSON)?;
    reading(&app.home.0, ".claude", 4, 61., 42.)?;
    let mut pane = opened(&mut app, "Расходы")?;
    pane.resize(760., 480.)?;
    let last = "Тратить неделю равномерно";
    let below = |pane: &mut Pane| -> Result<bool> {
        let nodes = pane.nodes()?;
        let found = nodes.iter().find(|n| n.name == last).context("нет переключателя")?;
        Ok(found.bounds.is_none_or(|b| f32::from(b.bottom()) > 480.))
    };
    ensure!(below(&mut pane)?);
    for _ in 0..6 {
        pane.key("down")?;
        pane.settle()?;
    }
    ensure!(!below(&mut pane)?, "{:?}", pane.nodes()?);
    Ok(())
}
