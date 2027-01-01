//! Задача и сессия отдельными окнами.
mod common;

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use anyhow::{Context as _, Result};
use bdvr::proc::alive;
use bdvr::settings::{self, Origin};
use bdvr_native::app::{Options, Root};
use bdvr_native::parts;
use bdvr_native::popped::{self, Kind, Popped, Reopen};
use bdvr_native::state::{Pane, Place, Room};
use common::tty::Script;
use common::{Desk, Screen};
use gpui::prelude::*;
use gpui::{MouseButton, WindowHandle};

const SIZE: (u32, u32) = (1440, 900);
const ID: &str = "shop-pay.4";

fn open(script: impl Into<String>) -> Result<Desk> {
    let mut desk = Desk::open(Screen::read("Task")?, false, SIZE)?;
    desk.serve(Script::new(script))?;
    Ok(desk)
}

fn pop(desk: &mut Desk, id: &str, kind: Kind) -> Result<()> {
    let state = desk.shared()?.state;
    desk.update(|cx| state.update(cx, |state, cx| state.popout(id, kind, cx)));
    desk.settle()
}

fn windows(desk: &mut Desk) -> Vec<WindowHandle<Popped>> {
    desk.update(|cx| popped::windows(cx))
}

fn only(desk: &mut Desk) -> Result<WindowHandle<Popped>> {
    let all = windows(desk);
    anyhow::ensure!(all.len() == 1, "отдельных окон {}, а не одно", all.len());
    all.first().copied().context("окна нет")
}

fn close(desk: &mut Desk, window: WindowHandle<Popped>) -> Result<()> {
    desk.update(|cx| window.update(cx, |_, window, _| window.remove_window()))?;
    desk.settle()
}

/// Что в терминале отдельного окна.
fn shown(desk: &mut Desk, window: WindowHandle<Popped>) -> Result<String> {
    desk.update(|cx| {
        let popped = window.read(cx)?;
        let terminal = popped.session().and_then(|s| s.read(cx).terminal());
        Ok(terminal.map_or_else(String::new, |t| t.read(cx).text().join("\n")))
    })
}

/// Скрипт, что пишет свой номер процесса в файл.
fn counted(name: &str) -> (String, PathBuf) {
    let file = std::env::temp_dir().join(format!("bdvr-popped-{name}-{}", std::process::id()));
    let _ = std::fs::remove_file(&file);
    (format!("echo $$ >> '{}'; printf 'готов\\n'; exec sleep 600", file.display()), file)
}

fn pids(file: &PathBuf) -> Vec<u32> {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    text.lines().filter_map(|l| l.trim().parse().ok()).collect()
}

#[test]
fn a_refused_errand_is_said_in_the_session_window_that_has_no_header() -> Result<()> {
    let mut desk = open("exec sleep 600")?;
    pop(&mut desk, ID, Kind::Session)?;
    let window = only(&mut desk)?;
    // Состояние у отдельного окна своё: копирование команды из него отказывает ему же.
    desk.update(|cx| {
        window.update(cx, |popped, _, cx| {
            popped.shared().state.update(cx, |state, cx| state.refuse(Some("Нельзя".into()), cx))
        })
    })?;
    desk.settle()?;
    let said = desk.update(|cx| {
        let session = window.read(cx)?.session().context("в окне нет сессии")?.clone();
        anyhow::Ok(session.read(cx).said(cx).map(str::to_owned))
    })?;
    assert_eq!(said.as_deref(), Some("Нельзя"));
    Ok(())
}

#[test]
fn the_same_window_is_brought_forward_not_opened_twice() -> Result<()> {
    let mut desk = open("exec sleep 600")?;
    pop(&mut desk, ID, Kind::Task)?;
    let task = only(&mut desk)?;
    desk.activate()?;
    pop(&mut desk, ID, Kind::Task)?;
    assert_eq!(only(&mut desk)?, task);
    assert_eq!(desk.update(|cx| cx.active_window()), Some(task.into()));
    // Сессия той же задачи и другая задача — свои окна.
    pop(&mut desk, ID, Kind::Session)?;
    pop(&mut desk, "shop-pay.3", Kind::Task)?;
    assert_eq!(windows(&mut desk).len(), 3);
    // Задачу не из очереди показать нечем.
    pop(&mut desk, "нет-такой", Kind::Task)?;
    assert_eq!(windows(&mut desk).len(), 3);
    // Закрытое открывается заново.
    close(&mut desk, task)?;
    pop(&mut desk, ID, Kind::Task)?;
    assert_eq!(windows(&mut desk).len(), 3);
    Ok(())
}

