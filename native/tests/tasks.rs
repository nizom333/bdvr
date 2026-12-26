//! «Задачи»: нажимаем мышью и клавишами и смотрим, что в таблице, что выбрано и что стало с задачами.
#![cfg(target_os = "macos")]
mod common;

use anyhow::{Context as _, Result};
use bdvr::forest::Target;
use bdvr::view::{Row, View};
use bdvr_native::state::Room;
use common::{Desk, Real, Screen, real};
use gpui::{Modifiers, MouseButton};

/// Места в окне 1440 × 900: середины строк первых разделов и пункт слева.
const AT: f32 = 600.;
const PAY3: f32 = 174.;
const FIND4: f32 = 202.;
const PAY5: f32 = 268.;
const PAY4: f32 = 296.;
const SIDE: (f32, f32) = (120., 168.);
const WRITE: (f32, f32) = (500., 105.);
const FIND: (f32, f32) = (820., 29.);
/// «+ Задача» внизу колонки досок.
const BOARD_ADD: (f32, f32) = (785., 665.);

fn open() -> Result<Desk> {
    let mut desk = Desk::open(Screen::read("Tasks")?, false, (1440, 900))?;
    desk.click(SIDE.0, SIDE.1)?;
    Ok(desk)
}

fn where_now(desk: &mut Desk) -> Result<(Room, Option<Target>)> {
    let state = desk.shared()?.state;
    Ok(desk.update(|cx| (state.read(cx).room(), state.read(cx).starting().target().cloned())))
}

fn shown(desk: &mut Desk) -> Result<Vec<String>> {
    desk.tasks(|tasks, cx| tasks.shown(cx))
}

fn chosen(desk: &mut Desk) -> Result<Vec<String>> {
    desk.tasks(|tasks, _| tasks.chosen().to_vec())
}

fn ids(numbers: &[&str]) -> Vec<String> {
    numbers.iter().map(|n| format!("shop-{n}")).collect()
}

fn command() -> Modifiers {
    Modifiers { platform: true, ..Default::default() }
}

fn shift() -> Modifiers {
    Modifiers { shift: true, ..Default::default() }
}

#[test]
fn the_side_opens_the_table_with_parts_that_fold() -> Result<()> {
    let mut desk = open()?;
    let state = desk.shared()?.state;
    assert!(desk.update(|cx| state.read(cx).room() == Room::Tasks));
    let lines = shown(&mut desk)?;
    assert_eq!(lines[..6], ["Нужны вы · 2", "pay.3", "find.4", "В работе · 2", "pay.5", "pay.4"]);
    // Отложенные и сделанные свёрнуты: видно только сколько их.
    assert_eq!(lines[lines.len() - 2..], ["Отложены · 3", "Сделано · 3"]);
    // Щелчок по заголовку сворачивает раздел, второй — раскрывает.
    desk.click(AT, 141.)?;
    assert_eq!(shown(&mut desk)?[..2], ["Нужны вы · 2", "В работе · 2"]);
    desk.click(AT, 141.)?;
    assert_eq!(shown(&mut desk)?, lines);
    Ok(())
}

#[test]
fn the_switch_lays_the_tasks_out_by_epic_and_group() -> Result<()> {
    let mut desk = open()?;
    let heads = |desk: &mut Desk| -> Result<Vec<String>> {
        Ok(shown(desk)?.into_iter().filter(|l| l.contains(" · ")).collect())
    };
    let states = heads(&mut desk)?;
    let view = Screen::read("Tasks")?.view;
    let open: Vec<&Row> = view.sections.iter().flat_map(|s| &s.rows).collect();
    for (at, rest, grouped) in [(EPICS, "Без эпика", false), (GROUPS, "Без группы", true)] {
        desk.click(at.0, at.1)?;
        let heads = heads(&mut desk)?;
        let lone = open.iter().filter(|r| if grouped { r.groups.is_empty() } else { r.epic.is_none() }).count();
        assert!(heads.contains(&format!("{rest} · {lone}")), "{heads:?}");
        assert_eq!(heads.last().map(String::as_str), Some("Сделано · 3"));
    }
    desk.click(STATES.0, STATES.1)?;
    assert_eq!(heads(&mut desk)?, states);
    Ok(())
}

const STATES: (f32, f32) = (510., 29.);
const EPICS: (f32, f32) = (580., 29.);
const GROUPS: (f32, f32) = (650., 29.);

