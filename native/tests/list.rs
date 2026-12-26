//! «Список»: нажимаем мышью и клавишами и смотрим, что стало с выбором, поиском и плиткой. Окно не открывается.
#![cfg(target_os = "macos")]
mod common;

use anyhow::{Context, Result};
use bdvr::board::{Board, Demand};
use bdvr::engine::{Parked, Queue, Why, Words};
use bdvr::forest::Target;
use bdvr::view::View;
use bdvr_native::state::{Pane, Place};
use common::{Desk, Screen};
use gpui::{ClipboardItem, MouseButton};
use jiff::Timestamp;

/// Места в окне 1428 × 866 — с образца макета: середины строк и колонка названия.
const NAME: f32 = 370.;
fn line(row: usize) -> f32 {
    250. + 53. * row as f32
}

fn id(number: u8) -> String {
    format!("shop-pay.{number}")
}

fn open() -> Result<(Desk, View)> {
    let screen = Screen::read("Line")?;
    let view = screen.view.clone();
    let desk = Desk::open(screen, false, (1428, 866))?;
    Ok((desk, view))
}

fn pane(desk: &mut Desk) -> Result<Pane> {
    let state = desk.shared()?.state;
    Ok(desk.update(|cx| state.read(cx).pane()))
}

fn hidden(desk: &mut Desk) -> Result<bool> {
    let state = desk.shared()?.state;
    Ok(desk.update(|cx| state.read(cx).inspector_hidden()))
}

fn shown(desk: &mut Desk) -> Result<Vec<String>> {
    desk.list(|list, cx| list.shown(cx))
}

#[test]
fn each_row_says_where_its_task_stands() -> Result<()> {
    let (mut desk, _) = open()?;
    let mut tile = |number| desk.list(|list, cx| list.tile(&id(number), cx));
    assert_eq!(tile(3)?.context("плитка 3")?.0, "вопрос");
    assert_eq!(tile(4)?.context("плитка 4")?.0, "пишет");
    let five = tile(5)?.context("плитка 5")?;
    assert_eq!(five.0, "тесты");
    assert!(five.1.ends_with("мин"), "{}", five.1);
    // Влитая и ждущая своей очереди — без плитки.
    assert!(tile(1)?.is_none() && tile(6)?.is_none());
    let said = desk.list(|list, cx| list.said(&id(1), cx))?.context("задача 1")?;
    assert!(said.starts_with("влита в ") && said.contains(", заняла "), "{said}");
    Ok(())
}

#[test]
fn search_opens_from_the_scheme_and_narrows_the_list() -> Result<()> {
    let screen = Screen::read("Line")?;
    let mut desk = Desk::open(screen, false, (1428, 866))?;
    desk.key("cmd-1")?;
    assert!(pane(&mut desk)? == Pane::Scheme);
    desk.key("cmd-f")?;
    assert!(pane(&mut desk)? == Pane::List);
    desk.type_text("7")?;
    assert_eq!(shown(&mut desk)?, ["7"]);
    desk.type_text("zzz")?;
    assert_eq!(desk.list(|list, cx| list.note(cx))?, Some("Ничего не нашлось"));
    desk.key("escape")?;
    assert_eq!(shown(&mut desk)?.len(), 7);
    // Поле закрыто: клавиши снова у окна, и ⌘F открывает его заново.
    desk.key("cmd-2")?;
    desk.key("cmd-f")?;
    desk.type_text("2")?;
    assert_eq!(shown(&mut desk)?, ["2"]);
    Ok(())
}

#[test]
fn arrows_choose_among_the_found_and_enter_opens_the_inspector() -> Result<()> {
    let (mut desk, _) = open()?;
    desk.click(NAME, line(3))?;
    assert_eq!(desk.picked()?, Some(id(4)));
    desk.key("down")?;
    assert_eq!(desk.picked()?, Some(id(5)));
    desk.key("up")?;
    desk.key("up")?;
    assert_eq!(desk.picked()?, Some(id(3)));
    let state = desk.shared()?.state;
    desk.update(|cx| state.update(cx, |state, _| state.toggle_inspector()));
    assert!(hidden(&mut desk)?);
    desk.key("enter")?;
    assert!(!hidden(&mut desk)?);
    // Из поля поиска стрелки ходят по найденным.
    desk.key("cmd-f")?;
    desk.type_text("7")?;
    desk.key("down")?;
    assert_eq!(desk.picked()?, Some(id(7)));
    desk.update(|cx| state.update(cx, |state, _| state.toggle_inspector()));
    desk.key("enter")?;
    assert!(!hidden(&mut desk)?);
    Ok(())
}

