//! Окно настроек: открывается одно, пишет туда же, куда `bdvr config set`, и с теми же отказами.
mod common;

use std::cell::Cell;
use std::rc::Rc;

use anyhow::{Context as _, Result, ensure};
use bdvr_native::commands;
use bdvr_native::parts::{Icon, Own, own};
use bdvr_native::settings::{Control, Group, Row, Section, Side, View, When};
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
            view: View::Rows,
            rows: &[
                row("queue.cap", "Потолок", Control::Step { by: 5, from: 20, unit: "$", unset: "" }),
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
        groups: &[Group {
            title: "", view: View::Rows, rows: &[row("rate.model", "Оценщик", Control::Select(&[]))]
        }],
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

/// Раздел сменяется переходом: его надо переждать.
fn section(pane: &mut Pane, name: &str) -> Result<()> {
    pane.click(name)?;
    pane.wait(400)
}

#[test]
fn without_a_measure_it_says_so_and_names_the_price_on_the_button() -> Result<()> {
    let (app, mut pane) = opened("unmeasured")?;
    section(&mut pane, "Сессия")?;
    ensure!(says(&mut pane, "Замера ещё нет")?, "{:?}", pane.names()?);
    // Не нажимаем: замер платный.
    ensure!(pane.has("Замерить, не дороже $4")?, "{:?}", pane.names()?);
    assert!(!app.home.0.join(".config/bdvr/projects").exists(), "открытый раздел ничего не запускает и не пишет");
    Ok(())
}

#[test]
fn the_two_lists_grow_and_shrink_and_a_value_is_not_taken() -> Result<()> {
    let (app, mut pane) = opened("lists")?;
    pane.resize(900., 1200.)?;
    section(&mut pane, "Сессия")?;
    let env = app.home.0.join("shop/.bdvr/env");
    let files = app.home.0.join("shop/.worktreeinclude");

    pane.click("Переменные для сессии: добавить")?;
    pane.type_text("TOKEN=s3cret")?;
    pane.key("enter")?;
    pane.settle()?;
    assert!(!env.exists(), "значение в файл не попало");
    ensure!(says(&mut pane, "только имена")? && !says(&mut pane, "s3cret")?, "{:?}", pane.names()?);
    for _ in 0..12 {
        pane.key("backspace")?;
    }
    pane.type_text("APP_KEY")?;
    pane.click("Переменные для сессии: дописать")?;
    assert_eq!(std::fs::read_to_string(&env)?, "APP_KEY\n");

    pane.click("Файлы не из git: добавить")?;
    pane.type_text(".env.testing")?;
    pane.key("enter")?;
    pane.settle()?;
    assert_eq!(std::fs::read_to_string(&files)?, ".env.testing\n");
    pane.click("Убрать .env.testing")?;
    pane.click("Убрать APP_KEY")?;
    assert_eq!(std::fs::read_to_string(&files)?, "");
    assert_eq!(std::fs::read_to_string(&env)?, "");
    Ok(())
}

#[test]
fn the_table_writes_what_each_complexity_is_done_with() -> Result<()> {
    let (app, mut pane) = opened("table")?;
    pane.resize(900., 1200.)?;
    section(&mut pane, "Код")?;
    ensure!(!says(&mut pane, "Простая: ")?, "журнала нет — под названием ничего: {:?}", pane.names()?);
    pane.click("Усилие простой задачи: low")?;
    pane.type_text("h")?;
    pane.key("enter")?;
    pane.wait(400)?;
    assert_eq!(app.person("effort.simple")?, json!("high"));
    pane.click("Вернуть: low, Усилие простой задачи")?;
    pane.wait(400)?;
    assert_eq!(app.person("effort.simple")?, Value::Null);

    // Новой сессии исправления не отдают, пока порога нет; минус возвращает это.
    let fresh = "Исправления отдавать новой сессии";
    pane.click(&format!("Больше: {fresh}"))?;
    assert_eq!(app.person("queue.fresh_above")?.as_f64(), Some(100.));
    pane.click(&format!("Меньше: {fresh}"))?;
    assert_eq!(app.person("queue.fresh_above")?.as_f64(), Some(50.));
    pane.click(&format!("Меньше: {fresh}"))?;
    assert_eq!(app.person("queue.fresh_above")?, Value::Null);

    section(&mut pane, "Сессия")?;
    for _ in 0..6 {
        pane.click("Меньше: Свободное место на диске")?;
    }
    assert_eq!(app.person("queue.min_free")?.as_f64(), Some(0.), "0 отключает проверку");
    Ok(())
}

#[test]
fn the_window_section_changes_the_theme_and_the_place_of_the_session_at_once() -> Result<()> {
    let (app, mut pane) = opened("window")?;
    pane.click("Окно")?;
    pane.wait(1000)?;
    let mac = cfg!(target_os = "macos");
    ensure!(says(&mut pane, "Значок в строке меню")? == mac, "чего в системе нет, того не показывают");
    ensure!(says(&mut pane, "Открывать при входе в Mac")? == mac, "чего в системе нет, того не показывают");
    assert_eq!((own().dark, own().login), (None, false));
    pane.click("Тема: тёмная")?;
    pane.click("Сессию агента открывать: в отдельном окне")?;
    pane.click("Изменения и файлы открывать в: Zed")?;
    assert_eq!(app.person("window.theme")?, "dark");
    assert_eq!(app.person("window.editor")?, "zed");
    assert_eq!(own(), Own { dark: Some(true), apart: true, icon: true, login: false });
    pane.click("Тема: как в Mac")?;
    assert_eq!(own().dark, None);
    if mac {
        pane.click("Значок в строке меню")?;
        pane.click("Открывать при входе в Mac")?;
        assert_eq!((own().icon, own().login), (false, true));
        assert_eq!(app.person("window.login")?, true);
    }
    Ok(())
}

#[test]
fn the_project_section_lists_findings_places_skills_and_asks_before_a_paid_session() -> Result<()> {
    let (app, mut pane) = opened("ready")?;
    pane.click("Проект")?;
    pane.wait(1000)?;
    let skill = app.home.0.join("shop/.claude/skills/bdvr-spec/SKILL.md");
    ensure!(says(&mut pane, "Начинать рано")? && pane.has("bdvr-spec, нет")?, "{:?}", pane.names()?);

    let all = "Исправить всё одной сессией, до $3";
    pane.click(all)?;
    ensure!(says(&mut pane, "Цена — до $3")? && !says(&mut pane, "Сессия работает")?, "сперва спрашивает");
    pane.click("Не надо")?;
    ensure!(!says(&mut pane, "Цена — до $3")?, "{:?}", pane.names()?);
    ensure!(!skill.exists(), "пока не нажали, в проекте ничего не меняется");

    pane.click("Поставить: в проекте нет скиллов потока: bdvr, bdvr-spec, bdvr-tickets, bdvr-checks, bdvr-implement")?;
    ensure!(skill.is_file() && pane.has("bdvr-spec, стоит")?, "{:?}", pane.names()?);
    Ok(())
}

/// Файл настроек человека, как он есть на диске.
fn text_of(app: &App) -> Result<String> {
    Ok(std::fs::read_to_string(app.home.person())?)
}

#[test]
fn the_file_section_edits_the_text_refuses_bad_keys_and_undoes_a_reset() -> Result<()> {
    let (app, mut pane) = opened("file")?;
    pane.click("Файл")?;
    pane.wait(1000)?;
    let had = text_of(&app)?;
    assert!(pane.has("queue.parallel: 2")? && says(&mut pane, "Изменено: ")?, "{:?}", pane.names()?);

    pane.click("Править")?;
    pane.key("cmd-a")?;
    pane.type_text(r#"{"queue": {"paralel": 3}}"#)?;
    pane.click("Сохранить")?;
    assert!(says(&mut pane, "paralel")?, "{:?}", pane.names()?);
    assert_eq!(text_of(&app)?, had);

    pane.key("cmd-a")?;
    pane.type_text(r#"{"queue": {"parallel": 3}}"#)?;
    pane.key("cmd-enter")?;
    assert_eq!(app.person("queue.parallel")?, 3);
    assert!(pane.has("Править")? && pane.has("queue.parallel: 3")?);

    // Сброс называет, что пропадёт, и пишет только после согласия.
    pane.click("Вернуть всё к умолчаниям")?;
    assert!(says(&mut pane, "queue.parallel = 3")?, "{:?}", pane.names()?);
    pane.click("Не надо")?;
    assert_eq!(app.person("queue.parallel")?, 3);
    let edited = text_of(&app)?;
    pane.click("Вернуть всё к умолчаниям")?;
    pane.click("Вернуть всё")?;
    assert!(!text_of(&app)?.contains("parallel"), "{}", text_of(&app)?);
    pane.click("Отменить")?;
    assert_eq!(text_of(&app)?, edited);

    // Ключ ведёт к своей строке.
    pane.click("queue.parallel: 3")?;
    pane.wait(1000)?;
    assert!(says(&mut pane, "Задач сразу")? && !pane.has("Править")?, "{:?}", pane.names()?);
    Ok(())
}

/// Названное под клавиатурой целиком на виду: внутри окна и выше пояснения внизу.
fn in_view(pane: &mut Pane) -> Result<String> {
    let focused = pane.focused()?.context("под клавиатурой ничего")?;
    let nodes = pane.nodes()?;
    let bounds = |found: &dyn Fn(&str, &str) -> bool| {
        let node = nodes.iter().find(|n| found(&n.role, &n.name)).and_then(|n| n.bounds);
        node.context("не нарисовано")
    };
    let control = bounds(&|_, name| name == focused)?;
    let foot = bounds(&|_, name| name.starts_with("Умолчание, "))?;
    ensure!(control.bottom() <= foot.top(), "«{focused}» под краем: {control:?}");
    Ok(focused)
}

#[test]
fn a_setting_is_found_changed_and_taken_back_without_the_mouse() -> Result<()> {
    let mut app = App::new("keyboard", "{}")?;
    app.main.update(bdvr_native::commands::install);
    let before = app.main.focused()?;
    app.main.key("cmd-,")?;
    let mut pane = app.settings()?;
    pane.resize(760., 480.)?;
    // Строка ниже сгиба самого низкого окна: Enter прокручивает к ней и встаёт на её управление.
    pane.key("cmd-f")?;
    pane.type_text("разбирать")?;
    pane.key("enter")?;
    pane.wait(400)?;
    let mut focused = in_view(&mut pane)?;
    if focused == "Меньше: Разбирать ошибки" {
        pane.key("tab")?;
        pane.settle()?;
        focused = in_view(&mut pane)?;
    }
    assert_eq!(focused, "Больше: Разбирать ошибки");
    pane.key("enter")?;
    pane.wait(100)?;
    ensure!(app.person("retro.every")? != Value::Null, "записано");
    pane.key("cmd-z")?;
    pane.wait(100)?;
    assert_eq!(app.person("retro.every")?, Value::Null);

    // Дальше по Tab строки выезжают из-под края сами.
    pane.key("cmd-f")?;
    pane.type_text("кругов")?;
    pane.key("enter")?;
    pane.wait(400)?;
    assert_eq!(in_view(&mut pane)?, "Кругов: 1");
    for _ in 0..6 {
        pane.key("tab")?;
        pane.settle()?;
        in_view(&mut pane)?;
    }

    pane.key("escape")?;
    ensure!(app.window().is_none(), "Esc закрывает");
    assert_eq!(app.main.focused()?, before);
    Ok(())
}

/// Набирает файл настроек заново в разделе «Файл» и сохраняет.
fn retype(pane: &mut Pane, text: &str) -> Result<()> {
    pane.click("Править")?;
    pane.key("cmd-a")?;
    pane.type_text(text)?;
    pane.key("cmd-enter")
}

#[test]
fn undo_of_a_whole_file_does_not_weaken_the_checks() -> Result<()> {
    let (off, on) = (r#"{"review": {"enabled": false}}"#, r#"{"review": {"enabled": true}}"#);
    let mut app = App::new("file-weaker", off)?;
    app.main.update(commands::install);
    app.main.key("cmd-,")?;
    let mut pane = app.settings()?;
    pane.click("Файл")?;
    pane.wait(1000)?;
    retype(&mut pane, on)?;
    assert_eq!(app.person("review.enabled")?, true);
    pane.key("cmd-w")?;
    app.main.key("cmd-z")?;
    app.main.settle()?;
    assert_eq!(app.person("review.enabled")?, true, "отмена выключила бы ревью без вопроса");
    let state = app.state();
    let said = app.main.update(|cx| state.read(cx).refused().map(str::to_owned));
    ensure!(said.as_deref().is_some_and(|why| why.contains("ослабит проверки")), "{said:?}");

    // Повтор той же правки, что выключала с согласия, тоже спрашивать некому.
    app.main.key("cmd-,")?;
    let mut pane = app.settings()?;
    pane.click("Файл")?;
    pane.wait(1000)?;
    retype(&mut pane, off)?;
    pane.click("Всё равно сохранить")?;
    assert_eq!(app.person("review.enabled")?, false);
    pane.key("cmd-z")?;
    pane.settle()?;
    assert_eq!(app.person("review.enabled")?, true, "отмена, что усиливает, проходит");
    pane.key("cmd-shift-z")?;
    pane.settle()?;
    assert_eq!(app.person("review.enabled")?, true);
    ensure!(says(&mut pane, "ослабит проверки")?, "{:?}", pane.names()?);
    Ok(())
}

#[test]
fn a_refused_undo_is_said_in_whatever_section_the_window_is_on() -> Result<()> {
    let off = r#"{"review": {"enabled": false}}"#;
    // Правка файла целиком, потом ушли в другой раздел.
    let mut app = App::new("undo-said-file", off)?;
    app.main.update(commands::install);
    app.main.key("cmd-,")?;
    let mut pane = app.settings()?;
    pane.click("Файл")?;
    pane.wait(1000)?;
    retype(&mut pane, r#"{"review": {"enabled": true}}"#)?;
    pane.click("Ревью")?;
    pane.wait(1000)?;
    pane.key("cmd-z")?;
    pane.settle()?;
    ensure!(says(&mut pane, "ослабит проверки")?, "{:?}", pane.names()?);
    // Ушли дальше — прежний отказ не тянется за человеком.
    pane.click("Окно")?;
    pane.wait(1000)?;
    ensure!(!says(&mut pane, "ослабит проверки")?, "{:?}", pane.names()?);

    // Окно перерисовывается по отказу само: файлы при отказе прежние, перечитывание их не перерисует.
    let mut app = App::new("undo-said-drawn", off)?;
    app.main.update(commands::install);
    app.main.key("cmd-,")?;
    let mut pane = app.settings()?;
    pane.click("Файл")?;
    pane.wait(1000)?;
    retype(&mut pane, r#"{"review": {"enabled": true}}"#)?;
    let window = app.window().context("окна настроек нет")?;
    let told = Rc::new(Cell::new(0));
    let count = told.clone();
    app.main.update(|cx| {
        window.update(cx, |_, _, cx| {
            let this = cx.entity();
            cx.observe(&this, move |_, _, _| count.set(count.get() + 1)).detach();
        })
    })?;
    pane.key("cmd-z")?;
    pane.settle()?;
    ensure!(told.get() > 0, "окно не узнало, что рисоваться заново");

    // Строка настройки из другого раздела: названа по имени.
    let mut app = App::new("undo-said-key", off)?;
    app.main.update(commands::install);
    app.main.key("cmd-,")?;
    let mut pane = app.settings()?;
    pane.click("Ревью")?;
    pane.wait(1000)?;
    pane.click("Ревью перед слиянием")?;
    pane.wait(1000)?;
    assert_eq!(app.person("review.enabled")?, true);
    pane.click("Окно")?;
    pane.wait(1000)?;
    pane.key("cmd-z")?;
    pane.settle()?;
    assert_eq!(app.person("review.enabled")?, true);
    ensure!(says(&mut pane, "Ревью перед слиянием: Это ослабит проверки")?, "{:?}", pane.names()?);
    Ok(())
}

#[test]
fn a_window_setting_taken_back_or_written_late_acts_without_the_settings_window() -> Result<()> {
    let mut app = App::new("window-undo", "{}")?;
    app.main.update(commands::install);
    let open = |app: &mut App, section: &str| -> Result<Pane> {
        app.main.key("cmd-,")?;
        let mut pane = app.settings()?;
        pane.click(section)?;
        pane.wait(1000)?;
        Ok(pane)
    };
    // Переключатель.
    let mut pane = open(&mut app, "Окно")?;
    pane.click("Тема: тёмная")?;
    pane.key("cmd-w")?;
    app.main.key("cmd-z")?;
    app.main.settle()?;
    assert_eq!(own().dark, None, "отмена действует");
    app.main.key("cmd-shift-z")?;
    app.main.settle()?;
    assert_eq!(own().dark, Some(true), "и повтор");

    // Запись, что кончилась уже без окна настроек.
    let mut pane = open(&mut app, "Окно")?;
    pane.click_then("Тема: светлая", |window, _| window.remove_window())?;
    app.main.settle()?;
    ensure!(app.window().is_none());
    assert_eq!(own().dark, Some(false));

    // Файл целиком.
    let mut pane = open(&mut app, "Файл")?;
    retype(&mut pane, r#"{"window": {"theme": "dark"}}"#)?;
    assert_eq!(own().dark, Some(true));
    pane.key("cmd-w")?;
    app.main.key("cmd-z")?;
    app.main.settle()?;
    assert_eq!(own().dark, Some(false));
    Ok(())
}