#[test]
fn search_narrows_as_you_type_and_looks_into_folded_parts() -> Result<()> {
    let mut desk = open()?;
    desk.key("cmd-f")?;
    desk.type_text("6")?;
    let found = shown(&mut desk)?;
    // По номеру: и в свёрнутых «Отложенных».
    assert!(found.contains(&"pay.6".into()) && found.contains(&"60".into()), "{found:?}");
    assert!(!found.contains(&"pay.3".into()), "{found:?}");
    desk.type_text("яяя")?;
    assert!(shown(&mut desk)?.is_empty());
    // По названию, без оглядки на регистр.
    desk.key("escape")?;
    desk.click(FIND.0, FIND.1)?;
    desk.type_text("возврат")?;
    assert_eq!(shown(&mut desk)?[..2], ["Нужны вы · 2", "pay.3"]);
    desk.key("escape")?;
    assert!(shown(&mut desk)?.contains(&"pay.4".into()));
    Ok(())
}

#[test]
fn clicks_and_keys_choose_several() -> Result<()> {
    let mut desk = open()?;
    desk.click(AT, PAY3)?;
    assert_eq!(chosen(&mut desk)?, ids(&["pay.3"]));
    desk.click_with(command(), AT, PAY5)?;
    assert_eq!(chosen(&mut desk)?, ids(&["pay.3", "pay.5"]));
    desk.click_with(command(), AT, PAY5)?;
    assert_eq!(chosen(&mut desk)?, ids(&["pay.3"]));
    // ⇧ — всё от прежнего щелчка; порядок — от него же.
    desk.click(AT, PAY5)?;
    desk.click_with(shift(), AT, FIND4)?;
    assert_eq!(chosen(&mut desk)?, ids(&["pay.5", "find.4"]));
    desk.click(AT, PAY3)?;
    desk.key("down")?;
    assert_eq!(chosen(&mut desk)?, ids(&["find.4"]));
    desk.key("shift-down")?;
    desk.key("shift-down")?;
    assert_eq!(chosen(&mut desk)?, ids(&["find.4", "pay.5", "pay.4"]));
    // `Esc` оставляет ту, где стоят стрелки.
    desk.key("escape")?;
    assert_eq!(chosen(&mut desk)?, ids(&["pay.4"]));
    desk.key("up")?;
    desk.key("up")?;
    desk.key("up")?;
    desk.key("up")?;
    assert_eq!(chosen(&mut desk)?, ids(&["pay.3"]), "выше первой не уходит");
    desk.key("cmd-a")?;
    let rows = shown(&mut desk)?.iter().filter(|l| !l.contains(" · ")).count();
    assert_eq!(chosen(&mut desk)?.len(), rows);
    desk.click(AT, PAY4)?;
    assert_eq!(chosen(&mut desk)?, ids(&["pay.4"]));
    Ok(())
}

#[test]
fn only_the_rows_in_sight_are_drawn() -> Result<()> {
    let mut desk = open()?;
    let mut view = Screen::read("Tasks")?.view;
    let one = view.sections[3].rows[0].clone();
    view.sections[3].rows =
        (0..1000).map(|n| Row { id: format!("shop-many.{n}"), number: format!("many.{n}"), ..one.clone() }).collect();
    desk.show(view)?;
    assert_eq!(shown(&mut desk)?.iter().filter(|l| l.starts_with("many.")).count(), 1000);
    let drawn = |desk: &mut Desk| desk.tasks(|tasks, _| tasks.drawn().to_vec());
    let first = drawn(&mut desk)?;
    assert!(first.len() < 40 && first.contains(&"pay.3".into()), "{}", first.len());
    desk.scroll((AT, 400.), (0., -14_000.), false)?;
    let then = drawn(&mut desk)?;
    assert!(then.len() < 40 && !then.contains(&"pay.3".into()), "{then:?}");
    assert!(then.iter().all(|n| n.starts_with("many.")), "{then:?}");
    // Стрелки ведут таблицу за собой.
    desk.key("cmd-a")?;
    desk.key("escape")?;
    desk.key("down")?;
    assert!(drawn(&mut desk)?.contains(&"pay.3".into()) || drawn(&mut desk)?.contains(&"find.4".into()));
    Ok(())
}

fn titles(real: &Real) -> Result<Vec<String>> {
    Ok(real.door.list()?.into_iter().map(|t| t.title).collect())
}

fn written(desk: &mut Desk) -> Result<(String, Option<String>)> {
    desk.tasks(|tasks, cx| {
        let (text, why) = tasks.writing(cx);
        (text.to_owned(), why.map(str::to_owned))
    })
}

#[test]
fn enter_writes_the_task_down() -> Result<()> {
    let mut desk = open()?;
    let (real, _) = real(&mut desk, "write")?;
    desk.click(WRITE.0, WRITE.1)?;
    desk.type_text("Чек на почту")?;
    desk.key("enter")?;
    assert_eq!(titles(&real)?, ["Первая", "Вторая", "Чек на почту"]);
    assert_eq!(written(&mut desk)?, (String::new(), None));
    // Пустая строка задачу не заводит.
    desk.key("enter")?;
    assert_eq!(titles(&real)?.len(), 3);
    Ok(())
}

