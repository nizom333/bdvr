//! Экран «Сессия»: настоящий псевдотерминал со скриптом вместо `claude attach`.
mod common;

use std::path::PathBuf;
use std::sync::atomic::Ordering;

use anyhow::{Context as _, Result};
use bdvr::proc::alive;
use bdvr_native::app::Live;
use bdvr_native::state::{Place, Room};
use common::tty::Script;
use common::{Desk, Screen};
use gpui::{AppContext as _, ClipboardItem, MouseButton};

const SIZE: (u32, u32) = (1440, 900);
/// Отзывается на каждую набранную строку.
const ECHO: &str = "printf 'готов\\n'; while IFS= read -r line; do echo \"got:$line\"; done";

fn open(script: &str) -> Result<Desk> {
    let mut desk = Desk::open(Screen::read("SessionAsk")?, false, SIZE)?;
    desk.sit(Script::new(script), false)?;
    Ok(desk)
}

/// Скрипт, что пишет свой номер процесса в файл.
fn counted(name: &str) -> (String, PathBuf) {
    let file = std::env::temp_dir().join(format!("bdvr-native-{name}-{}", std::process::id()));
    let _ = std::fs::remove_file(&file);
    (format!("echo $$ >> '{}'; printf 'готов\\n'; exec sleep 600", file.display()), file)
}

fn pids(file: &PathBuf) -> Result<Vec<u32>> {
    std::fs::read_to_string(file)?.lines().map(|l| l.trim().parse().context("номер процесса")).collect()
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

/// Где середина ячейки.
fn spot(desk: &mut Desk, row: usize, col: usize) -> Result<(f32, f32)> {
    let at = desk.session(|s, cx| s.terminal().and_then(|t| t.read(cx).spot(row, col)))?;
    let at = at.context("ячейка не нарисована")?;
    Ok((at.x.into(), at.y.into()))
}

#[test]
fn the_screen_shows_the_program_and_typed_keys_reach_it() -> Result<()> {
    let mut desk = open(ECHO)?;
    assert_eq!(room(&mut desk)?, Room::Session);
    desk.shows("готов")?;
    desk.type_text("привет")?;
    desk.key("enter")?;
    desk.shows("got:привет")
}

#[test]
fn only_changed_lines_are_set_again() -> Result<()> {
    let mut desk = open(ECHO)?;
    desk.shows("готов")?;
    let shapes = |desk: &mut Desk| desk.session(|s, cx| s.terminal().map_or(0, |t| t.read(cx).shapes()));
    let before = shapes(&mut desk)?;
    desk.type_text("a")?;
    desk.until("эхо буквы", |d| Ok(d.screen()?.lines().any(|l| l == "a")))?;
    assert_eq!(shapes(&mut desk)? - before, 1);
    Ok(())
}

#[test]
fn wheel_shows_history() -> Result<()> {
    let mut desk = open("seq 1 200; exec sleep 600")?;
    desk.shows("200")?;
    let first = |desk: &mut Desk| -> Result<u32> {
        let text = desk.screen()?;
        Ok(text.lines().next().context("строка")?.trim().parse()?)
    };
    let top = first(&mut desk)?;
    let at = spot(&mut desk, 2, 2)?;
    desk.scroll(at, (0., 190.), false)?;
    desk.until("история", |d| Ok(first(d)? < top))
}

#[test]
fn selected_cells_are_copied_and_paste_goes_to_the_program() -> Result<()> {
    let mut desk = open("printf 'один два\\nтри 🙂 раз\\n'; while IFS= read -r line; do echo \"got:$line\"; done")?;
    desk.shows("три")?;
    let (from, to) = (spot(&mut desk, 0, 5)?, spot(&mut desk, 1, 6)?);
    desk.drag(MouseButton::Left, from, (to.0 - from.0, to.1 - from.1))?;
    desk.key("cmd-c")?;
    let copied = desk.update(|cx| cx.read_from_clipboard().and_then(|i| i.text()));
    assert_eq!(copied.as_deref(), Some("два\nтри 🙂"));
    desk.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string("вставка".into())));
    desk.key("cmd-v")?;
    desk.key("enter")?;
    desk.shows("got:вставка")
}

#[test]
fn a_session_the_queue_let_go_of_cannot_be_written_to() -> Result<()> {
    let mut desk = Desk::open(Screen::read("SessionAsk")?, false, SIZE)?;
    let script = Script::new(ECHO);
    script.led.store(false, Ordering::SeqCst);
    desk.sit(script, false)?;
    desk.shows("готов")?;
    desk.type_text("x")?;
    let trouble = desk.session(|s, cx| s.terminal().and_then(|t| t.read(cx).trouble().map(str::to_owned)))?;
    assert_eq!(trouble.as_deref(), Some("d85dcc7a: эту сессию очередь проекта не ведёт, писать в неё отсюда нельзя"));
    Ok(())
}

