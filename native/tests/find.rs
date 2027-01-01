//! «Найти или выполнить»: ранжирование и палитра по ⌘K.
#![cfg(target_os = "macos")]

mod common;

use anyhow::Result;
use bdvr::view::{Epic, Row};
use bdvr_native::find::{
    self,
    rank::{Haystack, Query},
};
use bdvr_native::state::Room;
use common::reader::Reader;
use common::{Desk, Screen};
use std::time::{Duration, Instant};

fn found(typed: &str, titles: &[&str]) -> Vec<usize> {
    let hays: Vec<Haystack> = titles.iter().map(|t| Haystack::new(t, "")).collect();
    Query::new(typed).best(hays.iter()).into_iter().map(|(_, at)| at).collect()
}

#[test]
fn a_part_of_a_word_and_a_mistyped_word_are_found() {
    let titles = ["Возврат денег", "Письмо с чеком", "Отчёт бухгалтеру"];
    assert_eq!(found("озвра", &titles), [0]);
    assert_eq!(found("возрат", &titles), [0], "пропущена буква");
    assert_eq!(found("писмьо", &titles), [1], "переставлены буквы");
    assert_eq!(found("отчет БУХ", &titles), [2], "регистр и «ё»");
    assert_eq!(found("чек письмо", &titles), [1], "порядок слов любой");
    assert!(found("кот", &titles).is_empty() && found("возврат чеком", &titles).is_empty());
}

#[test]
fn closer_goes_first_and_equals_keep_their_order() {
    let titles = ["Перелимит", "Потолок", "Лимит недели", "Лимат", "Лимит суток"];
    assert_eq!(found("лимит", &titles), [2, 4, 0, 3]);
    let hays = [Haystack::new("Потолок задачи", "queue.cap лимит"), Haystack::new("Лимит", "")];
    let order: Vec<usize> = Query::new("лимит").best(hays.iter()).into_iter().map(|(_, at)| at).collect();
    assert_eq!(order, [1, 0], "название ближе пояснения");
}

/// «Список» образца: восемь задач с эпиками.
fn open() -> Result<Desk> {
    let mut desk = Desk::open(Screen::read("Line")?, false, (1440, 900))?;
    desk.update(bdvr_native::commands::install);
    desk.activate()?;
    Ok(desk)
}

fn lines(desk: &mut Desk) -> Vec<String> {
    desk.update(|cx| find::shown(cx)).unwrap_or_default()
}

fn typed(desk: &mut Desk, text: &str) -> Result<Vec<String>> {
    desk.key("cmd-k")?;
    desk.type_text(text)?;
    Ok(lines(desk))
}

#[test]
fn everything_is_searched_at_once_and_arrows_with_enter_open_a_task() -> Result<()> {
    let mut desk = open()?;
    let found = typed(&mut desk, "а")?;
    for group in ["# Задачи", "# Эпики", "# Команды", "# Настройки"] {
        assert!(found.iter().any(|l| l == group), "{group}: {found:#?}");
    }
    desk.key("escape")?;
    desk.wait(400)?;

    let found = typed(&mut desk, "плтеж")?;
    assert!(found[1].starts_with("> 5 История платежей"), "опечатка: {found:#?}");
    desk.key("down")?;
    assert!(lines(&mut desk)[2].starts_with("> 6 Повтор платежа"), "{:#?}", lines(&mut desk));
    // Ниже последней и выше первой стрелка не уходит.
    for key in ["down", "down", "down", "up", "up", "up", "up", "down"] {
        desk.key(key)?;
    }
    desk.key("enter")?;
    desk.wait(400)?;
    assert!(lines(&mut desk).is_empty(), "поиск закрылся");
    let picked = desk.picked()?.expect("задача выбрана");
    let view = desk.shared()?;
    desk.update(|cx| {
        let state = view.state.read(cx);
        assert_eq!(state.row().map(|r| r.number.as_str()), Some("6"), "{picked}");
        assert!(!state.inspector_hidden());
    });
    Ok(())
}

#[test]
fn escape_returns_the_cursor_where_it_was() -> Result<()> {
    let mut desk = open()?;
    desk.key("cmd-f")?;
    desk.type_text("воз")?;
    typed(&mut desk, "плат")?;
    desk.key("escape")?;
    desk.wait(400)?;
    assert!(lines(&mut desk).is_empty());
    desk.type_text("врат")?;
    assert_eq!(desk.list(|list, cx| list.shown(cx))?, ["3"], "набранное пошло в поле поиска «Списка»");
    Ok(())
}