#[test]
fn a_refused_task_keeps_what_was_typed_and_says_why() -> Result<()> {
    let mut desk = open()?;
    let (real, _) = real(&mut desk, "refused")?;
    // Вместо папки программы — файл: записать некуда.
    std::fs::remove_dir_all(real.home.join(".config"))?;
    std::fs::write(real.home.join(".config"), "")?;
    desk.click(WRITE.0, WRITE.1)?;
    desk.type_text("Чек")?;
    desk.key("enter")?;
    let (text, why) = written(&mut desk)?;
    assert_eq!(text, "Чек");
    assert!(why.context("отказ")?.len() > 3);
    Ok(())
}

/// Кнопки правой колонки.
const STOP: (f32, f32) = (1270., 199.);
const GROUP: (f32, f32) = (1155., 342.);
const DEFER: (f32, f32) = (1160., 376.);

fn choose_both(desk: &mut Desk) -> Result<()> {
    desk.click(AT, PAY3)?;
    desk.click_with(command(), AT, FIND4)
}

#[test]
fn the_chosen_get_one_mode_group_and_are_deferred_together() -> Result<()> {
    let mut desk = open()?;
    let (real, view) = real(&mut desk, "all")?;
    let labels =
        |real: &Real| -> Result<Vec<Vec<String>>> { Ok(real.door.list()?.into_iter().map(|t| t.labels).collect()) };
    choose_both(&mut desk)?;
    desk.click(STOP.0, STOP.1)?;
    let stopped = labels(&real)?;
    assert!(stopped.iter().all(|l| !l.is_empty()), "{stopped:?}");
    // Режим выбор не снимает.
    assert_eq!(chosen(&mut desk)?, real.ids);

    desk.click(GROUP.0, GROUP.1)?;
    desk.type_text("speed")?;
    desk.key("enter")?;
    assert!(labels(&real)?.iter().all(|l| l.contains(&"group:speed".into())), "{:?}", labels(&real)?);
    assert!(chosen(&mut desk)?.is_empty());

    desk.show(view)?;
    choose_both(&mut desk)?;
    // Пока ответа нет, кнопка занята.
    desk.click_held(DEFER.0, DEFER.1)?;
    assert!(desk.tasks(|t, _| t.doing().0)?);
    desk.settle()?;
    assert_eq!(desk.tasks(|t, _| (t.doing().0, t.doing().1.map(str::to_owned)))?, (false, None));
    let status: Vec<_> = real.door.list()?.into_iter().map(|t| format!("{:?}", t.status)).collect();
    assert_eq!(status, ["Deferred", "Deferred"]);
    Ok(())
}

#[test]
fn a_refused_action_says_why_and_keeps_the_choice() -> Result<()> {
    let mut desk = open()?;
    let (real, _) = real(&mut desk, "bad")?;
    choose_both(&mut desk)?;
    desk.click(GROUP.0, GROUP.1)?;
    desk.type_text("a b")?;
    desk.key("enter")?;
    let why = desk.tasks(|t, _| t.doing().1.map(str::to_owned))?.context("отказ")?;
    assert!(why.contains("a b"), "{why}");
    assert_eq!(chosen(&mut desk)?, real.ids);
    Ok(())
}

#[test]
fn a_right_click_opens_the_menu_of_that_task() -> Result<()> {
    let mut desk = open()?;
    let (real, _) = real(&mut desk, "menu")?;
    desk.click(AT, PAY3)?;
    let at = (AT, FIND4);
    desk.point_at(at.0, at.1)?;
    desk.press(MouseButton::Right, at)?;
    // Щелчок по невыбранной строке выбирает её.
    assert_eq!(chosen(&mut desk)?, [real.ids[1].clone()]);
    // Второй пункт — «Отложить».
    desk.key("home")?;
    desk.key("down")?;
    desk.key("enter")?;
    let status: Vec<_> = real.door.list()?.into_iter().map(|t| format!("{:?}", t.status)).collect();
    assert_eq!(status, ["Open", "Deferred"]);
    Ok(())
}

/// Доску перечитывают: поле набора доски на это время пропадает, и курсор обязан в него вернуться.
#[test]
fn the_field_of_the_boards_keeps_the_cursor_while_they_are_read() -> Result<()> {
    let mut desk = open()?;
    desk.boards()?;
    desk.click(BOARD_ADD.0, BOARD_ADD.1)?;
    desk.type_text("Чек")?;
    let mut view = Screen::read("Tasks")?.view;
    view.reading = true;
    desk.show(view.clone())?;
    view.reading = false;
    desk.show(view)?;
    desk.type_text(" 2")?;
    assert_eq!(written(&mut desk)?.0, "Чек 2");
    Ok(())
}