#[test]
fn a_closed_terminal_says_how_it_ended() -> Result<()> {
    let mut desk = open("echo пока; exit 3")?;
    desk.until("конец", |d| {
        d.session(|s, cx| s.terminal().is_some_and(|t| t.read(cx).ended() == Some("Терминал закрылся: пока")))
    })
}

#[test]
fn leaving_the_screen_or_closing_the_window_leaves_no_program() -> Result<()> {
    let (script, file) = counted("leave");
    let mut desk = open(&script)?;
    desk.shows("готов")?;
    let first = *pids(&file)?.first().context("программа не пошла")?;
    assert!(alive(first));

    go(&mut desk, Room::Queue)?;
    desk.until("конец после ухода с экрана", |_| Ok(!alive(first)))?;

    go(&mut desk, Room::Session)?;
    desk.shows("готов")?;
    let second = *pids(&file)?.last().context("вторая программа")?;
    assert!(second != first && alive(second));
    let window = desk.window();
    desk.update(|cx| window.update(cx, |_, window, _| window.remove_window()))?;
    desk.update(|_| {});
    assert!(!alive(second), "после закрытия окна программа жива");
    let _ = std::fs::remove_file(file);
    Ok(())
}

/// Терминала на экране больше нет, а курсор был в нём: клавиши не должны уйти вместе с ним.
#[test]
fn keys_work_after_the_terminal_with_the_cursor_is_gone() -> Result<()> {
    let mut desk = open(ECHO)?;
    desk.shows("готов")?;
    let state = desk.shared()?.state;
    let other = desk.update(|cx| {
        let state = state.read(cx);
        let queue = state.view().map(|v| v.queue.as_slice()).unwrap_or_default();
        queue.iter().find(|r| state.picked() != Some(r.id.as_str())).map(|r| r.id.clone())
    });
    let other = other.context("вторая задача")?;
    desk.update(|cx| {
        state.update(cx, |state, cx| {
            state.pick(other);
            cx.notify();
        })
    });
    desk.settle()?;
    assert!(desk.session(|s, _| s.terminal().is_none())?, "терминал остался");
    desk.key("escape")?;
    assert_eq!(room(&mut desk)?, Room::Queue);
    Ok(())
}

#[test]
fn another_project_closes_the_terminal() -> Result<()> {
    let (script, file) = counted("move");
    let mut desk = open(&script)?;
    desk.shows("готов")?;
    let pid = *pids(&file)?.first().context("программа не пошла")?;
    let state = desk.shared()?.state;
    let (wake, _heard) = std::sync::mpsc::channel();
    let place = Place { home: std::env::temp_dir(), project: std::env::temp_dir().join("другой") };
    desk.update(|cx| {
        state.update(cx, |state, cx| {
            state.moved(wake, place);
            cx.notify();
        })
    });
    desk.settle()?;
    assert_eq!(room(&mut desk)?, Room::Queue);
    assert!(!alive(pid));
    let _ = std::fs::remove_file(file);
    Ok(())
}

#[test]
fn full_screen_hides_the_list_and_keys_open_and_close_the_terminal() -> Result<()> {
    let mut desk = open(ECHO)?;
    desk.shows("готов")?;
    let narrow = desk.layout().side;
    assert!(narrow > 0.);
    desk.key("cmd-shift-enter")?;
    assert_eq!((desk.layout().side, desk.session(|s, _| s.full())?), (0., true));
    // Во весь экран `Esc` возвращает список, а не идёт программе.
    desk.key("escape")?;
    assert_eq!((desk.layout().side, desk.session(|s, _| s.full())?), (narrow, false));
    desk.key("cmd-t")?;
    assert_eq!(room(&mut desk)?, Room::Queue);
    desk.key("cmd-t")?;
    assert_eq!(room(&mut desk)?, Room::Session);
    Ok(())
}

#[test]
fn a_digit_in_the_line_answers_the_question_instead_of_typing() -> Result<()> {
    let mut desk = open(ECHO)?;
    desk.shows("готов")?;
    let line = desk.session(|s, _| s.line().clone())?;
    let window = desk.window();
    desk.update(|cx| {
        window.update(cx, |_, window, cx| window.focus(&gpui::Focusable::focus_handle(line.read(cx), cx), cx))
    })?;
    desk.settle()?;
    desk.type_text("напиши")?;
    desk.key("enter")?;
    // Вопрос открыт: строка — ответ очереди, а не ввод агенту. Проекта у макета нет — текст остаётся в поле.
    assert_eq!(desk.update(|cx| line.read(cx).text().to_owned()), "напиши");
    assert!(!desk.screen()?.contains("got:"));
    Ok(())
}

fn picked(desk: &mut Desk) -> Result<Option<String>> {
    let state = desk.shared()?.state;
    Ok(desk.update(|cx| state.read(cx).picked().map(str::to_owned)))
}