#[test]
fn enter_runs_a_command_and_opens_an_epic() -> Result<()> {
    let mut desk = open()?;
    typed(&mut desk, "новая задача")?;
    desk.key("enter")?;
    desk.wait(400)?;
    assert_eq!(room(&mut desk)?, Room::Create);

    // У задач образца эпиков нет: даём двум один.
    let shared = desk.shared()?;
    let mut view = desk.update(|cx| shared.state.read(cx).view().cloned()).expect("данные образца");
    let epic = Epic { id: "pay".into(), title: "Чеки и отчёты".into() };
    let rows = view.queue.iter_mut().chain(view.sections.iter_mut().flat_map(|s| &mut s.rows));
    for row in rows.filter(|r| r.number == "6" || r.number == "7") {
        row.epic = Some(epic.clone());
    }
    desk.show(view)?;
    let found = typed(&mut desk, "чеки и отч")?;
    assert_eq!(found, ["# Эпики", "> Чеки и отчёты · 2 задачи"]);
    desk.key("enter")?;
    desk.wait(400)?;
    assert_eq!(room(&mut desk)?, Room::Tasks);
    assert_eq!(desk.tasks(|tasks, _| tasks.chosen().len())?, 2, "выбраны задачи эпика");
    Ok(())
}

#[test]
fn what_cannot_be_undone_only_opens_its_place() -> Result<()> {
    let mut desk = open()?;
    typed(&mut desk, "взять следующей")?;
    desk.key("enter")?;
    desk.wait(400)?;
    assert_eq!(room(&mut desk)?, Room::Tasks, "там у неё кнопка");
    assert!(!desk.tasks(|tasks, _| tasks.chosen().to_vec())?.is_empty());

    let mut desk = open()?;
    let shared = desk.shared()?;
    let mut view = desk.update(|cx| shared.state.read(cx).view().cloned()).expect("данные образца");
    let picked = desk.picked()?.expect("задача выбрана");
    for row in view.queue.iter_mut().filter(|r| r.id == picked) {
        row.retry = Some(Default::default());
    }
    desk.show(view)?;
    desk.update(|cx| shared.state.update(cx, |state, _| state.toggle_inspector()));
    desk.settle()?;
    let found = typed(&mut desk, "начать заново")?;
    assert!(found[1].starts_with("> Начать заново"), "{found:#?}");
    desk.key("enter")?;
    desk.wait(400)?;
    assert_eq!(desk.picked()?, Some(picked), "открыта карточка той же задачи");
    desk.update(|cx| assert!(!shared.state.read(cx).inspector_hidden()));
    Ok(())
}

#[test]
fn an_empty_line_shows_recent_and_nothing_found_offers_a_task() -> Result<()> {
    let mut desk = open()?;
    typed(&mut desk, "повтор")?;
    desk.key("enter")?;
    desk.wait(400)?;
    typed(&mut desk, "")?;
    let recent = lines(&mut desk);
    assert_eq!(recent[0], "# Недавнее");
    assert!(recent[1].starts_with("> 6 Повтор платежа"), "выбранное только что — первым: {recent:#?}");

    desk.type_text("Ёлка на крыше")?;
    assert_eq!(lines(&mut desk), ["> Записать задачу «Ёлка на крыше» · "]);
    desk.key("enter")?;
    desk.wait(400)?;
    assert_eq!(room(&mut desk)?, Room::Create);
    assert_eq!(desk.draft(|draft, cx| draft.title.read(cx).text().to_owned())?, "Ёлка на крыше");
    Ok(())
}

#[test]
fn a_setting_opens_on_its_row() -> Result<()> {
    let mut app = common::settings::App::new("find-setting", "")?;
    app.main.update(bdvr_native::commands::install);
    app.main.key("cmd-k")?;
    app.main.type_text("задач сразу")?;
    app.main.key("enter")?;
    app.main.wait(400)?;
    let mut settings = app.settings()?;
    let row = settings.nodes()?.into_iter().find(|n| n.selected == Some(true) && n.name.contains("Задач сразу"));
    assert!(row.is_some(), "строка выбрана: {:?}", settings.names()?);
    Ok(())
}

