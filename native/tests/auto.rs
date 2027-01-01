//! Экран «Автоматика» с клавиатуры, на настоящем диске: что записано, что пересчитано и что отказано словами.
mod common;

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Result, ensure};
use bdvr::how::Uncalled;
use bdvr::kinds::{Kind, Rules};
use bdvr::settings::Value;
use bdvr::whatif::{Night, WhatIf};
use bdvr_desk::auto::Seen;
use bdvr_desk::settings::No;
use bdvr_native::state::{Automation, Place};
use common::reader::Reader;

/// Настоящий диск; прогноз считает остановки перед слиянием, чтобы пересчёт было видно.
struct Disk(Place);

impl Automation for Disk {
    fn seen(&self) -> Result<Seen, String> {
        self.0.seen()
    }

    fn choose(&self, chosen: Option<Rules>, sure: bool) -> Result<Vec<String>, No> {
        self.0.choose(chosen, sure)
    }

    fn call(&self, accept: bool, always: bool) -> Result<Option<Uncalled>, String> {
        self.0.call(accept, always)
    }

    fn hold(&self, on: bool) -> Result<(Option<Value>, bool), String> {
        self.0.hold(on)
    }

    fn forecast(&self, _: &Seen, rules: &Rules, _: bool) -> Option<WhatIf> {
        let would = Kind::ALL.into_iter().filter(|k| rules.get(*k).is_some_and(|r| r.merge)).count();
        let day = "2026-12-24".parse().expect("день");
        Some(WhatIf { nights: vec![Night { day, would, actual: 0 }], missed: Vec::new() })
    }
}

struct Stand {
    reader: Reader,
    place: Place,
    home: PathBuf,
}

impl Drop for Stand {
    fn drop(&mut self) {
        // Не убралось — останется во временной папке.
        let _ = fs::remove_dir_all(&self.home);
    }
}

fn open(name: &str, project_file: &str) -> Result<Stand> {
    let home = std::env::temp_dir().join(format!("bdvr-native-auto-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&home);
    let project = home.join("shop");
    fs::create_dir_all(project.join(".bdvr"))?;
    fs::write(project.join(".bdvr/config.json"), project_file)?;
    let place = Place { home: home.clone(), project };
    let mut reader = Reader::open("AutoWhen", (1440, 900))?;
    reader.automate_by(Arc::new(Disk(place.clone())), place.clone())?;
    Ok(Stand { reader, place, home })
}

impl Stand {
    /// Идёт клавишей Tab до названного и нажимает его.
    fn press(&mut self, name: &str) -> Result<()> {
        self.reach(name)?;
        self.reader.press("enter")
    }

    fn reach(&mut self, name: &str) -> Result<()> {
        for _ in 0..160 {
            if self.reader.tab()?.as_deref() == Some(name) {
                return Ok(());
            }
        }
        anyhow::bail!("клавиатурой не дойти до «{name}»: {:?}", self.names()?)
    }

    fn names(&mut self) -> Result<Vec<String>> {
        Ok(self.reader.nodes()?.into_iter().map(|n| n.name).collect())
    }

    fn shows(&mut self, text: &str) -> Result<bool> {
        Ok(self.names()?.iter().any(|n| n.contains(text)))
    }

    fn undo(&mut self) -> Result<()> {
        self.reader.keys("cmd-z")?;
        Ok(())
    }

    /// Остановки вида так, как они лежат на диске.
    fn stops(&self, kind: Kind) -> String {
        let seen = self.place.seen().expect("прочитано");
        seen.rules.get(kind).unwrap_or_default().text()
    }
}

#[test]
fn a_click_on_the_path_is_on_disk_and_in_the_forecast_and_undo_takes_it_back() -> Result<()> {
    let mut stand = open("stop", "{}")?;
    let was = stand.stops(Kind::Hard);
    let would = |stand: &mut Stand| -> Result<String> {
        let names = stand.names()?;
        Ok(names.into_iter().find(|n| n.starts_with("Позвала бы")).unwrap_or_default())
    };
    let before = would(&mut stand)?;

    stand.press("Остановить перед слиянием: Сложные")?;
    assert!(stand.stops(Kind::Hard).contains("merge"), "{}", stand.stops(Kind::Hard));
    assert!(stand.shows("Не останавливать перед слиянием: Сложные")?);
    assert_ne!(would(&mut stand)?, before);

    stand.undo()?;
    assert_eq!(stand.stops(Kind::Hard), was);
    assert!(stand.shows("Остановить перед слиянием: Сложные")?);
    assert_eq!(would(&mut stand)?, before);
    Ok(())
}

#[test]
fn the_checks_row_asks_before_it_gets_weaker() -> Result<()> {
    let mut stand = open("checks", "{}")?;
    if !stand.stops(Kind::Checks).contains("merge") {
        stand.press("Остановить перед слиянием: Тронуты проверки")?;
    }
    stand.press("Не останавливать перед слиянием: Тронуты проверки")?;
    assert!(stand.stops(Kind::Checks).contains("merge"), "без согласия на диске как было");
    assert!(stand.shows("Не останавливать перед слиянием: Тронуты проверки")?, "и на экране тоже");
    assert!(stand.shows("ослабит проверки")?, "{:?}", stand.names()?);

    stand.press("Оставить как было")?;
    assert!(!stand.shows("ослабит проверки")?);

    stand.press("Не останавливать перед слиянием: Тронуты проверки")?;
    stand.press("Ослабить")?;
    assert!(!stand.stops(Kind::Checks).contains("merge"));
    Ok(())
}

#[test]
fn what_the_project_forbids_is_said_and_the_screen_shows_the_truth() -> Result<()> {
    let mut stand = open("forbid", r#"{"queue": {"accept_changes": false}, "git": {"land": "ask"}}"#)?;

    stand.press("только в беде")?;
    assert!(stand.shows("проект велит звать вас")?, "{:?}", stand.names()?);
    assert!(!stand.place.seen().expect("прочитано").accept);
    let level = stand.reader.nodes()?.into_iter().find(|n| n.name == "только в беде");
    ensure!(level.is_some_and(|n| n.selected != Some(true)), "уровень вернулся к настоящему");

    stand.press("Не останавливать перед develop: Эпик целиком")?;
    assert!(stand.shows("git.land")?, "{:?}", stand.names()?);
    assert!(stand.shows("Не останавливать перед develop: Эпик целиком")?);
    Ok(())
}

#[test]
fn an_own_kind_is_made_changed_and_removed() -> Result<()> {
    let mut stand = open("own", "{}")?;
    let own = |stand: &Stand| stand.place.seen().expect("прочитано").rules.own;

    stand.press("Свой вид задач")?;
    stand.press("Завести")?;
    assert!(stand.shows("Назовите вид.")?);
    stand.reach("Название вида")?;
    stand.reader.type_text("Отчёты")?;
    stand.reach("Метка или путь от корня проекта")?;
    stand.reader.type_text("report")?;
    stand.press("Завести")?;
    assert_eq!(own(&stand).iter().map(|o| o.name.as_str()).collect::<Vec<_>>(), ["Отчёты"]);
    assert!(own(&stand)[0].rule.merge);

    stand.press("Изменить вид «Отчёты»")?;
    stand.reader.type_text(" склада")?;
    stand.press("Сохранить")?;
    assert_eq!(own(&stand)[0].name, "Отчёты склада");

    stand.press("Изменить вид «Отчёты склада»")?;
    stand.press("Убрать")?;
    assert!(own(&stand).is_empty());

    stand.undo()?;
    assert_eq!(own(&stand).len(), 1);
    Ok(())
}