/// «Начать» в ряду действий правой колонки.
const START: (f32, f32) = (1232., 342.);

#[test]
fn the_chosen_become_a_group_and_its_start_screen_opens() -> Result<()> {
    let mut desk = open()?;
    let (real, _) = real(&mut desk, "start")?;
    choose_both(&mut desk)?;
    desk.click(START.0, START.1)?;
    // Без имени начинать нечего.
    desk.key("enter")?;
    assert_eq!(where_now(&mut desk)?.0, Room::Tasks);
    desk.type_text("speed")?;
    desk.key("enter")?;
    let labels: Vec<_> = real.door.list()?.into_iter().map(|t| t.labels).collect();
    assert!(labels.iter().all(|l| l.contains(&"group:speed".into())), "{labels:?}");
    assert_eq!(where_now(&mut desk)?, (Room::Start, Some(Target::Group("speed".into()))));
    assert!(chosen(&mut desk)?.is_empty());
    Ok(())
}

#[test]
fn a_refused_group_does_not_open_the_start_screen() -> Result<()> {
    let mut desk = open()?;
    let (real, _) = real(&mut desk, "nostart")?;
    choose_both(&mut desk)?;
    desk.click(START.0, START.1)?;
    desk.type_text("a b")?;
    desk.key("enter")?;
    assert_eq!(where_now(&mut desk)?.0, Room::Tasks);
    assert_eq!(chosen(&mut desk)?, real.ids);
    Ok(())
}

#[test]
fn a_similar_task_is_named_before_the_second_enter_writes() -> Result<()> {
    let mut desk = open()?;
    let (real, _) = real(&mut desk, "alike")?;
    let alike = serde_json::json!({ "alike": { "id": "shop-1", "title": "Чек на почту", "done": false } });
    let source = std::sync::Arc::new(common::Ready(serde_json::Value::Null, Vec::new(), alike));
    let state = desk.shared()?.state;
    desk.update(|cx| state.update(cx, |state, _| state.foresee_by(source)));
    desk.click(WRITE.0, WRITE.1)?;
    desk.type_text("Чек на почту")?;
    desk.key("enter")?;
    assert_eq!(titles(&real)?.len(), 2);
    assert_eq!(desk.tasks(|t, cx| t.alike(cx).map(|a| a.id.clone()))?.as_deref(), Some("shop-1"));
    assert_eq!(written(&mut desk)?.0, "Чек на почту");
    desk.key("enter")?;
    assert_eq!(titles(&real)?, ["Первая", "Вторая", "Чек на почту"]);
    assert!(desk.tasks(|t, cx| t.alike(cx).is_none())?);
    Ok(())
}

/// Строка «Индекс товаров» в «Можно начать».
const BACKLOG: f32 = 455.;

fn state_view(desk: &mut Desk) -> Result<View> {
    let state = desk.shared()?.state;
    desk.update(|cx| state.read(cx).view().cloned()).context("снимок")
}

#[test]
fn one_chosen_task_opens_in_the_inspector() -> Result<()> {
    let mut desk = open()?;
    let (real, _) = real(&mut desk, "inspect")?;
    desk.click(AT, PAY3)?;
    let state = desk.shared()?.state;
    let shown = |desk: &mut Desk| desk.update(|cx| state.read(cx).row().map(|r| r.id.clone()));
    assert_eq!(shown(&mut desk).as_ref(), Some(&real.ids[0]));
    assert!(desk.layout().inspector > 0.);
    // Карточку читает слежка: здесь её кладут в снимок сами.
    let mut card = Screen::read("Task")?.cards.into_values().next().context("карточка образца")?;
    card.id.clone_from(&real.ids[0]);
    (card.started, card.ask) = (false, None);
    card.criteria = vec!["Чек приходит на почту".into()];
    desk.know(card)?;
    assert!(desk.spot("about")?.is_some(), "критерии не нарисованы");
    // Задачи не из очереди тоже открываются, и новый снимок выбор не сбивает.
    desk.click(AT, BACKLOG)?;
    let view = state_view(&mut desk)?;
    let one = shown(&mut desk).context("задача не из очереди не открылась")?;
    assert!(view.queue.iter().all(|r| r.id != one), "{one} стоит в очереди");
    desk.show(view)?;
    assert_eq!(shown(&mut desk), Some(one));
    assert!(desk.layout().inspector > 0.);
    // Выбрали вторую: на месте инспектора действия над обеими.
    desk.click_with(command(), AT, FIND4)?;
    assert_eq!(desk.layout().inspector, 0.);
    Ok(())
}