#[test]
fn the_magnifier_in_the_header_opens_it() -> Result<()> {
    let mut desk = open()?;
    // Середина лупы справа в шапке «Списка».
    desk.click(1038., 26.)?;
    assert_eq!(lines(&mut desk).first().map(String::as_str), Some("# Недавнее"));
    Ok(())
}

/// Замер для отчёта: `cargo test --release … two_thousand -- --nocapture`.
#[test]
fn two_thousand_tasks_do_not_slow_typing() -> Result<()> {
    let mut desk = open()?;
    let shared = desk.shared()?;
    let mut view = desk.update(|cx| shared.state.read(cx).view().cloned()).expect("данные образца");
    let like = view.sections[0].rows[0].clone();
    view.sections[0].rows = (0..2000)
        .map(|n| {
            let title = format!("Возврат денег покупателю по заказу {n}");
            Row { id: format!("shop-{n}"), number: n.to_string(), title, ..like.clone() }
        })
        .collect();
    desk.show(view)?;

    let at = Instant::now();
    desk.key("cmd-k")?;
    let opened = at.elapsed();
    let mut slowest = Duration::ZERO;
    for letter in "покупатлю 19".chars() {
        let at = Instant::now();
        desk.type_text(&letter.to_string())?;
        slowest = slowest.max(at.elapsed());
    }
    assert!(lines(&mut desk).len() > 1, "{:#?}", lines(&mut desk));

    let hays: Vec<Haystack> = (0..2000)
        .map(|n| Haystack::new(&format!("{n} Возврат денег покупателю по заказу {n}"), &format!("shop-{n}")))
        .collect();
    let at = Instant::now();
    let found = Query::new("покупатлю денг").best(hays.iter()).len();
    let ranked = at.elapsed();
    assert_eq!(found, 2000);
    println!("открытие {opened:?}, самая долгая буква с кадром {slowest:?}, ранжирование с опечатками {ranked:?}");
    // Запас на отладочную сборку и занятую машину: ловит лишь перебор, что стал квадратичным.
    assert!(slowest < Duration::from_secs(1), "{slowest:?}");
    Ok(())
}

#[test]
fn the_new_screens_are_found_by_name_and_give_the_cursor_back() -> Result<()> {
    let mut desk = open()?;
    for (name, opened) in [("итоги", Room::Digest), ("уборка", Room::Clean), ("автоматика", Room::Auto)]
    {
        typed(&mut desk, name)?;
        desk.key("enter")?;
        desk.wait(400)?;
        assert_eq!(room(&mut desk)?, opened, "{name}");
    }

    for name in ["Digest", "Clean", "AutoWhen"] {
        let mut reader = Reader::open(name, (1440, 900))?;
        let was = (0..12).map(|_| reader.tab()).last().expect("нажатия")?;
        assert!(was.is_some(), "{name}: Tab ни на чём не стоит");
        reader.keys("cmd-k")?;
        assert_ne!(reader.focused()?, was, "{name}: поиск забрал клавиатуру");
        reader.keys("escape")?;
        assert_eq!(reader.focused()?, was, "{name}");
    }
    Ok(())
}

/// Жмёт Tab, пока клавиатура не встанет на названное так, и нажимает его.
fn walk(reader: &mut Reader, name: &str) -> Result<String> {
    for _ in 0..150 {
        reader.press("tab")?;
        if let Some(found) = reader.focused()?.filter(|f| f.starts_with(name)) {
            reader.press("enter")?;
            return Ok(found);
        }
    }
    anyhow::bail!("до «{name}» Tab не дошёл")
}

#[test]
fn a_closed_form_gives_the_cursor_back_to_what_opened_it() -> Result<()> {
    for (screen, opener, cancel) in [("AutoWhen", "Свой вид задач", "Отмена"), ("Clean", "Убрать всё", "Не надо")]
    {
        let mut reader = Reader::open(screen, (1440, 900))?;
        let was = walk(&mut reader, opener)?;
        walk(&mut reader, cancel)?;
        assert_eq!(reader.focused()?, Some(was), "{screen}");
    }
    Ok(())
}

fn room(desk: &mut Desk) -> Result<Room> {
    let shared = desk.shared()?;
    Ok(desk.update(|cx| shared.state.read(cx).room()))
}
