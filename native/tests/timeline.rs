//! Шкала времени: что в заголовке, как она слушается мыши и клавиш и что меняет пущенное время.
#![cfg(target_os = "macos")]

mod common;

use anyhow::Result;
use bdvr::list::Mark;
use common::{Desk, Screen};
use gpui::MouseButton;
use jiff::Timestamp;

const WINDOW: (u32, u32) = (1440, 900);
/// Две дорожки мест и дорожка человека.
const YOU: usize = 2;

fn open(extent: (u32, u32)) -> Result<Desk> {
    Desk::open(Screen::read("Main")?, false, extent)
}

/// Время макета в секундах эпохи: часы окна стоят на 14:21.
fn at(clock: &str) -> i64 {
    format!("2026-12-24T{clock}:00+05:00").parse::<Timestamp>().map_or(0, Timestamp::as_second)
}

fn span(desk: &mut Desk) -> Result<(i64, i64)> {
    desk.timeline(|t, _| t.span())
}

fn spot(desk: &mut Desk, lane: usize, clock: &str) -> Result<(f32, f32)> {
    let when = at(clock);
    desk.timeline(move |t, _| t.spot(lane, when))
}

fn seeing(desk: &mut Desk) -> Result<Option<i64>> {
    let state = desk.shared()?.state;
    Ok(desk.update(|cx| state.read(cx).seeing().map(Timestamp::as_second)))
}

/// Что сейчас показывает окно о задаче: состояние и шаг.
fn task(desk: &mut Desk, id: &str) -> Result<(Mark, Option<u8>)> {
    let state = desk.shared()?.state;
    let found = desk.update(|cx| state.read(cx).view()?.queue.iter().find(|r| r.id == id).map(|r| (r.mark, r.step)));
    anyhow::Context::context(found, "нет задачи")
}

/// Тянет черту показанного момента на `clock`.
fn pull(desk: &mut Desk, from: &str, to: &str) -> Result<()> {
    let (start, end) = (spot(desk, 0, from)?, spot(desk, 0, to)?);
    desk.drag(MouseButton::Left, start, (end.0 - start.0, 0.))
}

#[test]
fn the_title_says_how_often_you_are_called_and_when_it_lands() -> Result<()> {
    let mut desk = open(WINDOW)?;
    let (title, note) = desk.timeline(|t, cx| t.heading(cx))?;
    assert_eq!(title, "Вы нужны сейчас и ещё 4 раза");
    assert!(note.starts_with("В develop около "), "{note}");
    assert_eq!(desk.timeline(|t, _| t.lanes())?, 3, "два места и «Вы»");
    Ok(())
}

#[test]
fn dragging_and_two_fingers_move_time() -> Result<()> {
    let mut desk = open(WINDOW)?;
    let before = span(&mut desk)?;
    let from = spot(&mut desk, 0, "15:30")?;
    desk.drag(MouseButton::Left, from, (100., 0.))?;
    let dragged = span(&mut desk)?;
    assert!(dragged.0 < before.0, "тянем вправо — видно раньше: {before:?} {dragged:?}");
    assert!((dragged.1 - dragged.0 - (before.1 - before.0)).abs() <= 1, "длина та же");
    desk.scroll(from, (-100., 0.), false)?;
    assert!((span(&mut desk)?.0 - before.0).abs() <= 2, "колесо вернуло на место");
    assert_eq!(seeing(&mut desk)?, None, "двигали окно времени, а не «сейчас»");
    Ok(())
}

