//! Экран «Итоги» с клавиатуры: что показывают вкладки и что уходит из ждущих.
mod common;

use std::sync::Arc;

use anyhow::{Context as _, Result};
use bdvr_desk::digest::Night;
use common::Screen;
use common::digest::Ready;
use common::reader::Reader;

fn open_with(ready: Ready) -> Result<(Reader, Arc<Ready>)> {
    let ready = Arc::new(ready);
    let mut reader = Reader::open("Digest", (1440, 900))?;
    reader.digest_by(ready.clone())?;
    Ok((reader, ready))
}

fn open() -> Result<(Reader, Arc<Ready>)> {
    open_with(Ready::new(Screen::read("Digest")?.digest.context("нет образца итогов")?))
}

/// Идёт клавишей Tab до названного и нажимает его.
fn press(reader: &mut Reader, name: &str) -> Result<()> {
    for _ in 0..160 {
        if reader.tab()?.as_deref() == Some(name) {
            return reader.press("enter");
        }
    }
    anyhow::bail!("клавиатурой не дойти до «{name}»")
}

fn names(reader: &mut Reader) -> Result<Vec<String>> {
    Ok(reader.nodes()?.into_iter().map(|n| n.name).collect())
}

fn says(reader: &mut Reader, text: &str) -> Result<bool> {
    Ok(names(reader)?.iter().any(|n| n.contains(text)))
}

#[test]
fn each_tab_shows_its_own() -> Result<()> {
    let (mut reader, _) = open()?;
    assert!(says(&mut reader, "За ночь сделано 11 задач, «Личный кабинет» уже в develop")?);
    assert!(says(&mut reader, "Место 1:")?);

    press(&mut reader, "Неделя")?;
    assert!(says(&mut reader, "За неделю сделано 11 задач")?, "{:?}", names(&mut reader)?);
    assert!(says(&mut reader, ": задач 3, звала")?, "{:?}", names(&mut reader)?);
    assert!(!says(&mut reader, "Место 1:")?, "шкала мест — только о ночи");
    Ok(())
}

#[test]
fn an_empty_night_is_said_in_words() -> Result<()> {
    let (mut reader, _) = open_with(Ready::of(Night::default()))?;
    assert!(says(&mut reader, "Этой ночью ничего не делали")?, "{:?}", names(&mut reader)?);
    assert!(says(&mut reader, "От вас больше ничего не нужно.")?);
    Ok(())
}

#[test]
fn what_waits_for_you_is_settled_here_and_leaves() -> Result<()> {
    let (mut reader, ready) = open()?;
    press(&mut reader, "Влить: Прочитать два места в «Акциях и скидках»")?;
    assert_eq!(ready.asked(), ["land shop-pay"]);
    assert!(!says(&mut reader, "Акциях и скидках»")?, "{:?}", names(&mut reader)?);

    press(&mut reader, "Сдать на проверку: Добавить запись DNS для почты")?;
    assert_eq!(ready.asked(), ["land shop-pay", "submit shop-52"]);
    assert!(says(&mut reader, "От вас больше ничего не нужно.")?, "{:?}", names(&mut reader)?);
    Ok(())
}

#[test]
fn a_question_is_answered_in_your_own_words() -> Result<()> {
    let shot = serde_json::json!({ "issue": "shop-7", "title": "Доставка", "text": "Курьером или почтой?",
        "answers": true, "options": ["курьером", "почтой"] });
    let night = Night { todo: vec![common::digest::todo(&shot)], ..Night::default() };
    let (mut reader, ready) = open_with(Ready::of(night))?;
    press(&mut reader, "Ответить: Доставка")?;
    reader.type_text("самовывозом")?;
    reader.press("enter")?;
    assert_eq!(ready.asked(), ["answer shop-7 самовывозом"]);
    assert!(!says(&mut reader, "Курьером или почтой?")?);
    Ok(())
}

#[test]
fn a_cancelled_answer_gives_the_cursor_back() -> Result<()> {
    let shot = serde_json::json!({ "issue": "shop-7", "title": "Доставка", "text": "Курьером или почтой?",
        "answers": true, "options": ["курьером", "почтой"] });
    let night = Night { todo: vec![common::digest::todo(&shot)], ..Night::default() };
    let (mut reader, _) = open_with(Ready::of(night))?;
    for name in ["Ответить: Доставка", "Отмена"] {
        let mut found = false;
        for _ in 0..80 {
            reader.press("tab")?;
            if reader.focused()?.as_deref() == Some(name) {
                found = true;
                break;
            }
        }
        assert!(found, "до «{name}» Tab не дошёл");
        reader.press("enter")?;
    }
    assert_eq!(reader.focused()?.as_deref(), Some("Ответить: Доставка"));
    Ok(())
}

#[test]
fn taking_work_back_asks_first() -> Result<()> {
    let (mut reader, ready) = open()?;
    press(&mut reader, "Убрать эпик из develop…")?;
    assert!(says(&mut reader, "Убрать «Личный кабинет» из develop?")?, "{:?}", names(&mut reader)?);
    press(&mut reader, "Оставить")?;
    assert!(ready.asked().is_empty(), "{:?}", ready.asked());
    press(&mut reader, "Убрать эпик из develop…")?;
    press(&mut reader, "Убрать")?;
    assert_eq!(ready.asked(), ["back Revert shop-cabinet"]);
    Ok(())
}
