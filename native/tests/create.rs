//! «Новая задача»: черновик, что дописывает модель, и запись в настоящее хранилище.
mod common;

use std::sync::{Arc, mpsc};

use anyhow::{Result, ensure};
use bdvr::board::Board;
use bdvr::forest::Target;
use bdvr::store::Store;
use bdvr::tasks::{Door, Kind as Held};
use bdvr_native::app::Live;
use bdvr_native::create::Kind;
use bdvr_native::state::{Foresee, Place, Room};
use common::{Desk, Ready, Screen};
use gpui::prelude::*;
use gpui::{ExternalPaths, FileDropEvent, Keystroke, PlatformInput, point, px};
use serde_json::json;

const SIZE: (u32, u32) = (1428, 866);

/// Свой проект во временной папке; она убирается вместе с ним.
struct Shop {
    home: std::path::PathBuf,
    door: Door,
}

impl Drop for Shop {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

impl Shop {
    fn new(name: &str) -> Result<(Self, Live)> {
        let home = std::env::temp_dir().join(format!("bdvr-native-create-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let project = home.join("shop");
        std::fs::create_dir_all(project.join(".bdvr"))?;
        std::fs::write(project.join(".bdvr/config.json"), r#"{"tasks": {"store": "own"}}"#)?;
        let git = std::process::Command::new("git").args(["init", "-q"]).current_dir(&project).status()?;
        ensure!(git.success(), "git init");
        Store::create(&home.join(".config/bdvr"), &project, "shop", "Анна")?;
        Board::open(&home.join(".config/bdvr"), &project)?;
        let door = Door::of(&home, &project)?;
        ensure!(door.kind() == Held::Own, "хранилище не своё");
        let (wake, _) = mpsc::channel();
        let place = Place { home: home.clone(), project };
        Ok((Self { home, door }, Live { wake, alive: Arc::new(()), place, source: None }))
    }

    fn titles(&self) -> Result<Vec<String>> {
        Ok(self.door.list()?.into_iter().map(|i| i.title).collect())
    }
}

/// Окно с очередью макета поверх настоящего проекта; модель и прогноз отвечают заготовленным.
fn desk(name: &str, answers: serde_json::Value) -> Result<(Shop, Desk)> {
    let (shop, live) = Shop::new(name)?;
    let mut desk = Desk::open_with(Screen::read("Main")?, false, SIZE, Some(live), None)?;
    let state = desk.shared()?.state;
    desk.update(|cx| state.update(cx, |state, _| state.foresee_by(Arc::new(Ready(json!(null), Vec::new(), answers)))));
    Ok((shop, desk))
}

fn room(desk: &mut Desk) -> Result<Room> {
    let state = desk.shared()?.state;
    Ok(desk.update(|cx| state.read(cx).room()))
}

fn go(desk: &mut Desk, to: Room) -> Result<()> {
    let state = desk.shared()?.state;
    desk.update(|cx| {
        state.update(cx, |state, cx| {
            state.go_to(to);
            cx.notify();
        })
    });
    desk.settle()
}

fn kind(desk: &mut Desk, to: Kind) -> Result<()> {
    let window = desk.window();
    desk.update(|cx| {
        window.update(cx, |root, _, cx| {
            let create = root.create().clone();
            create.update(cx, |create, cx| create.kind(to, cx));
        })
    })?;
    desk.settle()
}

fn click_spot(desk: &mut Desk, id: &str) -> Result<()> {
    let Some((x, y)) = desk.spot(id)? else { anyhow::bail!("нет {id}") };
    desk.click(x, y)
}

fn title(desk: &mut Desk) -> Result<String> {
    desk.draft(|draft, cx| draft.named(cx))
}

fn criteria(desk: &mut Desk) -> Result<Vec<String>> {
    desk.draft(|draft, cx| draft.criteria(cx))
}

fn labels(shop: &Shop, title: &str) -> Result<Vec<String>> {
    let issues = shop.door.list()?;
    let found = issues.into_iter().find(|i| i.title == title);
    Ok(found.map(|i| i.labels).unwrap_or_default())
}

/// Название, потом критерий: курсор в строке своего критерия.
fn filled(desk: &mut Desk, name: &str) -> Result<()> {
    desk.key("cmd-n")?;
    desk.type_text(name)?;
    click_spot(desk, "own")?;
    desk.type_text("Чек приходит")?;
    desk.key("enter")
}

#[test]
fn cmd_n_opens_the_screen_and_cmd_enter_writes_only_a_whole_task() -> Result<()> {
    let (shop, mut desk) = desk("write", json!({}))?;
    desk.key("cmd-n")?;
    assert_eq!(room(&mut desk)?, Room::Create);
    desk.type_text("Чинить чек")?;
    assert_eq!(title(&mut desk)?, "Чинить чек");
    // Без критериев запись выключена и сказано почему.
    assert!(desk.draft(|d, cx| d.missing(cx))?.is_some_and(|m| m.starts_with("Нет критериев")));
    desk.key("cmd-enter")?;
    assert_eq!(shop.titles()?, Vec::<String>::new());

    click_spot(&mut desk, "own")?;
    desk.type_text("Чек приходит")?;
    desk.key("enter")?;
    desk.type_text("Сумма в нём верна")?;
    desk.key("enter")?;
    assert_eq!(criteria(&mut desk)?, ["Чек приходит", "Сумма в нём верна"]);
    desk.key("cmd-enter")?;
    assert_eq!(shop.titles()?, ["Чинить чек"]);
    // «По правилу» — без своей метки режима.
    assert_eq!(labels(&shop, "Чинить чек")?, Vec::<String>::new());
    // Записанное ушло из формы, окно вернулось, откуда пришли.
    assert_eq!(room(&mut desk)?, Room::Queue);
    desk.key("cmd-n")?;
    assert_eq!(title(&mut desk)?, "");
    assert_eq!(criteria(&mut desk)?, Vec::<String>::new());
    Ok(())
}

#[test]
fn the_draft_outlives_leaving_and_the_queue_keys_work_again() -> Result<()> {
    let (_shop, mut desk) = desk("draft", json!({}))?;
    filled(&mut desk, "Корзина")?;
    go(&mut desk, Room::Tasks)?;
    go(&mut desk, Room::Create)?;
    assert_eq!((title(&mut desk)?, criteria(&mut desk)?), ("Корзина".to_owned(), vec!["Чек приходит".to_owned()]));
    desk.key("escape")?;
    assert_eq!(room(&mut desk)?, Room::Tasks);
    // Курсор не остался в спрятанной форме: ⌘1 ведёт в очередь.
    go(&mut desk, Room::Queue)?;
    desk.key("cmd-n")?;
    assert_eq!(room(&mut desk)?, Room::Create);
    desk.type_text(" на всех")?;
    assert_eq!(title(&mut desk)?, "Корзина на всех");
    Ok(())
}

#[test]
fn what_the_model_proposes_is_taken_one_by_one_or_whole() -> Result<()> {
    let answers = json!({"proposal": {"criteria": ["Первое", "Второе", "Третье"], "files": ["src/cart.rs"],
        "complexity": "hard", "risky": false}});
    let (_shop, mut desk) = desk("proposal", answers)?;
    desk.key("cmd-n")?;
    desk.type_text("Корзина")?;
    click_spot(&mut desk, "fill")?;
    assert_eq!(criteria(&mut desk)?, Vec::<String>::new());
    click_spot(&mut desk, "take-1")?;
    assert_eq!(criteria(&mut desk)?, ["Второе"]);
    assert_eq!(desk.draft(|d, _| d.proposal.as_ref().map(|p| p.criteria.len()))?, Some(2));
    click_spot(&mut desk, "take-all")?;
    assert_eq!(criteria(&mut desk)?, ["Второе", "Первое", "Третье"]);
    assert_eq!(desk.draft(|d, _| (d.files.clone(), d.proposal.is_some()))?, (vec!["src/cart.rs".to_owned()], false));
    Ok(())
}

#[test]
fn a_late_answer_of_the_model_leaves_a_renamed_draft_alone() -> Result<()> {
    let answers = json!({"proposal": {"criteria": ["Старое"], "files": [], "complexity": "simple", "risky": false}});
    let (_shop, mut desk) = desk("late", answers)?;
    desk.key("cmd-n")?;
    desk.type_text("Корзина")?;
    // Название меняется раньше, чем приходит ответ.
    let window = desk.window();
    desk.update(|cx| {
        window.update(cx, |root, _, cx| {
            let create = root.create().clone();
            create.update(cx, |create, cx| {
                create.ask(cx);
                let field = create.draft().title.clone();
                field.update(cx, |field, cx| field.set_text("Касса", cx));
            });
        })
    })?;
    desk.settle()?;
    assert_eq!(desk.draft(|d, _| (d.proposal.is_some(), d.trouble.is_some()))?, (false, true));
    Ok(())
}

#[test]
fn a_task_that_exists_is_named_and_written_only_on_consent() -> Result<()> {
    let answers = json!({"alike": {"id": "shop-1", "title": "Чинить чек", "done": false}});
    let (shop, mut desk) = desk("alike", answers)?;
    shop.door.add(&Target::Project, "Чинить чек", "")?;
    filled(&mut desk, "Чинить чек")?;
    desk.wait(400)?;
    assert_eq!(desk.draft(|d, cx| d.alike(cx).map(|a| a.id.clone()))?, Some("shop-1".to_owned()));
    desk.key("cmd-enter")?;
    assert_eq!(shop.titles()?.len(), 1);
    click_spot(&mut desk, "alike-other")?;
    desk.key("cmd-enter")?;
    assert_eq!(shop.titles()?.len(), 2);
    Ok(())
}

#[test]
fn enter_before_the_search_for_a_twin_answered_still_does_not_write_it() -> Result<()> {
    let answers = json!({"alike": {"id": "shop-1", "title": "Чинить чек", "done": true}});
    let (shop, mut desk) = desk("alike-fast", answers)?;
    filled(&mut desk, "Чинить чек")?;
    desk.key("cmd-enter")?;
    assert_eq!(shop.titles()?, Vec::<String>::new());
    assert!(desk.draft(|d, cx| d.alike(cx).is_some())?);
    Ok(())
}

#[test]
fn a_bug_needs_a_title_only_and_takes_a_dropped_file() -> Result<()> {
    let (shop, mut desk) = desk("bug", json!({}))?;
    desk.key("cmd-n")?;
    kind(&mut desk, Kind::Bug)?;
    desk.type_text("Заказ не оформляется")?;
    let log = shop.home.join("laravel.log");
    std::fs::write(&log, "DivisionByZeroError\n")?;
    let mut paths = ExternalPaths::default();
    paths.0.push(log.clone());
    let at = point(px(500.), px(500.));
    let window = desk.window();
    for event in [FileDropEvent::Entered { position: at, paths }, FileDropEvent::Submit { position: at }] {
        desk.update(|cx| {
            cx.update_window(window.into(), |_, window, cx| window.dispatch_event(PlatformInput::FileDrop(event), cx))
        })?;
        desk.settle()?;
    }
    assert_eq!(desk.draft(|d, _| d.dropped.clone())?, Some(log));
    desk.key("cmd-enter")?;
    assert_eq!(shop.titles()?, ["Заказ не оформляется"]);
    let issues = shop.door.list()?;
    assert!(issues[0].description.contains("laravel.log"), "{}", issues[0].description);
    Ok(())
}

#[test]
fn big_work_is_cut_edited_and_written_as_an_epic() -> Result<()> {
    let part = |title: &str, after: &[usize]| {
        json!({"title": title, "what": "Что сделать", "criteria": ["Готово"], "complexity": "simple",
            "risky": false, "after": after})
    };
    let answers = json!({"parts": [part("Схема", &[]), part("Лишняя", &[]), part("Экран", &[0, 1])]});
    let (shop, mut desk) = desk("big", answers)?;
    desk.key("cmd-n")?;
    kind(&mut desk, Kind::Big)?;
    desk.type_text("Личный кабинет")?;
    desk.key("cmd-enter")?;
    assert_eq!(shop.titles()?, Vec::<String>::new());
    click_spot(&mut desk, "fill")?;
    assert_eq!(desk.draft(|d, _| d.parts.len())?, 3);
    click_spot(&mut desk, "drop-part-1")?;
    assert_eq!(desk.draft(|d, _| d.parts[1].after.clone())?, [0]);
    let window = desk.window();
    desk.update(|cx| {
        window.update(cx, |root, _, cx| {
            let field = root.create().read(cx).draft().parts[1].title.clone();
            field.update(cx, |field, cx| field.set_text("Экран кабинета", cx));
        })
    })?;
    desk.key("cmd-enter")?;
    let mut titles = shop.titles()?;
    titles.sort();
    assert_eq!(titles, ["Личный кабинет", "Схема", "Экран кабинета"]);
    Ok(())
}

#[test]
fn the_chosen_mode_reaches_the_written_task() -> Result<()> {
    for (mode, name, wanted) in [
        ("mode-1", "auto", "mode:auto"),
        ("mode-2", "stop", "stop:merge"),
        ("mode-3", "steps", "mode:steps"),
        ("mode-4", "mine", "mode:mine"),
    ] {
        let (shop, mut desk) = desk(name, json!({}))?;
        filled(&mut desk, "Чек")?;
        click_spot(&mut desk, mode)?;
        click_spot(&mut desk, "write")?;
        assert!(labels(&shop, "Чек")?.iter().any(|l| l == wanted), "{name}: {:?}", labels(&shop, "Чек")?);
    }
    Ok(())
}

#[test]
fn another_project_gets_the_typed_words_without_what_was_learned_about_the_first() -> Result<()> {
    let answers =
        json!({"proposal": {"criteria": ["Первое"], "files": ["a.rs"], "complexity": "hard", "risky": false}});
    let (shop, mut desk) = desk("switch", answers)?;
    filled(&mut desk, "Чек")?;
    click_spot(&mut desk, "fill")?;
    let state = desk.shared()?.state;
    let place = Place { home: shop.home.clone(), project: shop.home.join("blog") };
    desk.update(|cx| {
        state.update(cx, |state, cx| {
            state.moved(mpsc::channel().0, place);
            cx.notify();
        })
    });
    desk.settle()?;
    assert!(!desk.draft(|d, _| d.proposal.is_some())?);
    assert_eq!((title(&mut desk)?, criteria(&mut desk)?), ("Чек".to_owned(), vec!["Чек приходит".to_owned()]));
    Ok(())
}

/// Нажимает, не дожидаясь ответа хранилища: `key` у стола ждал бы его.
fn unanswered(desk: &mut Desk, key: &'static str) -> Result<()> {
    let window = desk.window();
    let key = Keystroke::parse(key)?;
    desk.update(|cx| cx.update_window(window.into(), |_, window, cx| window.dispatch_keystroke(key, cx)))?;
    Ok(())
}

#[test]
fn a_second_cmd_enter_does_not_write_the_task_twice_even_after_leaving_the_project() -> Result<()> {
    let (shop, mut desk) = desk("twice", json!({}))?;
    filled(&mut desk, "Чек")?;
    unanswered(&mut desk, "cmd-enter")?;
    unanswered(&mut desk, "cmd-enter")?;
    let state = desk.shared()?.state;
    let place = |name: &str| Place { home: shop.home.clone(), project: shop.home.join(name) };
    let (blog, back) = (place("blog"), place("shop"));
    desk.update(|cx| state.update(cx, |state, _| state.moved(mpsc::channel().0, blog)));
    desk.settle()?;
    desk.update(|cx| state.update(cx, |state, _| state.moved(mpsc::channel().0, back)));
    desk.settle()?;
    assert_eq!(shop.titles()?, ["Чек"]);
    // Записанное из формы убрано, хотя ответ пришёл в другом проекте.
    assert_eq!(title(&mut desk)?, "");
    Ok(())
}

/// Открывает соседний проект, не дожидаясь ответа на запись.
fn move_to(desk: &mut Desk, shop: &Shop, name: &str) -> Result<()> {
    let state = desk.shared()?.state;
    let place = Place { home: shop.home.clone(), project: shop.home.join(name) };
    desk.update(|cx| {
        state.update(cx, |state, cx| {
            state.moved(mpsc::channel().0, place);
            cx.notify();
        })
    });
    Ok(())
}

/// Части, файлы и журналы прежнего проекта программа убирает сама: это не правка человека.
#[test]
fn what_leaving_the_project_erases_itself_does_not_keep_the_written_task_in_the_form() -> Result<()> {
    let part = |title: &str| {
        json!({"title": title, "what": "Что сделать", "criteria": ["Готово"], "complexity": "simple",
            "risky": false, "after": []})
    };
    let file = std::env::temp_dir().join(format!("bdvr-native-create-log-{}", std::process::id()));
    std::fs::write(&file, "DivisionByZeroError\n")?;
    let log = json!({"name": "laravel.log", "path": file, "error": "DivisionByZeroError",
        "at": "2026-12-25T10:00:00Z"});
    let answers = json!({"parts": [part("Схема"), part("Экран")], "form": {"log": log, "epics": []},
        "proposal": {"criteria": [], "files": ["a.rs"], "complexity": "hard", "risky": false}});
    for (name, what) in [("gone-parts", Kind::Big), ("gone-files", Kind::Task), ("gone-log", Kind::Bug)] {
        let (shop, mut desk) = desk(name, answers.clone())?;
        // У бага и большой работы строки критерия нет: курсор остался бы в спрятанном поле.
        if what != Kind::Task {
            desk.key("cmd-n")?;
            kind(&mut desk, what)?;
            desk.type_text("Чек")?;
        } else {
            filled(&mut desk, "Чек")?;
            kind(&mut desk, what)?;
        }
        if what != Kind::Bug {
            click_spot(&mut desk, "fill")?;
        }
        if what == Kind::Task {
            click_spot(&mut desk, "take-all")?;
        }
        unanswered(&mut desk, "cmd-enter")?;
        move_to(&mut desk, &shop, "blog")?;
        desk.settle()?;
        assert!(shop.titles()?.iter().any(|t| t == "Чек"), "{name}");
        assert_eq!((title(&mut desk)?, desk.draft(|d, _| d.trouble.clone())?), (String::new(), None), "{name}");
    }
    std::fs::remove_file(file)?;
    Ok(())
}

#[test]
fn nothing_is_written_while_time_is_moved() -> Result<()> {
    let (shop, mut desk) = desk("moved", json!({}))?;
    filled(&mut desk, "Чек")?;
    let state = desk.shared()?.state;
    let at = jiff::Timestamp::now() - jiff::SignedDuration::from_hours(1);
    desk.update(|cx| {
        state.update(cx, |state, _| state.see(Some((at, (|v, _, _| v.clone()) as Foresee))));
    });
    desk.key("cmd-enter")?;
    assert_eq!(shop.titles()?, Vec::<String>::new());
    desk.update(|cx| state.update(cx, |state, _| state.see(None)));
    desk.key("cmd-enter")?;
    assert_eq!(shop.titles()?, ["Чек"]);
    Ok(())
}

/// Название задачи, пока она пишется: форма проекта на это время закрыта.
fn writing(desk: &mut Desk) -> Result<Option<String>> {
    let window = desk.window();
    desk.update(|cx| window.update(cx, |root, _, cx| root.create().read(cx).writing(cx)))
}

/// Что в форме: название, свои критерии и причина, по которой не записано.
fn form(desk: &mut Desk) -> Result<(String, Vec<String>, bool)> {
    Ok((title(desk)?, criteria(desk)?, desk.draft(|d, _| d.trouble.is_some())?))
}

fn empty() -> (String, Vec<String>, bool) {
    (String::new(), Vec::new(), false)
}

fn whole(name: &str, refused: bool) -> (String, Vec<String>, bool) {
    (name.to_owned(), vec!["Чек приходит".to_owned()], refused)
}

/// Открывает соседний проект и ждёт всех ответов.
fn settle_in(desk: &mut Desk, shop: &Shop, name: &str) -> Result<()> {
    move_to(desk, shop, name)?;
    desk.settle()
}

#[test]
fn the_form_is_closed_while_the_task_is_written() -> Result<()> {
    let (shop, mut desk) = desk("closed", json!({}))?;
    filled(&mut desk, "Чек")?;
    unanswered(&mut desk, "cmd-enter")?;
    let window = desk.window();
    let log = shop.home.join("laravel.log");
    let mut paths = ExternalPaths::default();
    paths.0.push(log);
    let at = point(px(500.), px(500.));
    // Курсор в спрятанном поле не остаётся, второе ⌘Enter, вид и брошенный файл ничего не делают.
    for event in [FileDropEvent::Entered { position: at, paths }, FileDropEvent::Submit { position: at }] {
        desk.update(|cx| {
            cx.update_window(window.into(), |_, window, cx| window.dispatch_event(PlatformInput::FileDrop(event), cx))
        })?;
    }
    desk.update(|cx| {
        window.update(cx, |root, _, cx| {
            let create = root.create().clone();
            create.update(cx, |create, cx| create.kind(Kind::Bug, cx));
        })
    })?;
    assert_eq!(writing(&mut desk)?, Some("Чек".to_owned()));
    assert_eq!(form(&mut desk)?, empty());
    assert_eq!(desk.draft(|d, _| (d.kind, d.dropped.clone()))?, (Kind::Task, None));
    // Уйти из закрытой формы можно.
    unanswered(&mut desk, "escape")?;
    assert_eq!(room(&mut desk)?, Room::Queue);
    desk.settle()?;
    assert_eq!(shop.titles()?, ["Чек"]);
    // Записана: отправленное забыто, окно вернулось, откуда пришли.
    assert_eq!((writing(&mut desk)?, room(&mut desk)?), (None, Room::Queue));
    desk.key("cmd-n")?;
    assert_eq!(form(&mut desk)?, empty());
    Ok(())
}

/// Поля закрытой формы не нарисованы: курсор в них оставил бы окно без клавиш.
#[test]
fn keys_work_when_a_closed_form_is_asked_for_a_new_task() -> Result<()> {
    let (shop, mut desk) = desk("asked-closed", json!({}))?;
    filled(&mut desk, "Чек")?;
    unanswered(&mut desk, "cmd-enter")?;
    unanswered(&mut desk, "escape")?;
    unanswered(&mut desk, "cmd-n")?;
    assert_eq!((writing(&mut desk)?, room(&mut desk)?), (Some("Чек".to_owned()), Room::Create));
    unanswered(&mut desk, "escape")?;
    assert_eq!(room(&mut desk)?, Room::Queue);
    unanswered(&mut desk, "cmd-n")?;
    desk.settle()?;
    assert_eq!(shop.titles()?, ["Чек"]);
    assert_eq!(room(&mut desk)?, Room::Queue);
    desk.key("cmd-n")?;
    assert_eq!(room(&mut desk)?, Room::Create);
    Ok(())
}

#[test]
fn keys_work_when_the_kind_hides_the_field_with_the_cursor() -> Result<()> {
    let (_shop, mut desk) = desk("hidden-field", json!({}))?;
    desk.key("cmd-n")?;
    let window = desk.window();
    desk.update(|cx| {
        window.update(cx, |root, window, cx| {
            let details = root.create().read(cx).draft().details.clone();
            window.focus(&gpui::Focusable::focus_handle(&details, cx), cx);
        })
    })?;
    desk.settle()?;
    kind(&mut desk, Kind::Bug)?;
    desk.key("escape")?;
    assert_eq!(room(&mut desk)?, Room::Queue);
    desk.key("cmd-n")?;
    assert_eq!(room(&mut desk)?, Room::Create);
    Ok(())
}

#[test]
fn another_project_gets_an_open_empty_form_and_keeps_what_is_typed_there() -> Result<()> {
    for (name, typed_there) in [("away-empty", false), ("away-typed", true)] {
        let (shop, mut desk) = desk(name, json!({}))?;
        filled(&mut desk, "Чек")?;
        unanswered(&mut desk, "cmd-enter")?;
        move_to(&mut desk, &shop, "blog")?;
        assert_eq!((writing(&mut desk)?, form(&mut desk)?), (None, empty()), "{name}");
        // Вернулись до ответа — форма снова закрыта.
        move_to(&mut desk, &shop, "shop")?;
        assert_eq!(writing(&mut desk)?, Some("Чек".to_owned()), "{name}");
        move_to(&mut desk, &shop, "blog")?;
        if typed_there {
            let window = desk.window();
            desk.update(|cx| {
                window.update(cx, |root, _, cx| {
                    let field = root.create().read(cx).draft().title.clone();
                    field.update(cx, |field, cx| field.set_text("Корзина", cx));
                })
            })?;
        }
        desk.settle()?;
        assert_eq!(shop.titles()?, ["Чек"]);
        let typed = if typed_there { "Корзина" } else { "" };
        for project in ["blog", "shop", "news"] {
            settle_in(&mut desk, &shop, project)?;
            assert_eq!(writing(&mut desk)?, None, "{name} {project}");
            assert_eq!(form(&mut desk)?, (typed.to_owned(), Vec::new(), false), "{name} {project}");
        }
    }
    Ok(())
}

/// Отказ хранилища и похожая задача возвращают всё отправленное в форму своего проекта.
#[test]
fn what_was_not_written_returns_to_the_form_of_its_project_only() -> Result<()> {
    let alike = json!({"alike": {"id": "shop-1", "title": "Чек", "done": false}});
    for (name, refused, away) in [
        ("refused-here", true, false),
        ("refused-away", true, true),
        ("alike-here", false, false),
        ("alike-away", false, true),
    ] {
        let (shop, mut desk) = desk(name, if refused { json!({}) } else { alike.clone() })?;
        // Задач проекта `blog` нет: записывать туда некуда.
        let own = if refused { "blog" } else { "shop" };
        // Переход отнимает у окна заготовленный ответ о похожей, поэтому в свой проект не переходят.
        if refused {
            settle_in(&mut desk, &shop, own)?;
        }
        filled(&mut desk, "Чек")?;
        unanswered(&mut desk, "cmd-enter")?;
        if away {
            move_to(&mut desk, &shop, "news")?;
        }
        desk.settle()?;
        if away {
            assert_eq!(form(&mut desk)?, empty(), "{name}");
            settle_in(&mut desk, &shop, own)?;
        }
        assert_eq!(form(&mut desk)?, whole("Чек", refused), "{name}");
        assert_eq!(desk.draft(|d, cx| d.alike(cx).is_some())?, !refused, "{name}");
        // Вернувшееся остаётся за своим проектом, причина тоже.
        settle_in(&mut desk, &shop, "news")?;
        assert_eq!(form(&mut desk)?, empty(), "{name}");
        settle_in(&mut desk, &shop, own)?;
        assert_eq!(form(&mut desk)?, whole("Чек", refused), "{name}");
        assert_eq!(shop.titles()?, Vec::<String>::new(), "{name}");
    }
    Ok(())
}

#[test]
fn the_returned_draft_is_written_and_what_was_typed_elsewhere_comes_back() -> Result<()> {
    let (shop, mut desk) = desk("resend", json!({"alike": {"id": "shop-1", "title": "Чек", "done": false}}))?;
    filled(&mut desk, "Чек")?;
    unanswered(&mut desk, "cmd-enter")?;
    move_to(&mut desk, &shop, "blog")?;
    desk.settle()?;
    desk.key("cmd-n")?;
    desk.type_text("Корзина")?;
    settle_in(&mut desk, &shop, "shop")?;
    assert_eq!(form(&mut desk)?, whole("Чек", false));
    desk.key("cmd-n")?;
    click_spot(&mut desk, "alike-other")?;
    desk.key("cmd-enter")?;
    assert_eq!(shop.titles()?, ["Чек"]);
    for project in ["shop", "blog"] {
        settle_in(&mut desk, &shop, project)?;
        assert_eq!(form(&mut desk)?, ("Корзина".to_owned(), Vec::new(), false), "{project}");
    }
    Ok(())
}

/// Отправили в двух проектах: ответ одного не говорит за другой и не трогает его.
#[test]
fn two_projects_waiting_at_once_each_get_their_own_answer() -> Result<()> {
    let (shop, mut desk) = desk("both", json!({}))?;
    filled(&mut desk, "Чек")?;
    unanswered(&mut desk, "cmd-enter")?;
    move_to(&mut desk, &shop, "blog")?;
    // Переход уводит в очередь: в форму возвращаются ⌘N.
    unanswered(&mut desk, "cmd-n")?;
    filled_unsettled(&mut desk, "Корзина")?;
    unanswered(&mut desk, "cmd-enter")?;
    assert_eq!(writing(&mut desk)?, Some("Корзина".to_owned()));
    desk.settle()?;
    assert_eq!(shop.titles()?, ["Чек"]);
    assert_eq!(form(&mut desk)?, whole("Корзина", true));
    settle_in(&mut desk, &shop, "shop")?;
    assert_eq!((writing(&mut desk)?, form(&mut desk)?), (None, empty()));
    Ok(())
}

/// Набирает в открытой форме, не дожидаясь ответа на прежнюю запись: `key` у стола ждал бы его.
fn filled_unsettled(desk: &mut Desk, name: &str) -> Result<()> {
    let window = desk.window();
    desk.update(|cx| {
        window.update(cx, |root, _, cx| {
            let create = root.create().read(cx);
            let (title, own) = (create.draft().title.clone(), create.draft().own.clone());
            title.update(cx, |field, cx| field.set_text(name, cx));
            own.update(cx, |field, cx| field.set_text("Чек приходит", cx));
        })
    })?;
    Ok(())
}

/// Правит поле критерия, взятое до нажатия: где бы этот черновик ни был после него.
fn edit_after_send(desk: &mut Desk) -> Result<()> {
    let field = desk.draft(|d, _| d.criteria[0].clone())?;
    unanswered(desk, "cmd-enter")?;
    desk.update(|cx| field.update(cx, |field, cx| field.set_text("Чек приходит за минуту", cx)));
    Ok(())
}

/// Замечание ревью: о записанной задаче не говорят над следующей, ещё не записанной.
#[test]
fn a_task_typed_after_a_written_one_is_not_called_written() -> Result<()> {
    let (shop, mut desk) = desk("next-one", json!({}))?;
    filled(&mut desk, "Чек")?;
    edit_after_send(&mut desk)?;
    desk.settle()?;
    let title = desk.draft(|d, _| d.title.clone())?;
    for text in ["", "Корзина"] {
        desk.update(|cx| title.update(cx, |field, cx| field.set_text(text, cx)));
    }
    settle_in(&mut desk, &shop, "blog")?;
    settle_in(&mut desk, &shop, "shop")?;
    assert_eq!(desk.draft(|d, cx| (d.named(cx), d.trouble.clone()))?, ("Корзина".to_owned(), None));
    Ok(())
}

/// Замечание ревью: записанная задача не остаётся в форме, что бы ни нажали дальше.
#[test]
fn a_written_task_is_not_left_in_the_form_whatever_comes_next() -> Result<()> {
    let (shop, mut desk) = desk("next-press", json!({}))?;
    filled(&mut desk, "Чек")?;
    edit_after_send(&mut desk)?;
    move_to(&mut desk, &shop, "blog")?;
    unanswered(&mut desk, "cmd-n")?;
    unanswered(&mut desk, "cmd-enter")?;
    desk.settle()?;
    for project in ["news", "blog", "shop"] {
        settle_in(&mut desk, &shop, project)?;
        assert_eq!(form(&mut desk)?, empty(), "{project}");
    }
    assert_eq!(shop.titles()?, ["Чек"]);
    Ok(())
}

#[test]
fn an_urgent_bug_is_written_with_the_urgent_mark() -> Result<()> {
    let (shop, mut desk) = desk("urgent", json!({}))?;
    desk.key("cmd-n")?;
    kind(&mut desk, Kind::Bug)?;
    desk.type_text("Заказ не оформляется")?;
    click_spot(&mut desk, "urgent")?;
    desk.key("cmd-enter")?;
    assert_eq!(labels(&shop, "Заказ не оформляется")?, ["urgent"]);
    assert_eq!(shop.door.list()?[0].priority, 0);
    Ok(())
}