#[test]
fn the_right_click_menu_and_the_row_button_copy_the_session() -> Result<()> {
    let (mut desk, mut view) = open()?;
    let home = std::env::temp_dir().join(format!("bdvr-native-list-{}", std::process::id()));
    let project = home.join("shop");
    std::fs::create_dir_all(&project)?;
    let board = Board::open(&home.join(".config/bdvr"), &project)?;
    let mut queue = Queue::new(Target::Project, Timestamp::UNIX_EPOCH);
    let (since, why) = (Timestamp::UNIX_EPOCH, Why::Ended);
    queue.parked.push(Parked { issue: id(6), session: None, since, why, words: Words::GoOn });
    board.save(&queue)?;
    view.queue[5].retry = Some(since);
    let _led = Board::hold(board.dir()).context("очередь идёт")?;
    let state = desk.shared()?.state;
    desk.update(|cx| state.update(cx, |state, _| state.moved(std::sync::mpsc::channel().0, Place { home, project })));
    desk.show(view)?;
    let clipboard = |desk: &mut Desk| desk.update(|cx| cx.read_from_clipboard().and_then(|c| c.text()));
    // Кнопка сессии в конце названия задачи 3; выбора она не меняет.
    let before = desk.picked()?;
    desk.click(458., line(2))?;
    assert!(clipboard(&mut desk).is_some_and(|text| text.contains("ab12")), "{:?}", clipboard(&mut desk));
    assert_eq!(desk.picked()?, before);
    desk.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(String::new())));
    let at = (NAME, line(3));
    desk.point_at(at.0, at.1)?;
    desk.press(MouseButton::Right, at)?;
    desk.click(at.0 + 40., at.1 + 18.)?;
    assert!(clipboard(&mut desk).is_some_and(|text| text.contains("cd34")), "{:?}", clipboard(&mut desk));
    // У задачи 6 сессии нет: первым из меню доступно «Вернуть».
    let at = (NAME, line(5));
    desk.point_at(at.0, at.1)?;
    desk.press(MouseButton::Right, at)?;
    desk.key("down")?;
    desk.key("enter")?;
    let told: Vec<Demand> = board.demands()?.into_iter().map(|(_, d)| d).collect();
    assert!(matches!(&told[..], [Demand::Retry { issue }] if *issue == id(6)), "{told:?}");
    Ok(())
}

#[test]
fn a_changed_step_moves_the_tile() -> Result<()> {
    let (mut desk, mut view) = open()?;
    desk.activate()?;
    // Сразу после клавиши ничего не движется.
    desk.wait(2000)?;
    let column = |desk: &mut Desk| desk.list(|list, cx| list.column(&id(4), cx));
    assert_eq!(column(&mut desk)?, Some(0.));
    view.queue[3].step = Some(2);
    desk.show(view)?;
    desk.wait(100)?;
    let midway = column(&mut desk)?.context("плитка")?;
    assert!(midway > 0. && midway < 2., "{midway}");
    desk.wait(400)?;
    assert_eq!(column(&mut desk)?, Some(2.));
    Ok(())
}

#[test]
fn three_hundred_tasks_draw_only_what_is_seen_and_a_new_snapshot_keeps_the_place() -> Result<()> {
    let (mut desk, mut view) = open()?;
    let rows = view.queue.clone();
    view.queue = (0..300)
        .map(|i| {
            let mut row = rows[i % rows.len()].clone();
            (row.id, row.number) = (format!("shop-pay.{i}"), i.to_string());
            row
        })
        .collect();
    desk.show(view.clone())?;
    let drawn = |desk: &mut Desk| desk.list(|list, _| list.drawn());
    assert!(drawn(&mut desk)?.len() < 20, "{:?}", drawn(&mut desk)?);
    desk.scroll((NAME, line(3)), (0., -53. * 100.), false)?;
    desk.settle()?;
    let place = drawn(&mut desk)?;
    assert!(place.start >= 99, "{place:?}");
    desk.show(view)?;
    assert_eq!(drawn(&mut desk)?, place);
    Ok(())
}

#[test]
fn the_loupe_opens_the_list_from_the_board() -> Result<()> {
    let (mut desk, _) = open()?;
    desk.key("cmd-2")?;
    desk.click(1039., 26.)?;
    assert!(pane(&mut desk)? == Pane::List);
    desk.type_text("6")?;
    assert_eq!(shown(&mut desk)?, ["6"]);
    Ok(())
}

#[test]
fn the_line_under_the_rows_asks_for_a_new_task() -> Result<()> {
    let (mut desk, _) = open()?;
    desk.click(NAME, line(1))?;
    desk.click(300., 611.)?;
    // Клавиши ушли в строку названия: выбор задачи они не двигают.
    desk.key("down")?;
    assert_eq!(desk.picked()?, Some(id(2)));
    Ok(())
}
