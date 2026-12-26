//! Новые экраны читаются вслух и проходятся с клавиатуры.
mod common;

use anyhow::{Result, ensure};
use common::reader::Reader;

/// Всё, что под Tab, по кругу от первой остановки.
fn round(reader: &mut Reader, stroke: &str) -> Result<Vec<String>> {
    let mut path: Vec<String> = Vec::new();
    for _ in 0..80 {
        let at = reader.keys(stroke)?.unwrap_or_else(|| "?".into());
        if path.first() == Some(&at) {
            return Ok(path);
        }
        path.push(at);
    }
    Ok(path)
}

#[test]
fn tab_reaches_every_control_of_the_new_screens_and_each_is_named() -> Result<()> {
    let screens: [(&str, &str, &[&str]); 6] = [
        ("Tasks", "tab", &["Таблицей", "Группы", "Записать задачу", "Можно начать", "Начать с этих", "Отложить"]),
        ("TasksKanban", "tab", &["Досками", "Записать задачу", "Сделано, 3"]),
        ("NewTask", "tab", &["Баг", "Название", "Подробности", "Делаю сам", "Без эпика"]),
        (
            "Start",
            "tab",
            &["Ночью", "Поставить следующим", "Взять предложенные", "6 Поиск с опечатками, 17:20–17:43, после 1"],
        ),
        ("Read", "tab", &["Закрыть", "app/Jobs/RetryPayment.php", "Прочитал"]),
        // Из терминала `Tab` уходит агенту: дальше по окну ведёт Ctrl+Tab.
        ("SessionAsk", "ctrl-tab", &["Напишите агенту", "Скопировать команду", "На весь экран", "Закрыть терминал"]),
    ];
    for (name, stroke, wanted) in screens {
        let mut reader = Reader::open(name, (1000, 700))?;
        let path = round(&mut reader, stroke)?;
        ensure!(!path.iter().any(|at| at == "?"), "{name}: остановка без имени: {path:?}");
        for wanted in wanted {
            ensure!(path.iter().any(|at| at == wanted), "{name}: не дойти до «{wanted}»: {path:?}");
        }
    }
    Ok(())
}

#[test]
fn enter_and_space_press_the_focused_control_and_shift_tab_goes_back() -> Result<()> {
    let mut reader = Reader::open("Start", (1000, 700))?;
    let selected = |reader: &mut Reader, name: &str| -> Result<Option<bool>> {
        Ok(reader.nodes()?.into_iter().find(|n| n.name == name).and_then(|n| n.selected))
    };
    assert_eq!(selected(&mut reader, "По две")?, Some(true));
    while reader.tab()?.as_deref() != Some("По одной") {}
    reader.press("enter")?;
    assert_eq!(selected(&mut reader, "По одной")?, Some(true));
    assert_eq!(reader.tab()?.as_deref(), Some("По две"));
    reader.press("space")?;
    assert_eq!(selected(&mut reader, "По две")?, Some(true));
    assert_eq!(reader.keys("shift-tab")?.as_deref(), Some("По одной"));
    Ok(())
}

/// Строки и ссылки, а не только кнопки: всё, что нажимают мышью, нажимается и без неё.
#[test]
fn tab_reaches_the_rows_and_links_that_are_clicked() -> Result<()> {
    let screens: [(&str, &[&str]); 7] = [
        (
            "Main",
            &[
                "Сжать панель",
                "Проект: shop",
                "Очередь",
                "Задачи",
                "Поиск по каталогу",
                "Открыть сессию",
                "Сразу",
                "+46 −2",
            ],
        ),
        ("Stopped", &["Впредь сразу отдавать модели сильнее", "+82 −0"]),
        ("Steps", &["Больше не останавливать здесь"]),
        ("Read", &["app/Jobs/RetryPayment.php"]),
        ("Kanban", &["Новая задача"]),
        ("Line", &["Задача"]),
        ("Start", &["Поиск по каталогу"]),
    ];
    for (name, wanted) in screens {
        let mut reader = Reader::open(name, (1400, 900))?;
        let path = round(&mut reader, "tab")?;
        ensure!(!path.iter().any(|at| at == "?"), "{name}: остановка без имени: {path:?}");
        for wanted in wanted {
            ensure!(path.iter().any(|at| at == wanted), "{name}: не дойти до «{wanted}»: {path:?}");
        }
    }
    // Под листом `Tab` не выходит за него: до ссылки карточки доходят, когда лист закрыт.
    let mut reader = Reader::open("Read", (1400, 900))?;
    reader.press("escape")?;
    let path = round(&mut reader, "tab")?;
    ensure!(path.iter().any(|at| at == "Что\u{a0}уже\u{a0}сделано"), "Read без листа: {path:?}");
    Ok(())
}

/// Кнопка сама уводит с экрана: курсор был на ней, клавиши не должны уйти вместе с ней.
#[test]
fn keys_stay_with_the_window_after_a_pressed_control_has_left_with_its_screen() -> Result<()> {
    let cases = [
        ("Start", "tab", "Назад", "Начать в своё время"),
        ("SessionAsk", "ctrl-tab", "Закрыть терминал", "Закрыть терминал"),
    ];
    for (screen, stroke, button, gone) in cases {
        let mut reader = Reader::open(screen, (1000, 700))?;
        let mut tried = 0;
        while reader.keys(stroke)?.as_deref() != Some(button) {
            tried += 1;
            ensure!(tried < 80, "{screen}: не дойти до «{button}»");
        }
        reader.press("enter")?;
        ensure!(!reader.nodes()?.iter().any(|n| n.name == gone), "{screen}: не ушли");
        ensure!(reader.tab()?.is_some(), "{screen}: после «{button}» Tab молчит");
    }
    Ok(())
}
