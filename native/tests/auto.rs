//! Экран «Автоматика» с клавиатуры, на настоящем диске: что записано, что пересчитано и что отказано словами.
mod common;

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context as _, Result, ensure};
use bdvr::advice::{Advice, Kept};
use bdvr::board::Board;
use bdvr::decided::{Back, What};
use bdvr::how::Uncalled;
use bdvr::kinds::{Kind, Rules, Sign};
use bdvr::settings::Value;
use bdvr::whatif::{Night, WhatIf};
use bdvr_desk::act;
use bdvr_desk::auto::Seen;
use bdvr_desk::decided::Log;
use bdvr_desk::settings::No;
use bdvr_native::state::{Automation, Held, Place};
use common::reader::Reader;

/// Настоящий диск; прогноз считает остановки перед слиянием, чтобы пересчёт было видно.
struct Disk {
    place: Place,
    /// Предложения вместо прошлого, которого на стенде нет.
    advice: Vec<Advice>,
}

impl Automation for Disk {
    fn seen(&self) -> Result<Seen, String> {
        self.place.seen()
    }

    fn choose(&self, chosen: Option<Rules>, sure: bool) -> Result<Vec<String>, No> {
        self.place.choose(chosen, sure)
    }

    fn call(&self, accept: bool, always: bool) -> Result<Option<Uncalled>, String> {
        self.place.call(accept, always)
    }

    fn hold(&self, on: bool) -> Result<Held, String> {
        self.place.hold(on)
    }

    fn set(&self, key: &'static str, value: Option<Value>, sure: bool) -> Result<bool, No> {
        self.place.set(key, value, sure)
    }

    fn log(&self) -> Result<Log, String> {
        self.place.log()
    }

    fn back(&self, backs: &[Back], answer: &str) -> act::Result<()> {
        self.place.back(backs, answer)
    }

    fn keep(&self, advice: &Advice) -> Result<Vec<Kept>, String> {
        self.place.keep(advice)
    }