#[test]
fn command_wheel_and_pinch_zoom_at_the_pointer_from_the_whole_queue_to_ten_minutes() -> Result<()> {
    let mut desk = open(WINDOW)?;
    let before = span(&mut desk)?;
    let pointer = spot(&mut desk, 0, "15:00")?;
    desk.scroll(pointer, (0., 100.), true)?;
    let near = span(&mut desk)?;
    assert!(near.1 - near.0 < before.1 - before.0);
    assert!((spot(&mut desk, 0, "15:00")?.0 - pointer.0).abs() < 1., "время под указателем на месте");
    for _ in 0..20 {
        desk.pinch(pointer, 1.)?;
    }
    let closest = span(&mut desk)?;
    assert!((closest.1 - closest.0 - 600).abs() <= 1, "ближе десяти минут нельзя: {closest:?}");
    for _ in 0..20 {
        desk.scroll(pointer, (0., -200.), true)?;
    }
    let far = span(&mut desk)?;
    assert!(far.0 <= at("13:00") && far.1 >= at("16:25"), "вся очередь: {far:?}");
    assert!(far.1 - far.0 <= 5 * 3600, "и не шире неё: {far:?}");
    Ok(())
}

#[test]
fn arrows_plus_minus_and_zero_do_the_same() -> Result<()> {
    let mut desk = open(WINDOW)?;
    let home = span(&mut desk)?;
    desk.key("left")?;
    assert!(span(&mut desk)?.0 < home.0);
    desk.key("right")?;
    desk.key("right")?;
    assert!(span(&mut desk)?.0 > home.0);
    desk.key("0")?;
    assert_eq!(span(&mut desk)?, home, "«0» ставит на место и шкалу, и камеру");
    // Над «Схемой» «+» и «−» — её камера; шкала берёт их, когда указатель на ней.
    desk.key("+")?;
    assert_eq!(span(&mut desk)?, home);
    let over = spot(&mut desk, 0, "14:00")?;
    desk.point_at(over.0, over.1)?;
    let look = desk.scheme(|s| s.goal())?;
    desk.key("+")?;
    let near = span(&mut desk)?;
    assert!(near.1 - near.0 < home.1 - home.0);
    assert!(desk.scheme(|s| s.goal())? == look, "камера «Схемы» не тронута");
    desk.key("-")?;
    let back = span(&mut desk)?;
    assert!((back.1 - back.0 - (home.1 - home.0)).abs() <= 1);
    Ok(())
}

#[test]
fn hovering_a_bar_tells_task_step_times_and_length() -> Result<()> {
    let mut desk = open(WINDOW)?;
    // Первый отрезок макета: код первой задачи, 13:00–13:09.
    let bar = spot(&mut desk, 0, "13:04")?;
    desk.point_at(bar.0, bar.1)?;
    desk.wait(400)?;
    let lines = desk.tip()?.unwrap_or_default();
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(lines[0].contains("Подключить банк"), "{lines:?}");
    assert_eq!(lines[1], "код");
    assert!(lines[2].contains('–') && lines[2].ends_with("9 мин"), "{lines:?}");
    // Идущий вопрос на дорожке «Вы»: зачем ждут, а не только что ждали.
    let asked = spot(&mut desk, YOU, "14:12")?;
    desk.point_at(asked.0, asked.1)?;
    desk.wait(400)?;
    let lines = desk.tip()?.unwrap_or_default();
    assert_eq!(lines.get(1).map(String::as_str), Some("ждёт ответа"), "{lines:?}");
    Ok(())
}

#[test]
fn a_click_picks_the_task_and_a_double_click_shows_all_of_it() -> Result<()> {
    let mut desk = open(WINDOW)?;
    let home = span(&mut desk)?;
    let bar = spot(&mut desk, 0, "13:25")?;
    desk.click(bar.0, bar.1)?;
    assert_eq!(desk.picked()?.as_deref(), Some("shop-pay.2"));
    assert_eq!(span(&mut desk)?, home);
    desk.double_click(bar.0, bar.1)?;
    let shown = span(&mut desk)?;
    // Вторая задача шла с 13:16 до 13:47.
    assert!(shown.0 <= at("13:16") && shown.1 >= at("13:47"), "{shown:?}");
    assert!(shown.1 - shown.0 < 3600, "{shown:?}");
    Ok(())
}