#[test]
fn the_task_window_keeps_its_task_whatever_the_main_one_does() -> Result<()> {
    let mut desk = open("exec sleep 600")?;
    pop(&mut desk, ID, Kind::Task)?;
    let task = only(&mut desk)?;
    let (title, shown) = desk.update(|cx| {
        let popped = task.read(cx)?;
        let state = popped.shared().state.read(cx);
        anyhow::Ok((popped.title().to_owned(), state.card().cloned()))
    })?;
    assert_eq!(title, "Задача 4, «Письмо с чеком»");
    let card = shown.context("карточки нет")?;
    assert_eq!((card.id.as_str(), card.criteria.len(), card.doing.len()), (ID, 3, 4));

    let state = desk.shared()?.state;
    desk.update(|cx| {
        state.update(cx, |state, cx| {
            state.pick("shop-pay.5".into());
            cx.notify();
        })
    });
    desk.settle()?;
    // Задача ушла из очереди — окно не переключается на соседнюю.
    let gone = desk.update(|cx| {
        task.update(cx, |popped, _, cx| {
            let state = popped.shared().state.clone();
            state.update(cx, |state, cx| {
                let mut view = state.real().cloned().context("вида нет")?;
                view.queue.retain(|r| r.id != ID);
                view.sections.iter_mut().for_each(|s| s.rows.retain(|r| r.id != ID));
                state.show(view);
                cx.notify();
                anyhow::Ok(state.picked().map(str::to_owned))
            })
        })
    })??;
    assert_eq!(gone.as_deref(), Some(ID));
    Ok(())
}

#[test]
fn a_line_from_the_task_window_reaches_the_session_and_stays_when_it_does_not() -> Result<()> {
    // Поле ввода, как у `claude`: приглашение, вставка целиком и эхо набранного.
    let mut desk = open("stty -echoctl; printf '\\033[?2004h❯ '; exec cat")?;
    pop(&mut desk, ID, Kind::Task)?;
    let window = only(&mut desk)?;
    let task = desk.update(|cx| window.read(cx).map(|p| p.task().cloned()))?.context("не окно задачи")?;
    let line = desk.update(|cx| task.read(cx).line().clone());
    let text = |desk: &mut Desk| desk.update(|cx| line.read(cx).text().to_owned());
    let submit = |desk: &mut Desk, said: &str| {
        desk.update(|cx| {
            line.update(cx, |line, cx| {
                line.set_text(said.to_owned(), cx);
                cx.emit(bdvr_native::parts::Typed::Submit);
            })
        });
        desk.settle()
    };
    submit(&mut desk, "привет")?;
    desk.until("строка ушла", |d| Ok(text(d).is_empty()))?;
    assert_eq!(desk.update(|cx| task.read(cx).refused().map(str::to_owned)), None);

    // Сессию очередь не ведёт: строка остаётся в поле, и сказано почему.
    let off = Script::new("exec sleep 600");
    off.led.store(false, std::sync::atomic::Ordering::SeqCst);
    desk.update(|cx| {
        window.update(cx, |popped, _, cx| popped.shared().state.update(cx, |s, _| s.terminals_by(Arc::new(off))))
    })?;
    submit(&mut desk, "ещё строка")?;
    desk.until("отказ", |d| Ok(d.update(|cx| task.read(cx).refused().is_some())))?;
    assert_eq!(text(&mut desk), "ещё строка");
    Ok(())
}

#[test]
fn the_session_window_holds_a_terminal_and_closing_it_kills_only_that_one() -> Result<()> {
    let (script, file) = counted("closed");
    let mut desk = open(script)?;
    pop(&mut desk, ID, Kind::Session)?;
    let window = only(&mut desk)?;
    desk.until("терминал окна", |d| Ok(shown(d, window)?.contains("готов")))?;
    assert_eq!(
        desk.update(|cx| window.read(cx).map(|p| p.title().to_owned()))?,
        "Сессия агента: задача 4, «Письмо с чеком»"
    );
    let pid = *pids(&file).first().context("процесс не начат")?;
    assert!(alive(pid));
    close(&mut desk, window)?;
    desk.until("процесс убит", |_| Ok(!alive(pid)))?;
    // Главное работает дальше.
    let state = desk.shared()?.state;
    desk.update(|cx| {
        state.update(cx, |state, cx| {
            state.open_session(ID.into());
            cx.notify();
        })
    });
    desk.shows("готов")
}