    fn advice(&self, seen: &Seen, kept: &[Kept]) -> Vec<Advice> {
        let kept = serde_json::to_value(kept).expect("отклонённые");
        let left =
            |a: &&Advice| !kept.as_array().is_some_and(|k| k.iter().any(|k| k["subject"]["name"] == a.subject.name));
        self.advice.iter().filter(left).filter(|a| a.apply(&seen.chosen) != seen.chosen).cloned().collect()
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
    open_with(name, project_file, "{}")
}

fn open_with(name: &str, project_file: &str, person_file: &str) -> Result<Stand> {
    let home = std::env::temp_dir().join(format!("bdvr-native-auto-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&home);
    let project = home.join("shop");
    fs::create_dir_all(project.join(".bdvr"))?;
    fs::write(project.join(".bdvr/config.json"), project_file)?;
    fs::create_dir_all(home.join(".config/bdvr"))?;
    fs::write(home.join(".config/bdvr/config.json"), person_file)?;
    let place = Place { home: home.clone(), project };
    let mut reader = Reader::open("AutoWhen", (1440, 900))?;
    reader.automate_by(Arc::new(Disk { place: place.clone(), advice: Vec::new() }), place.clone())?;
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

    /// Что человек записал в свой файл настроек.
    fn written(&self, section: &str, key: &str) -> Option<serde_json::Value> {
        let text = fs::read_to_string(self.home.join(".config/bdvr/config.json")).expect("файл человека");
        let file: serde_json::Value = serde_json::from_str(&text).expect("настройки");
        file.get(section)?.get(key).cloned()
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

#[test]
fn the_stop_before_the_branch_says_how_far_it_reaches_and_when_a_running_queue_takes_it() -> Result<()> {
    let mut stand = open("land", "{}")?;
    let board = Board::open(&stand.home.join(".config/bdvr"), &stand.place.project)?;
    let _led = Board::hold(board.dir()).context("очередь идёт")?;

    stand.press("Остановить перед develop: Эпик целиком")?;
    assert!(stand.shows("во всех ваших проектах")?, "{:?}", stand.names()?);
    assert!(stand.shows("остановите её и продолжите")?, "{:?}", stand.names()?);
    Ok(())
}

#[test]
fn a_pull_request_is_not_overwritten_by_the_switch() -> Result<()> {
    let mut stand = open_with("pr", "{}", r#"{"git": {"land": "pr"}}"#)?;
    let person = stand.home.join(".config/bdvr/config.json");

    stand.press("Не останавливать перед develop: Эпик целиком")?;
    assert!(stand.shows("pull request")?, "{:?}", stand.names()?);
    assert!(fs::read_to_string(&person)?.contains(r#""pr""#));
    Ok(())
}

#[test]
fn a_typed_path_is_stored_the_way_it_is_matched() -> Result<()> {
    let mut stand = open("path", "{}")?;
    stand.press("Свой вид задач")?;
    stand.reader.type_text("Оплата")?;
    stand.press("папка или файл")?;
    stand.reach("Метка или путь от корня проекта")?;
    stand.reader.type_text("src//./pay/")?;
    stand.press("Завести")?;
    let own = stand.place.seen().expect("прочитано").rules.own;
    assert_eq!(own.first().map(|o| o.sign.clone()), Some(Sign::Path("src/pay".into())), "{own:?}");
    Ok(())
}

/// Вкладка «Решила сама» на записях макета; рядом — что окно попросило вернуть.
fn open_log(name: &str) -> Result<(Stand, Returned)> {
    let mut stand = open(name, "{}")?;
    let demo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("demo/AutoLog.json");
    let demo: serde_json::Value = serde_json::from_str(&fs::read_to_string(demo)?)?;
    let ready = common::auto::Ready::new(serde_json::from_value(demo["auto"].clone())?);
    let returned = ready.returned.clone();
    stand.reader.automate_by(Arc::new(ready), stand.place.clone())?;
    stand.press("Решила сама")?;
    Ok((stand, returned))
}

type Returned = Arc<std::sync::Mutex<Vec<(String, What, String)>>>;

#[test]
fn a_decision_is_shown_with_its_time_and_reason_and_taken_back_once() -> Result<()> {
    let (mut stand, returned) = open_log("revert")?;
    assert!(stand.shows("01:38, Личный кабинет: Влила эпик в develop. в нём нет денег, входа и базы")?);
    let button = "Убрать из develop: Личный кабинет, 01:38";

    stand.press(button)?;
    assert!(stand.shows("коммит отмены")?);
    stand.press("Оставить")?;
    assert!(returned.lock().expect("возвраты").is_empty());

    stand.press(button)?;
    stand.press("Убрать")?;
    assert_eq!(returned.lock().expect("возвраты").len(), 1);
    assert!(!stand.names()?.iter().any(|n| n == button), "кнопка осталась");
    Ok(())
}

#[test]
fn an_answer_is_changed_by_typing_it() -> Result<()> {
    let (mut stand, returned) = open_log("answer")?;
    stand.press("Изменить ответ: Фильтр по бренду, 23:46")?;
    stand.reader.type_text("90 дней")?;
    stand.reader.press("enter")?;
    let sent = returned.lock().expect("возвраты").clone();
    assert_eq!(
        sent.iter().map(|(_, what, text)| (*what, text.as_str())).collect::<Vec<_>>(),
        [(What::Answer, "90 дней")]
    );
    Ok(())
}

#[test]
fn a_suggestion_is_taken_or_left_with_one_button_and_undo_returns_the_rule() -> Result<()> {
    let mut stand = open("advice", "{}")?;
    let demo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("demo/AutoLog.json");
    let demo: serde_json::Value = serde_json::from_str(&fs::read_to_string(demo)?)?;
    let advice = serde_json::from_value(demo["auto"]["advice"].clone())?;
    let disk = Disk { place: stand.place.clone(), advice };
    stand.reader.automate_by(Arc::new(disk), stand.place.clone())?;
    stand.press("Решила сама")?;
    let rule = |stand: &Stand| stand.place.seen().expect("прочитано").rules.get(Kind::Simple);
    let was = rule(&stand);
    let take = "Пусть решает сама: Простые";

    stand.press(take)?;
    assert_ne!(rule(&stand), was);
    assert!(!stand.names()?.iter().any(|n| n == take));

    stand.undo()?;
    assert_eq!(rule(&stand), was);
    assert!(stand.names()?.iter().any(|n| n == take), "карточка не вернулась");

    stand.press("Оставить как есть: Простые")?;
    assert!(!stand.names()?.iter().any(|n| n == take));
    assert_eq!(rule(&stand), was);
    Ok(())
}

#[test]
fn with_no_decisions_the_tab_says_what_will_appear() -> Result<()> {
    let mut stand = open("empty-log", "{}")?;
    stand.press("Решила сама")?;
    assert!(stand.shows("Здесь появится, что очередь сделала сама")?);
    Ok(())
}

fn open_fix(name: &str, project_file: &str) -> Result<Stand> {
    let mut stand = open(name, project_file)?;
    stand.press("Что чинит сама")?;
    Ok(stand)
}

#[test]
fn a_limit_is_written_at_once_and_undo_takes_it_back() -> Result<()> {
    let mut stand = open_fix("limit", "{}")?;

    stand.press("Проверка не прошла: меньше")?;
    assert_eq!(stand.written("queue", "fixes"), Some(2.into()));
    assert!(stand.shows("до 2 раз")?, "{:?}", stand.names()?);

    stand.undo()?;
    assert_eq!(stand.written("queue", "fixes"), None);
    assert!(stand.shows("до 3 раз")?);
    Ok(())
}

#[test]
fn a_row_switched_off_calls_at_once() -> Result<()> {
    let mut stand = open_fix("off", "{}")?;
    assert!(!stand.shows("сразу зовёт вас")?);

    stand.press("Упал полный прогон: чинить самой")?;
    assert_eq!(stand.written("queue", "whole_fixes"), Some(0.into()));
    assert!(stand.shows("сразу зовёт вас")?, "{:?}", stand.names()?);

    stand.undo()?;
    assert_eq!(stand.written("queue", "whole_fixes"), None);
    assert!(!stand.shows("сразу зовёт вас")?);
    Ok(())
}

#[test]
fn fewer_review_rounds_ask_first() -> Result<()> {
    let mut stand = open_fix("rounds", "{}")?;

    stand.press("Ревью нашло замечания: меньше")?;
    assert_eq!(stand.written("review", "rounds"), None, "без согласия на диске как было");
    assert!(stand.shows("ослабит проверки")?, "{:?}", stand.names()?);
    assert!(stand.shows("до 3 кругов")?);

    stand.press("Ослабить")?;
    assert_eq!(stand.written("review", "rounds"), Some(2.into()));
    assert!(stand.shows("до 2 кругов")?);
    Ok(())
}

#[test]
fn a_limit_the_project_decided_is_not_rewritten() -> Result<()> {
    let mut stand = open_fix("theirs", r#"{"queue": {"fixes": 1}}"#)?;
    assert!(stand.shows("до 1 раза")?, "{:?}", stand.names()?);
    assert!(stand.shows("задано в проекте")?);

    stand.press("Проверка не прошла: больше")?;
    stand.press("Проверка не прошла: чинить самой").ok();
    assert_eq!(stand.written("queue", "fixes"), None);
    assert!(stand.shows("до 1 раза")?);
    Ok(())
}
