//! Экран «Уборка» с клавиатуры: что спрашивает, что делает и чего без нажатия не делает.
mod common;

use std::sync::Arc;

use anyhow::{Context as _, Result};
use common::Screen;
use common::clean::Ready;
use common::reader::Reader;

fn open() -> Result<(Reader, Arc<Ready>)> {
    let ready = Arc::new(Ready::new(Screen::read("Clean")?.clean.context("нет образца уборки")?));
    let mut reader = Reader::open("Clean", (1440, 900))?;
    reader.clean_by(ready.clone())?;
    Ok((reader, ready))
}

/// Идёт клавишей Tab до названного и нажимает его.
fn press(reader: &mut Reader, name: &str) -> Result<()> {
    for _ in 0..120 {
        if reader.tab()?.as_deref() == Some(name) {
            return reader.press("enter");
        }
    }
    anyhow::bail!("клавиатурой не дойти до «{name}»")
}

fn names(reader: &mut Reader) -> Result<Vec<String>> {
    Ok(reader.nodes()?.into_iter().map(|n| n.name).collect())
}

#[test]
fn removing_everything_asks_first_and_then_tells_what_stayed() -> Result<()> {
    let (mut reader, ready) = open()?;
    press(&mut reader, "Убрать всё")?;
    let asked = "Убрать 93 (4,1 ГБ): копии влитых задач — 11, ветки — 14, старые журналы — 65, \
                 серверы базы без проекта — 2, доски удалённых проектов — 1?";
    assert!(names(&mut reader)?.contains(&asked.to_owned()), "{:?}", names(&mut reader)?);
    press(&mut reader, "Не надо")?;
    assert!(ready.asked().is_empty(), "{:?}", ready.asked());

    press(&mut reader, "Убрать всё")?;
    press(&mut reader, "Убрать")?;
    assert_eq!(ready.asked(), ["wipe 93"]);
    let told = reader.nodes()?.into_iter().find(|n| n.role == "Status").context("чем кончилась уборка")?;
    assert!(told.name.starts_with("Убрано: 93, освободилось 4,1 ГБ"), "{}", told.name);
    assert!(!names(&mut reader)?.contains(&"Убрать всё".to_owned()), "убирать больше нечего");
    Ok(())
}

#[test]
fn a_kind_is_switched_to_clean_itself() -> Result<()> {
    let (mut reader, ready) = open()?;
    press(&mut reader, "Ветки: убирать самой")?;
    assert_eq!(ready.asked(), ["auto clean.branches false"]);
    Ok(())
}

#[test]
fn what_you_decide_is_only_shown_and_opened() -> Result<()> {
    let (mut reader, ready) = open()?;
    press(&mut reader, "Решить вам")?;
    press(&mut reader, "Коммиты")?;
    press(&mut reader, "Открыть")?;
    assert_eq!(ready.asked(), ["commits feature/gifts", "open README.md:42"]);
    let buttons = reader.nodes()?.into_iter().filter(|n| n.role == "Button").map(|n| n.name);
    let removing: Vec<_> = buttons.filter(|n| n.contains("Убрать") || n.contains("Удалить")).collect();
    assert!(removing.is_empty(), "{removing:?}");
    Ok(())
}

#[test]
fn a_bad_place_becomes_a_task_and_only_the_paid_button_searches() -> Result<()> {
    let (mut reader, ready) = open()?;
    press(&mut reader, "Плохие места")?;
    assert!(ready.asked().is_empty(), "открытие ничего не стоит: {:?}", ready.asked());
    press(&mut reader, "В задачи")?;
    press(&mut reader, "Так и надо")?;
    press(&mut reader, "Поискать сейчас, не дороже $3")?;
    let asked =
        ["record function src/cart/total.ts cartTotal", "hide repeat src/pay/card.ts + src/pay/cash.ts", "search"];
    assert_eq!(ready.asked(), asked);
    Ok(())
}
