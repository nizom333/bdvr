//! Быстрая задача: строка поверх других программ и запись в настоящее хранилище.
mod common;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};

use anyhow::{Context as _, Result, ensure};
use bdvr::board::Board;
use bdvr::model::{Issue, Status};
use bdvr::store::Store;
use bdvr::tasks::Door;
use bdvr_desk::act::{Refusal, Way};
use bdvr_native::app::{Live, Root};
use bdvr_native::quick::{self, Quick};
use bdvr_native::state::Place;
use common::{Desk, Screen};
use gpui::WindowHandle;

/// Свой проект во временной папке; она убирается вместе с ним.
struct Shop {
    home: PathBuf,
    project: PathBuf,
}

impl Drop for Shop {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

type Asked = Arc<Mutex<Vec<String>>>;

impl Shop {
    fn new(name: &str) -> Result<Self> {
        let home = std::env::temp_dir().join(format!("bdvr-native-quick-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let project = home.join("shop");
        std::fs::create_dir_all(project.join(".bdvr"))?;
        std::fs::write(project.join(".bdvr/config.json"), r#"{"tasks": {"store": "own"}}"#)?;
        let git = std::process::Command::new("git").args(["init", "-q"]).current_dir(&project).status()?;
        ensure!(git.success(), "git init");
        Store::create(&home.join(".config/bdvr"), &project, "shop", "Анна")?;
        Board::open(&home.join(".config/bdvr"), &project)?;
        Ok(Self { home, project })
    }

    /// Главное окно на этом проекте; модель отвечает `criteria`, а спросили её о `Asked`.
    fn desk(&self, criteria: Option<&'static str>) -> Result<(Desk, Asked)> {
        let place = Place { home: self.home.clone(), project: self.project.clone() };
        let live = Live { wake: mpsc::channel().0, alive: Arc::new(()), place, source: None };
        let mut desk = Desk::open_with(Screen::read("Main")?, false, (1440, 900), Some(live), None)?;
        let asked = Asked::default();
        let (heard, home) = (asked.clone(), self.home.clone());
        let fill: quick::Fill = Arc::new(move |home, project, issue| {
            let door = Door::of(home, project)?;
            let status = door.list()?.into_iter().find(|i| i.id == issue).map(|i| i.status);
            heard.lock().expect("замок").push(format!("{status:?}"));
            criteria.map(|c| vec![c.to_owned()]).ok_or(Refusal::NoBoard)
        });
        desk.update(|cx| quick::install(home, fill, cx));
        Ok((desk, asked))
    }

    fn tasks(&self) -> Result<Vec<Issue>> {
        Door::of(&self.home, &self.project)?.list()
    }
}

fn call(desk: &mut Desk) -> Result<WindowHandle<Quick>> {
    desk.update(quick::call);
    desk.settle()?;
    desk.update(|cx| quick::window(cx)).context("строка не открылась")
}

fn write(desk: &mut Desk, line: WindowHandle<Quick>, title: &str) -> Result<()> {
    desk.update(|cx| line.update(cx, |quick, _, cx| quick.title().clone().update(cx, |t, cx| t.set_text(title, cx))))?;
    desk.settle()
}

fn said(desk: &mut Desk, line: WindowHandle<Quick>) -> Result<String> {
    desk.update(|cx| line.update(cx, |quick, _, _| quick.said()))
}

fn open(desk: &mut Desk) -> bool {
    desk.update(|cx| quick::window(cx).is_some())
}

#[test]
fn enter_writes_the_task_with_its_mode_and_the_model_adds_the_criteria() -> Result<()> {
    let shop = Shop::new("enter")?;
    let (mut desk, asked) = shop.desk(Some("Остаток виден"))?;
    let line = call(&mut desk)?;
    assert_eq!(call(&mut desk)?, line, "второй раз открывать нечего");
    // Пустое не записывается.
    desk.key_in(line.into(), "enter")?;
    assert!(shop.tasks()?.is_empty() && open(&mut desk));

    write(&mut desk, line, "Остаток в карточке")?;
    let way = |desk: &mut Desk| desk.update(|cx| line.update(cx, |quick, _, _| quick.way()));
    desk.key_in(line.into(), "tab")?;
    desk.key_in(line.into(), "tab")?;
    assert_eq!(way(&mut desk)?, Way::Stop);
    desk.key_in(line.into(), "tab")?;
    desk.key_in(line.into(), "shift-tab")?;
    assert_eq!(way(&mut desk)?, Way::Stop);
    desk.key_in(line.into(), "enter")?;
    desk.settle()?;
    assert!(!open(&mut desk), "записано — строка закрылась");
    let tasks = shop.tasks()?;
    let [task] = tasks.as_slice() else { anyhow::bail!("{tasks:?}") };
    assert_eq!((task.title.as_str(), task.status), ("Остаток в карточке", Status::Open));
    assert_eq!(task.acceptance_criteria, "- [ ] Остаток виден");
    assert!(task.labels.iter().any(|l| l.contains("stop") || l.contains("mode")), "{:?}", task.labels);
    assert_eq!(asked.lock().expect("замок").as_slice(), ["Some(Deferred)"], "очередь ждала критериев");
    Ok(())
}

#[test]
fn an_alike_task_is_named_and_written_only_when_asked_again() -> Result<()> {
    let shop = Shop::new("alike")?;
    // Модель не ответила: задача всё равно достаётся очереди.
    let (mut desk, _) = shop.desk(None)?;
    let line = call(&mut desk)?;
    write(&mut desk, line, "Печать чека")?;
    desk.key_in(line.into(), "enter")?;
    desk.settle()?;
    let first = shop.tasks()?.pop().context("не записана")?;
    assert_eq!(first.status, Status::Open);

    let line = call(&mut desk)?;
    write(&mut desk, line, "Печать чека")?;
    desk.key_in(line.into(), "enter")?;
    desk.settle()?;
    let words = said(&mut desk, line)?;
    assert!(words.contains(&first.id) && words.contains("Похожая уже есть"), "{words}");
    assert_eq!(shop.tasks()?.len(), 1);
    // Правят название — и о похожей речи нет, пока не спросят снова.
    desk.key_in(line.into(), "backspace")?;
    assert!(said(&mut desk, line)?.starts_with("Tab меняет режим"));
    write(&mut desk, line, "Печать чека")?;
    desk.key_in(line.into(), "enter")?;
    desk.settle()?;
    assert_eq!(shop.tasks()?.len(), 1);
    desk.key_in(line.into(), "enter")?;
    desk.settle()?;
    assert_eq!((shop.tasks()?.len(), open(&mut desk)), (2, false));
    Ok(())
}

#[test]
fn an_alike_task_is_opened_in_the_real_time() -> Result<()> {
    let shop = Shop::new("alike-open")?;
    let (mut desk, _) = shop.desk(None)?;
    for _ in 0..2 {
        let line = call(&mut desk)?;
        write(&mut desk, line, "Печать чека")?;
        desk.key_in(line.into(), "enter")?;
        desk.settle()?;
    }
    let state = desk.shared()?.state;
    desk.update(|cx| {
        state.update(cx, |state, _| {
            let at = state.real_now() - jiff::SignedDuration::from_hours(1);
            state.see(Some((at, |view, _, _| view.clone())));
        })
    });
    let line = desk.update(|cx| quick::window(cx)).context("строка не открылась")?;
    desk.update(|cx| line.update(cx, |quick, window, cx| quick.open_alike(window, cx)))?;
    desk.settle()?;
    assert!(desk.update(|cx| state.read(cx).seeing().is_none()));
    Ok(())
}

#[test]
fn escape_closes_the_line_and_leaves_the_window_as_it_was() -> Result<()> {
    let shop = Shop::new("escape")?;
    let (mut desk, _) = shop.desk(None)?;
    let line = call(&mut desk)?;
    write(&mut desk, line, "Передумали")?;
    desk.key_in(line.into(), "escape")?;
    desk.settle()?;
    assert!(!open(&mut desk) && shop.tasks()?.is_empty());
    assert!(desk.update(|cx| cx.windows().iter().any(|w| w.downcast::<Root>().is_some())));
    Ok(())
}