#[test]
fn popped_windows_outlive_the_main_one_and_bring_it_back() -> Result<()> {
    let mut desk = open("printf 'готов\\n'; exec sleep 600")?;
    // Открыть главное заново можно только по папке проекта.
    let gone = std::env::temp_dir().join(format!("bdvr-popped-none-{}", std::process::id()));
    let state = desk.shared()?.state;
    let place = Place { home: gone.clone(), project: gone };
    desk.update(|cx| state.update(cx, |state, _| state.moved(std::sync::mpsc::channel().0, place)));
    // Смена проекта забыла очередь: возвращаем её.
    let screen = Screen::read("Task")?;
    screen.cards.into_values().try_for_each(|card| desk.know(card))?;
    desk.show(screen.view)?;
    pop(&mut desk, ID, Kind::Session)?;
    let window = only(&mut desk)?;
    desk.update(|cx| {
        let reopen: Reopen = Rc::new(move |_, cx| {
            cx.open_window(Default::default(), |_, cx| cx.new(|cx| Root::new(None, Options::default(), cx)))
        });
        popped::share(Arc::default(), reopen, cx);
    });
    desk.close()?;
    desk.until("окно живёт без главного", |d| Ok(shown(d, window)?.contains("готов")))?;
    assert_eq!(windows(&mut desk).len(), 1);
    // «Вернуть к списку» открывает главное заново и показывает в нём эту задачу.
    let session = desk.update(|cx| window.read(cx).map(|p| p.session().cloned()))?.context("не окно сессии")?;
    desk.update(|cx| session.update(cx, |_, cx| cx.emit(bdvr_native::session::Asked::Popin)));
    desk.settle()?;
    assert!(windows(&mut desk).is_empty());
    let back = desk.update(|cx| {
        let main = cx.windows().into_iter().find_map(|w| w.downcast::<Root>()).context("главного окна нет")?;
        let state = main.read(cx)?.shared().state.read(cx);
        anyhow::Ok((state.room(), state.picked().map(str::to_owned)))
    })?;
    assert_eq!(back, (Room::Session, Some(ID.to_owned())));
    Ok(())
}

#[test]
fn back_to_the_list_shows_the_session_in_the_main_window() -> Result<()> {
    let mut desk = open("printf 'готов\\n'; exec sleep 600")?;
    pop(&mut desk, ID, Kind::Session)?;
    let window = only(&mut desk)?;
    let session = desk.update(|cx| window.read(cx).map(|p| p.session().cloned()))?.context("не окно сессии")?;
    let state = desk.shared()?.state;
    desk.update(|cx| {
        state.update(cx, |state, _| {
            let at = state.real_now() - jiff::SignedDuration::from_hours(1);
            state.see(Some((at, |view, _, _| view.clone())));
        })
    });
    desk.update(|cx| session.update(cx, |_, cx| cx.emit(bdvr_native::session::Asked::Popin)));
    desk.settle()?;
    assert!(windows(&mut desk).is_empty());
    assert!(desk.update(|cx| state.read(cx).seeing().is_none()), "позвали к сессии: время настоящее");
    let shown = desk.update(|cx| {
        let state = state.read(cx);
        (state.room(), state.picked().map(str::to_owned))
    });
    assert_eq!(shown, (Room::Session, Some(ID.to_owned())));
    desk.shows("готов")
}

#[test]
fn a_double_click_on_a_task_opens_its_window() -> Result<()> {
    for (screen, pane) in [("Line", Pane::List), ("Kanban", Pane::Kanban)] {
        let mut desk = Desk::open(Screen::read(screen)?, false, SIZE)?;
        desk.open_pane(pane)?;
        let spot = desk.spot(ID)?.context("задача не нарисована")?;
        desk.double_click(spot.0, spot.1)?;
        let window = only(&mut desk).with_context(|| screen.to_owned())?;
        let (issue, kind) = desk.update(|cx| window.read(cx).map(|p| (p.issue().to_owned(), p.kind())))?;
        assert_eq!((issue.as_str(), kind), (ID, Kind::Task), "{screen}");
        // Последняя строка меню — «Отдельное окно».
        close(&mut desk, window)?;
        desk.press(MouseButton::Right, spot)?;
        desk.key("up")?;
        desk.key("enter")?;
        assert_eq!(windows(&mut desk).len(), 1, "{screen}: меню");
    }
    Ok(())
}