#[test]
fn pulling_now_shows_the_window_as_it_was_and_will_be() -> Result<()> {
    let mut desk = open(WINDOW)?;
    assert_eq!(task(&mut desk, "shop-pay.3")?, (Mark::Yours, Some(0)));
    pull(&mut desk, "14:21", "13:25")?;
    let seen = seeing(&mut desk)?.unwrap_or_default();
    assert!((seen - at("13:25")).abs() < 120, "{seen}");
    // В 13:25 вторую писали, третью ещё не начинали.
    assert_eq!(task(&mut desk, "shop-pay.2")?, (Mark::Works, Some(0)));
    assert_eq!(task(&mut desk, "shop-pay.3")?, (Mark::Ready, None));
    pull(&mut desk, "13:25", "15:00")?;
    // К 15:00 четвёртая по прогнозу сделана.
    assert_eq!(task(&mut desk, "shop-pay.4")?, (Mark::Done, Some(4)));
    pull(&mut desk, "15:00", "14:21")?;
    assert_eq!(seeing(&mut desk)?, None, "черта на своём месте — это снова настоящее");
    assert_eq!(task(&mut desk, "shop-pay.4")?, (Mark::Works, Some(0)));
    Ok(())
}

#[test]
fn playing_time_goes_on_and_back_to_now_returns() -> Result<()> {
    let mut desk = open(WINDOW)?;
    let (right, row) = desk.timeline(|t, _| t.buttons())?;
    desk.click(right - 30., row)?;
    assert_eq!(seeing(&mut desk)?, Some(at("14:21")));
    for _ in 0..30 {
        desk.wait(260)?;
    }
    let later = seeing(&mut desk)?.unwrap_or_default();
    assert!(later >= at("14:21") + 30 * 60, "минута за шаг: {later}");
    assert_eq!(task(&mut desk, "shop-pay.4")?, (Mark::Done, Some(4)));
    // «Вернуться к сейчас» стоит левее кнопки остановки.
    desk.click(right - 200., row)?;
    assert_eq!(seeing(&mut desk)?, None);
    desk.wait(1000)?;
    assert_eq!(seeing(&mut desk)?, None, "и больше не идёт");
    Ok(())
}

/// Настоящее время возвращают и мимо шкалы: по уведомлению, из быстрой записи.
#[test]
fn played_time_stops_when_the_real_time_is_asked_from_outside() -> Result<()> {
    let mut desk = open(WINDOW)?;
    let (right, row) = desk.timeline(|t, _| t.buttons())?;
    desk.click(right - 30., row)?;
    desk.wait(520)?;
    assert!(seeing(&mut desk)?.is_some());
    let state = desk.shared()?.state;
    desk.update(|cx| state.update(cx, |state, _| state.see(None)));
    desk.wait(1000)?;
    assert_eq!(seeing(&mut desk)?, None);
    Ok(())
}

#[test]
fn under_played_time_any_other_press_only_returns() -> Result<()> {
    let mut desk = open(WINDOW)?;
    let picked = desk.picked()?;
    pull(&mut desk, "14:21", "15:00")?;
    desk.key("down")?;
    assert_eq!((seeing(&mut desk)?, desk.picked()?), (None, picked.clone()));
    pull(&mut desk, "14:21", "15:00")?;
    // Строка «Задачи» в панели слева.
    desk.click(80., 170.)?;
    assert_eq!((seeing(&mut desk)?, desk.picked()?), (None, picked));
    Ok(())
}

#[test]
fn a_low_window_keeps_one_row_and_a_lower_one_none() -> Result<()> {
    for (tall, lanes) in [(900, Some(3)), (699, Some(1)), (560, Some(1)), (559, None)] {
        let mut desk = open((1440, tall))?;
        let tall = tall as f32;
        let (below, drawn) = desk.fit(tall)?;
        assert_eq!((below > 0.).then_some(drawn), lanes, "высота {tall}");
        // Над серединой 192 точки заголовка и пути.
        assert!(tall - 192. - below >= 280., "высота {tall}: снизу {below}");
    }
    Ok(())
}