#[test]
fn the_inspector_and_the_rows_of_now_open_the_session_here() -> Result<()> {
    let mut desk = Desk::open(Screen::read("Main")?, false, SIZE)?;
    // «Открыть сессию» в инспекторе.
    desk.click(1168., 486.)?;
    assert_eq!((room(&mut desk)?, picked(&mut desk)?.as_deref()), (Room::Session, Some("shop-pay.3")));

    // Прежний путь, в программу терминала, — в меню «Ещё» инспектора.
    go(&mut desk, Room::Queue)?;
    let popups = desk.shared()?.popups;
    assert!(!desk.update(|cx| popups.read(cx).is_open()));
    desk.click(1372., 26.)?;
    assert!(desk.update(|cx| popups.read(cx).is_open()), "меню не открылось");
    desk.key("escape")?;

    // Значок терминала во второй строке «Сейчас»: выбирает и свою задачу.
    go(&mut desk, Room::Queue)?;
    desk.click(224., 361.)?;
    assert_eq!((room(&mut desk)?, picked(&mut desk)?.as_deref()), (Room::Session, Some("shop-pay.4")));
    Ok(())
}

/// Открытая сессия без вопроса и строка под терминалом, где набрано «привет».
fn wrote(script: &str) -> Result<(Desk, gpui::Entity<bdvr_native::parts::Input>)> {
    let mut desk = Desk::open(Screen::read("SessionFull")?, false, SIZE)?;
    desk.sit(Script::new(script), false)?;
    let state = desk.shared()?.state;
    desk.update(|cx| {
        state.update(cx, |state, cx| {
            state.pick("shop-pay.4".into());
            cx.notify();
        })
    });
    desk.shows("готов")?;
    let line = desk.session(|s, _| s.line().clone())?;
    let window = desk.window();
    desk.update(|cx| {
        window.update(cx, |_, window, cx| window.focus(&gpui::Focusable::focus_handle(line.read(cx), cx), cx))
    })?;
    desk.settle()?;
    desk.type_text("привет")?;
    desk.key("enter")?;
    Ok((desk, line))
}

#[test]
fn a_line_under_the_terminal_reaches_the_input_of_the_agent() -> Result<()> {
    let (mut desk, line) = wrote(
        "stty -echoctl; printf 'готов\\n\\033[?2004h> '; IFS= read -r line; printf '\\ngot:%s\\n' \"$line\"; exec sleep 600",
    )?;
    desk.shows("got:привет")?;
    desk.until("поле очищено", |d| Ok(d.update(|cx| line.read(cx).text().is_empty())))
}

#[test]
fn enter_is_not_pressed_on_a_question_about_permission() -> Result<()> {
    // Вставку вопрос не показывает, а `Enter` принял бы выбранный ответ.
    let (mut desk, line) = wrote(
        "stty -echo -icanon min 1; printf 'готов\\n\\033[?2004hDo you want to proceed?\\n❯ 1. Yes\\n  2. No\\n'; \
         dd bs=1 count=1 >/dev/null 2>&1; IFS= read -r line; echo pressed; exec sleep 600",
    )?;
    desk.until("отказ", |d| d.session(|s, _| s.refused().is_some()))?;
    assert!(!desk.screen()?.contains("pressed"), "Enter нажат");
    assert_eq!(desk.update(|cx| line.read(cx).text().to_owned()), "привет");
    Ok(())
}

/// Отказ ответа прежней задаче не пишется под той, что выбрали после.
#[test]
fn a_late_refusal_of_an_answer_is_not_said_under_another_task() -> Result<()> {
    let home = std::env::temp_dir().join(format!("bdvr-native-session-late-{}", std::process::id()));
    std::fs::create_dir_all(home.join("shop"))?;
    let (wake, _) = std::sync::mpsc::channel();
    let place = Place { home: home.clone(), project: home.join("shop") };
    let live = Live { wake, alive: std::sync::Arc::new(()), place, source: None };
    let screen = Screen::read("SessionAsk")?;
    let mut other = screen.cards["shop-pay.3"].clone();
    (other.id, other.ask, other.session) = ("shop-pay.4".into(), None, Some("ab34".into()));
    let mut desk = Desk::open_with(screen, false, SIZE, Some(live), None)?;
    desk.sit(Script::new("exec sleep 600"), false)?;
    desk.know(other)?;
    let line = desk.session(|s, _| s.line().clone())?;
    let window = desk.window();
    desk.update(|cx| {
        window.update(cx, |_, window, cx| window.focus(&gpui::Focusable::focus_handle(line.read(cx), cx), cx))
    })?;
    desk.settle()?;
    desk.type_text("да")?;
    let state = desk.shared()?.state;
    let enter = gpui::Keystroke::parse("enter")?;
    desk.update(|cx| cx.update_window(window.into(), |_, window, cx| window.dispatch_keystroke(enter, cx)))?;
    desk.update(|cx| {
        state.update(cx, |state, cx| {
            state.pick("shop-pay.4".into());
            cx.notify();
        })
    });
    desk.settle()?;
    assert_eq!(desk.session(|s, _| s.refused().map(str::to_owned))?, None);
    std::fs::remove_dir_all(&home)?;
    Ok(())
}
