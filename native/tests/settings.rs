//! Окно настроек: открывается одно, пишет туда же, куда `bdvr config set`, и с теми же отказами.
mod common;

use anyhow::{Context as _, Result, ensure};
use bdvr_native::parts::Icon;
use bdvr_native::settings::{Control, Group, Row, Section, Side, When};
use common::settings::{App, Home, Pane};
use serde_json::{Value, json};

const TWO: &str = r#"{"queue": {"parallel": 2}, "mine": 1}"#;

const fn row(key: &'static str, title: &'static str, control: Control) -> Row {
    Row {
        key, title, hint: "Подсказка", why: "Пояснение.", when: When::Now, glyph: Icon::Queue, control
    }
}

/// Виды строк, которых в «Порядке» нет, и второй раздел для поиска.
const TRIAL: &[Section] = &[
    Section {
        name: "Пробный",
        about: "О пробном.",
        glyph: Icon::Queue,
        side: Side::Program,
        groups: &[Group {
            title: "",
            rows: &[
                row("queue.cap", "Потолок", Control::Step { by: 5, from: 20, unit: "$" }),
                row("queue.prompt", "Поручение", Control::Text("/implement {id}")),
                row("session.keep_plugins", "Плагины", Control::Words("имя")),
                row("review.enabled", "Ревью", Control::Switch),
                row("queue.call_command", "Звонок", Control::Text("программа")),
            ],
        }],
    },
    Section {
        name: "Второй",
        about: "О втором.",
        glyph: Icon::Robot,
        side: Side::Around,
        groups: &[Group { title: "", rows: &[row("rate.model", "Оценщик", Control::Select(&[]))] }],
    },
];

fn opened(name: &str) -> Result<(App, Pane)> {
    let mut app = App::new(name, TWO)?;
    app.main.key("cmd-,")?;
    let pane = app.settings()?;
    Ok((app, pane))
}

fn trial(name: &str, person: &str) -> Result<(App, Pane)> {
    let mut app = App::new(name, person)?;
    let pane = app.open_with(TRIAL)?;
    Ok((app, pane))
}

/// Есть ли на экране названное так, что в нём встречается `part`.
fn says(pane: &mut Pane, part: &str) -> Result<bool> {
    Ok(pane.names()?.iter().any(|n| n.contains(part)))
}

#[test]
fn the_key_and_the_line_on_the_left_open_one_window_and_escape_or_command_w_close_it() -> Result<()> {
    let mut app = App::new("open", TWO)?;
    app.main.click("Настройки")?;
    let mut pane = app.settings()?;
    let first = app.window();
    app.main.key("cmd-,")?;
    app.settings()?;
    ensure!(app.window() == first, "второй раз — то же окно");
    assert_eq!(app.main.update(|cx| cx.windows().len()), 2);

    pane.key("escape")?;
    ensure!(app.window().is_none(), "Esc закрывает");
    app.main.key("cmd-,")?;
    app.settings()?.key("cmd-w")?;
    ensure!(app.window().is_none(), "⌘W закрывает");
    ensure!(app.main.has("Настройки")?, "главное окно живёт дальше");
    Ok(())
}

#[test]
fn a_change_is_written_at_once_marked_and_can_be_taken_back() -> Result<()> {
    let (app, mut pane) = opened("write")?;
    ensure!(pane.has("Задач сразу, 2")?, "{:?}", pane.names()?);
    pane.click("Задач сразу: 3")?;
    assert_eq!(app.person("queue.parallel")?, json!(3));
    assert_eq!(app.person("mine")?, json!(1), "остальное в файле цело");
    ensure!(!app.home.project().exists(), "файл проекта не тронут");
    ensure!(pane.has("Все проекты, 3")?, "внизу — откуда значение");
    pane.click("Скопировать команду")?;
    let copied = pane.update(|cx| cx.read_from_clipboard().and_then(|c| c.text()));
    assert_eq!(copied.as_deref(), Some("bdvr config set queue.parallel 3"));

    pane.click("Вернуть: 1, Задач сразу")?;
    assert_eq!(app.person("queue.parallel")?, Value::Null);
    ensure!(pane.has("Задач сразу, 1")? && !says(&mut pane, "Вернуть")?, "{:?}", pane.names()?);

    pane.click("Спрашивать перед каждой задачей")?;
    assert_eq!(app.person("queue.ask")?, json!(true));
    Ok(())
}