/// Терминал окна закрылся вместе с курсором: цифра по-прежнему отвечает на вопрос.
#[test]
fn keys_of_the_session_window_work_after_its_terminal_is_gone() -> Result<()> {
    let screen = Screen::read("SessionAsk")?;
    let id = screen.first.clone().context("выбранная задача")?;
    let mut card = screen.cards.get(&id).context("карточка")?.clone();
    let view = screen.view.clone();
    let mut desk = Desk::open(screen, false, SIZE)?;
    desk.serve(Script::new("printf 'готов\\n'; exec sleep 600"))?;
    pop(&mut desk, &id, Kind::Session)?;
    let window = only(&mut desk)?;
    desk.until("терминал окна", |d| Ok(shown(d, window)?.contains("готов")))?;
    card.session = None;
    desk.update(|cx| {
        window.update(cx, |popped, _, cx| {
            popped.shared().state.update(cx, |state, cx| {
                // Папки проекта нет: ответ кончится отказом, а не тишиной.
                let home = std::env::temp_dir().join("bdvr-popped-nowhere");
                state.moved(std::sync::mpsc::channel().0, Place { project: home.join("shop"), home });
                state.show(view);
                state.pick(id.clone());
                state.know(card);
                cx.notify();
            })
        })
    })?;
    desk.settle()?;
    assert_eq!(shown(&mut desk, window)?, "", "терминал остался");
    let one = gpui::Keystroke::parse("1")?;
    desk.update(|cx| cx.update_window(window.into(), |_, window, cx| window.dispatch_keystroke(one, cx)))?;
    desk.settle()?;
    let said = desk.update(|cx| {
        let session = window.read(cx)?.session().context("в окне нет сессии")?.clone();
        anyhow::Ok(session.read(cx).said(cx).map(str::to_owned))
    })?;
    assert!(said.is_some(), "цифра не дошла: ответ без проекта кончается отказом");
    Ok(())
}

#[test]
fn a_gone_button_in_a_layer_of_a_separate_window_leaves_keys_with_the_layer() -> Result<()> {
    let mut desk = open("exec sleep 600")?;
    pop(&mut desk, ID, Kind::Task)?;
    let window = only(&mut desk)?;
    let at = gpui::point(gpui::px(100.), gpui::px(100.));
    let layer = desk.update(|cx| {
        window.update(cx, |popped, window, cx| {
            common::over(&popped.shared().clone(), bdvr_native::parts::Place::At(at), window, cx)
        })
    })?;
    desk.wait(400)?;
    desk.update(|cx| window.update(cx, |_, window, cx| window.focus(&layer.read(cx).button.clone(), cx)))?;
    desk.settle()?;
    desk.update(|cx| {
        layer.update(cx, |layer, cx| {
            layer.shown = false;
            cx.notify();
        })
    });
    desk.settle()?;
    let held = desk.update(|cx| window.update(cx, |_, window, cx| layer.read(cx).keys.is_focused(window)))?;
    anyhow::ensure!(held, "клавиши ушли из меню отдельного окна");
    Ok(())
}

#[test]
fn a_session_chosen_to_open_apart_gets_its_own_window_and_the_main_one_stays() -> Result<()> {
    let mut desk = Desk::open(Screen::read("Main")?, false, SIZE)?;
    desk.serve(Script::new("exec sleep 600"))?;
    let window = settings::layer(Origin::Person, r#"{"window":{"session":"window"}}"#).0;
    desk.update(|cx| parts::wear(&[window], cx));
    // «Открыть сессию» в инспекторе.
    desk.click(1168., 486.)?;
    let apart = only(&mut desk)?;
    let room = desk.shared()?.state;
    assert_eq!(desk.update(|cx| room.read(cx).room()), Room::Queue);
    close(&mut desk, apart)
}

/// Листать и закончить показ пути можно только в главном окне: в отдельном он не начинается.
#[test]
fn the_path_show_does_not_start_in_a_window_that_cannot_end_it() -> Result<()> {
    let mut desk = open("exec sleep 600")?;
    pop(&mut desk, ID, Kind::Task)?;
    let window = only(&mut desk)?;
    desk.update(|cx| {
        bdvr_native::commands::install(cx);
        window.update(cx, |_, window, cx| bdvr_native::parts::raise(window, cx))
    })?;
    desk.settle()?;
    desk.update(|cx| cx.dispatch_action(&bdvr_native::commands::Run("tour")));
    desk.settle()?;
    let toured = desk.update(|cx| window.read(cx).map(|p| p.shared().state.read(cx).tour().is_some()))?;
    assert!(!toured);
    Ok(())
}
