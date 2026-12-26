//! Панель слева: «Сейчас», «Дальше», лимит, ширина, выбор проекта и новая задача.
mod common;

use std::process::Command;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc;

use anyhow::{Context as _, Result};
use bdvr::board::Board;
use bdvr::store::Store;
use bdvr::view::Limit;
use bdvr_desk::projects::Project;
use bdvr_native::app::Live;
use bdvr_native::side::{BarPart, MAX, MIN, WIDTH, bar, elapsed, names, said, when};
use bdvr_native::state::{Foresee, Place, Switch};
use common::{Desk, Screen};
use gpui::MouseButton;
use jiff::{SignedDuration, Timestamp};

const SIZE: (u32, u32) = (1440, 900);
const MARGIN: f32 = 8.;
/// Переключатель «сама» на экране «Main».
const CHAIN: (f32, f32) = (227., 426.);
const COMPACT: f32 = if cfg!(target_os = "macos") { 76. } else { 56. };

fn main_screen() -> Result<Screen> {
    Screen::read("Main")
}

fn now() -> Timestamp {
    "2026-12-24T14:21:00+05:00".parse().expect("время макета")
}

fn folder(name: &str) -> std::path::PathBuf {
    let folder = std::env::temp_dir().join(format!("bdvr-native-side-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("папка");
    folder
}

#[test]
fn the_bar_has_a_segment_per_task_and_shares_when_the_queue_is_long() -> Result<()> {
    let mut view = main_screen()?.view;
    let apart = bar(&view);
    assert_eq!(apart.len(), 7);
    assert!(apart.iter().all(|&(_, share)| share == 1));
    assert_eq!(apart.iter().filter(|(part, _)| *part == BarPart::You).count(), 1);

    view.progress.as_mut().context("прогресс")?.parts = [20, 0, 1, 2, 10];
    assert_eq!(bar(&view), [(BarPart::Done, 20), (BarPart::You, 1), (BarPart::Agent, 2), (BarPart::Track, 10)]);
    Ok(())
}

#[test]
fn a_running_task_says_how_long_is_left_and_without_a_forecast_how_long_it_runs() -> Result<()> {
    let view = main_screen()?.view;
    let code = view.now.iter().find(|t| t.id == "shop-pay.4").context("задача")?;
    let ahead = view.forecast.iter().flat_map(|f| f.places.iter().flatten());
    let ahead = ahead.into_iter().find(|a| format!("{:?}", a.what).contains("shop-pay.4")).context("шаг")?;
    let (words, done) = said(code, Some(ahead), false, now());
    assert_eq!(words, "пишет код, ещё 3\u{a0}мин");
    assert_eq!(done, Some(0.5));
    assert_eq!(said(code, None, false, now()), ("пишет код, 3\u{a0}мин".into(), None));
    Ok(())
}

#[test]
fn next_says_the_time_only_while_the_queue_starts_it_itself() -> Result<()> {
    let view = main_screen()?.view;
    let next = view.next.first().context("дальше")?;
    assert!(when(&view, next, true, now()).starts_with("в "));
    assert_eq!(when(&view, next, false, now()), format!("{}\u{a0}зад.", next.left));
    Ok(())
}

#[test]
fn the_week_mark_stands_where_the_week_has_got_to() {
    let limit = |resets: &str| Limit { used: 10, resets: resets.parse().expect("время") };
    let week = 7 * 24;
    assert_eq!(elapsed(&limit("2026-12-28T02:21:00+05:00"), week, now()), 0.5);
    assert_eq!(elapsed(&limit("2026-12-24T10:00:00+05:00"), week, now()), 1.);
    assert_eq!(elapsed(&limit("2027-01-24T10:00:00+05:00"), week, now()), 0.);
}

#[test]
fn projects_of_one_name_are_told_apart_by_the_folder_above() {
    let at = |path: &str| Project { path: path.into(), running: false, chosen: false };
    let all = [at("/work/shop"), at("/old/shop"), at("/work/blog")];
    assert_eq!(names(&all), ["shop — work", "shop — old", "blog"]);
}

#[test]
fn the_edge_drags_the_width_and_the_window_remembers_it() -> Result<()> {
    let memory = folder("width").join("panel");
    let open = || Desk::open_with(main_screen()?, false, SIZE, None, Some(memory.clone()));
    let mut desk = open()?;
    assert_eq!(desk.panel(1440.)?, WIDTH + MARGIN);
    let edge = MARGIN + WIDTH - 2.;
    desk.drag(MouseButton::Left, (edge, 400.), (MARGIN + 300. - (edge), 0.))?;
    assert_eq!(desk.panel(1440.)?, 300. + MARGIN);
    assert_eq!(open()?.panel(1440.)?, 300. + MARGIN, "после перезапуска");

    desk.drag(MouseButton::Left, (MARGIN + 298., 400.), (MARGIN + 900. - (MARGIN + 298.), 0.))?;
    assert_eq!(desk.panel(1440.)?, MAX + MARGIN);
    desk.drag(MouseButton::Left, (MARGIN + MAX - 2., 400.), (MARGIN + MIN - 40. - (MARGIN + MAX - 2.), 0.))?;
    assert_eq!(desk.panel(1440.)?, MIN + MARGIN);
    desk.drag(MouseButton::Left, (MARGIN + MIN - 2., 400.), (MARGIN + 30. - (MARGIN + MIN - 2.), 0.))?;
    assert_eq!(desk.panel(1440.)?, COMPACT + MARGIN, "утянули за край — значки");
    Ok(())
}

#[test]
fn the_button_and_a_narrow_window_fold_the_panel_to_icons() -> Result<()> {
    let mut desk = Desk::open(main_screen()?, false, SIZE)?;
    desk.click(MARGIN + WIDTH - 21., 29.)?;
    assert_eq!(desk.panel(1440.)?, COMPACT + MARGIN);
    desk.key("ctrl-cmd-s")?;
    assert_eq!(desk.panel(1440.)?, WIDTH + MARGIN);
    assert_eq!(desk.panel(999.)?, COMPACT + MARGIN);
    assert_eq!(desk.panel(1000.)?, WIDTH + MARGIN);
    Ok(())
}

/// Свои задачи и очередь соседнего проекта: с этого момента поручения ему доходят.
fn own(home: &std::path::Path, name: &str) -> Result<()> {
    let project = home.join(name);
    std::fs::create_dir_all(&project)?;
    // Свои задачи узнают проект по папке git.
    anyhow::ensure!(Command::new("git").args(["init", "-q"]).current_dir(&project).status()?.success());
    Store::create(&home.join(".config/bdvr"), &project, name, "t")?;
    // Очередь без доски поручений не берёт.
    Board::open(&home.join(".config/bdvr"), &project)?;
    Ok(())
}

/// Проект со своими задачами: настоящий `bd` тест не зовёт.
fn project(name: &str) -> Result<(std::path::PathBuf, Live)> {
    let home = folder(name);
    let project = home.join("shop");
    std::fs::create_dir_all(home.join(".config/bdvr"))?;
    std::fs::write(home.join(".config/bdvr/config.json"), r#"{"tasks": {"store": "own"}}"#)?;
    own(&home, "shop")?;
    // Получателя нет: перечитывать доску в тесте некому.
    let (wake, _) = mpsc::channel();
    let place = Place { home: home.clone(), project };
    Ok((home, Live { wake, alive: Arc::new(()), place, source: None }))
}

/// Окно перешло к соседнему проекту той же домашней папки; ответы при этом не приходят.
fn go_to(desk: &mut Desk, home: &std::path::Path, name: &str) -> Result<()> {
    let state = desk.shared()?.state;
    let place = Place { home: home.to_owned(), project: home.join(name) };
    desk.update(|cx| state.update(cx, |state, _| state.moved(mpsc::channel().0, place)));
    Ok(())
}

/// Пускает окно на час назад, как перетаскивание черты на шкале; `false` — возвращает настоящее.
fn move_time(desk: &mut Desk, moved: bool) -> Result<()> {
    let state = desk.shared()?.state;
    let at = moved.then(|| (now() - SignedDuration::from_hours(1), (|v, _, _| v.clone()) as Foresee));
    desk.update(|cx| state.update(cx, |state, _| state.see(at)));
    Ok(())
}

fn seeing(desk: &mut Desk) -> Result<bool> {
    let state = desk.shared()?.state;
    Ok(desk.update(|cx| state.read(cx).seeing().is_some()))
}

#[test]
fn without_a_queue_the_switch_still_answers() -> Result<()> {
    let open = || Desk::open(main_screen()?, false, SIZE);
    let (mut desk, mut clean) = (open()?, open()?);
    // Щелчок и два щелчка дают разное: нажатое переключатель помнит сам.
    desk.click(CHAIN.0, CHAIN.1)?;
    clean.click(CHAIN.0, CHAIN.1)?;
    clean.click(CHAIN.0, CHAIN.1)?;
    assert!(desk.picture()? != clean.picture()?);
    Ok(())
}

#[test]
fn a_refused_switch_goes_back() -> Result<()> {
    let (home, live) = project("chain-refused")?;
    let shop = live.place.project.clone();
    let mut desk = Desk::open_with(main_screen()?, false, SIZE, Some(live), None)?;
    // У `blog` нет доски: поручению отказывают.
    go_to(&mut desk, &home, "blog")?;
    let state = desk.shared()?.state;
    let view = main_screen()?.view;
    desk.update(|cx| state.update(cx, |state, _| state.show(view)));
    desk.click(CHAIN.0, CHAIN.1)?;

    own(&home, "blog")?;
    let board = Board::open(&home.join(".config/bdvr"), &shop.with_file_name("blog"))?;
    board.set_chain(true)?;
    desk.click(CHAIN.0, CHAIN.1)?;
    assert!(!board.chain()?, "переключатель вернулся: щелчок снова выключает");
    std::fs::remove_dir_all(&home)?;
    Ok(())
}

#[test]
fn the_switch_sends_the_chain_to_the_queue() -> Result<()> {
    let (home, live) = project("chain")?;
    let board = Board::open(&home.join(".config/bdvr"), &live.place.project)?;
    let mut desk = Desk::open_with(main_screen()?, false, SIZE, Some(live), None)?;
    board.set_chain(true)?;
    desk.click(CHAIN.0, CHAIN.1)?;
    assert!(!board.chain()?, "на экране «сама» включена — щелчок выключает");
    // Снимок ещё прежний, а переключатель уже выключен: щелчок включает.
    desk.click(CHAIN.0, CHAIN.1)?;
    assert!(board.chain()?);
    // Под пущенным временем щелчок только возвращает настоящее.
    move_time(&mut desk, true)?;
    desk.click(CHAIN.0, CHAIN.1)?;
    assert!(!seeing(&mut desk)? && board.chain()?);
    desk.click(CHAIN.0, CHAIN.1)?;
    assert!(!board.chain()?);
    std::fs::remove_dir_all(&home)?;
    Ok(())
}

#[test]
fn another_project_is_picked_from_the_menu_without_a_restart() -> Result<()> {
    let (home, live) = project("pick")?;
    let mut desk = Desk::open_with(main_screen()?, false, SIZE, Some(live), None)?;
    let shared = desk.shared()?;
    let asked = std::rc::Rc::new(std::cell::RefCell::new(None));
    let got = Rc::clone(&asked);
    let at = |path: std::path::PathBuf| Project { path, running: false, chosen: false };
    let blog = home.join("blog");
    let all = vec![at(blog.clone()), at(home.join("shop"))];
    let _watch = desk.update(|cx| {
        shared.state.update(cx, |state, _| state.list(all));
        cx.subscribe(&shared.state, move |_, Switch(path): &Switch, _| *got.borrow_mut() = Some(path.clone()))
    });
    desk.click(120., 65.)?;
    desk.key("down")?;
    desk.key("up")?;
    desk.key("enter")?;
    assert_eq!(asked.borrow().clone(), Some(blog));
    std::fs::remove_dir_all(&home)?;
    Ok(())
}