#[test]
fn quick_presses_leave_the_last_one_and_a_closed_window_still_writes_it() -> Result<()> {
    let (mut app, mut pane) = opened("quick")?;
    for value in ["1", "3", "1", "3"] {
        pane.click(&format!("Задач сразу: {value}"))?;
    }
    pane.key("cmd-w")?;
    app.main.settle()?;
    assert_eq!(app.person("queue.parallel")?, json!(3));
    Ok(())
}

#[test]
fn one_project_has_its_own_file_and_all_projects_say_so() -> Result<()> {
    let (app, mut pane) = opened("scope")?;
    pane.click("Только shop")?;
    pane.click("Задач сразу: 3")?;
    assert_eq!((app.project("queue.parallel")?, app.person("queue.parallel")?), (json!(3), json!(2)));
    ensure!(pane.has("Вернуть: 2, Задач сразу")?, "возвращается к общему");
    pane.click("Все проекты")?;
    ensure!(pane.has("Задач сразу, 2")?, "у всех своё значение");
    ensure!(pane.has("Только shop, 3")?, "видно, что у проекта другое");
    Ok(())
}

#[test]
fn a_value_changed_in_the_terminal_shows_up_by_itself() -> Result<()> {
    let (app, mut pane) = opened("terminal")?;
    std::fs::write(app.home.person(), r#"{"queue": {"parallel": 3}}"#)?;
    pane.wait(2100)?;
    ensure!(pane.has("Задач сразу, 3")?, "{:?}", pane.names()?);
    Ok(())
}

#[test]
fn the_window_follows_the_project_it_was_asked_from() -> Result<()> {
    let (mut app, mut pane) = opened("follow")?;
    let other = Home::new("follow-other", r#"{"queue": {"parallel": 3}}"#)?;
    app.stand(other.place())?;
    pane.settle()?;
    ensure!(pane.has("Задач сразу, 3")?, "{:?}", pane.names()?);
    Ok(())
}

#[test]
fn steps_go_by_the_row_and_words_are_added_and_removed() -> Result<()> {
    let (app, mut pane) = trial("kinds", "{}")?;
    pane.click("Больше: Потолок")?;
    assert_eq!(app.person("queue.cap")?.as_f64(), Some(45.), "умолчание 40 и один шаг");
    pane.click("Меньше: Потолок")?;
    pane.click("Меньше: Потолок")?;
    assert_eq!(app.person("queue.cap")?.as_f64(), Some(35.));

    pane.click("Плагины: добавить")?;
    pane.type_text("one")?;
    pane.key("enter")?;
    pane.settle()?;
    pane.type_text("two")?;
    pane.key("enter")?;
    pane.settle()?;
    assert_eq!(app.person("session.keep_plugins")?, json!("one,two"));
    pane.click("Убрать one")?;
    assert_eq!(app.person("session.keep_plugins")?, json!("two"));
    pane.click("Убрать two")?;
    assert_eq!(app.person("session.keep_plugins")?, Value::Null);
    Ok(())
}

#[test]
fn a_refused_text_is_explained_and_the_previous_one_comes_back() -> Result<()> {
    let (app, mut pane) = trial("refused", r#"{"queue": {"prompt": "/go {id}"}}"#)?;
    pane.click("Поручение")?;
    pane.key("cmd-a")?;
    pane.type_text("нет задачи")?;
    pane.key("enter")?;
    pane.settle()?;
    assert_eq!(app.person("queue.prompt")?, json!("/go {id}"));
    let alert = pane.nodes()?.into_iter().find(|n| n.role == "Alert").context("отказ не назван")?;
    ensure!(alert.name.contains("не подходит") && !alert.name.contains("queue.prompt"), "{}", alert.name);

    pane.click("Поручение")?;
    pane.key("cmd-a")?;
    pane.type_text("/do {id}")?;
    // Ушли из поля — набранное записано и без Enter.
    pane.click("Пробный")?;
    assert_eq!(app.person("queue.prompt")?, json!("/do {id}"));

    // Набранное и брошенное по Esc не пишется, а окно остаётся.
    pane.click("Поручение")?;
    pane.type_text("лишнее")?;
    pane.key("escape")?;
    pane.settle()?;
    assert_eq!(app.person("queue.prompt")?, json!("/do {id}"));
    Ok(())
}

#[test]
fn weaker_checks_are_asked_about_and_a_personal_setting_is_not_the_projects() -> Result<()> {
    let (app, mut pane) = trial("weak", r#"{"review": {"enabled": true}}"#)?;
    pane.click("Ревью")?;
    assert_eq!(app.person("review.enabled")?, json!(true), "без согласия не записано");
    pane.click("Оставить как было")?;
    ensure!(!pane.has("Ослабить")?, "вопрос убран");
    pane.click("Ревью")?;
    pane.click("Ослабить")?;
    assert_eq!(app.person("review.enabled")?, json!(false));

    pane.click("Вернуть: да, Ревью")?;
    pane.click("Только shop")?;
    ensure!(!pane.has("Ревью")?, "ревью и так самое строгое: переключателя у проекта нет");
    ensure!(!pane.names()?.iter().any(|n| n == "Звонок"), "поля нет: личное проект не меняет");
    ensure!(pane.has("Только shop, не задано")? || pane.has("Только shop, не бывает")?, "{:?}", pane.names()?);
    Ok(())
}

#[test]
fn search_finds_by_title_words_and_key_and_opens_the_row() -> Result<()> {
    let (_app, mut pane) = trial("search", "{}")?;
    pane.key("cmd-f")?;
    pane.type_text("rate.mo")?;
    ensure!(says(&mut pane, "Оценщик, ")? && !says(&mut pane, "Потолок, ")?, "{:?}", pane.names()?);
    pane.key("enter")?;
    pane.settle()?;
    let nodes = pane.nodes()?;
    let on = |name: &str| nodes.iter().any(|n| n.name.starts_with(name) && n.selected == Some(true));
    ensure!(on("Второй") && on("Оценщик, "), "открыт раздел и выбрана строка: {nodes:?}");

    pane.key("cmd-f")?;
    pane.type_text("такого нет")?;
    ensure!(!says(&mut pane, "Потолок, ")? && !says(&mut pane, "Оценщик, ")?);
    // Esc сначала убирает поиск, а окно остаётся.
    pane.key("escape")?;
    pane.settle()?;
    ensure!(says(&mut pane, "Оценщик, ")?);
    Ok(())
}

#[test]
fn the_list_offers_models_and_a_name_of_ones_own() -> Result<()> {
    let (app, mut pane) = opened("models")?;
    pane.click("Модель оценщика: sonnet")?;
    // Меню ведут с клавиатуры: первая буква и Enter.
    pane.type_text("h")?;
    pane.key("enter")?;
    pane.wait(400)?;
    assert_eq!(app.person("rate.model")?, json!("haiku"));
    pane.click("Модель оценщика: haiku")?;
    pane.type_text("с")?;
    pane.key("enter")?;
    pane.wait(400)?;
    assert_eq!(pane.focused()?.as_deref(), Some("Модель оценщика"));
    pane.type_text("claude-opus-5-6")?;
    pane.key("enter")?;
    pane.settle()?;
    assert_eq!(app.person("rate.model")?, json!("claude-opus-5-6"));
    Ok(())
}

#[test]
fn in_a_low_window_the_arrows_bring_the_last_row_into_view() -> Result<()> {
    let (_app, mut pane) = opened("low")?;
    pane.resize(760., 480.)?;
    for _ in 0..5 {
        pane.key("down")?;
        pane.settle()?;
    }
    let nodes = pane.nodes()?;
    let last = nodes.iter().find(|n| n.name.starts_with("Модель оценщика, ")).and_then(|n| n.bounds);
    let last = last.context("последней строки нет")?;
    let foot = nodes.iter().find(|n| n.name == "Умолчание, sonnet").and_then(|n| n.bounds).context("внизу не о ней")?;
    ensure!(last.bottom() <= foot.top(), "строка под пояснением: {last:?}, {foot:?}");
    Ok(())
}

#[test]
fn tab_reaches_every_control_and_each_is_named() -> Result<()> {
    let (_app, mut pane) = opened("tab")?;
    let mut path = Vec::new();
    for _ in 0..30 {
        pane.key("tab")?;
        pane.settle()?;
        path.push(pane.focused()?.context("остановка без имени")?);
    }
    for wanted in ["Найти настройку", "Порядок", "Только shop", "Задач сразу: 3", "Скопировать команду"]
    {
        ensure!(path.iter().any(|at| at == wanted), "не дойти до «{wanted}»: {path:?}");
    }
    Ok(())
}
