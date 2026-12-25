//! Окно bdvr. Данные берёт из библиотеки `bdvr`, рисует страница из `ui/`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod act;
mod feed;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use act::Refusal;
use bdvr::board::Board;
use bdvr::clip;
use bdvr::view::View;
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State, WebviewWindow};

/// Сюда система складывает временное: учебные и тестовые проекты.
const TEMPORARY: [&str; 4] = ["/private/var/folders", "/var/folders", "/private/tmp", "/tmp"];

/// Проект, у которого есть доска очереди.
#[derive(Serialize)]
struct Project {
    path: PathBuf,
    running: bool,
    /// Его смотрели в прошлый раз.
    chosen: bool,
}

/// Идущая слежка: новый жетон останавливает прежнюю.
#[derive(Default)]
struct Watch {
    alive: Arc<()>,
    wake: Option<Sender<feed::Wake>>,
}

#[derive(Default)]
struct Watching(Mutex<Watch>);

impl Watching {
    fn lock(&self) -> MutexGuard<'_, Watch> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wake(&self, why: feed::Wake) {
        if let Some(wake) = &self.lock().wake {
            // Поток кончился — будить некого.
            let _ = wake.send(why);
        }
    }
}

/// Из всех папок доски — последняя, что есть на диске и не временная.
fn lasting(paths: Vec<PathBuf>, there: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    paths.into_iter().rev().find(|p| !TEMPORARY.iter().any(|t| p.starts_with(t)) && there(p))
}

fn home() -> Result<PathBuf, Refusal> {
    std::env::home_dir().ok_or(Refusal::NoHome)
}

fn other(e: impl std::fmt::Display) -> Refusal {
    Refusal::Other { text: format!("{e:#}") }
}

/// Файл с проектом, выбранным последним.
fn memory(app: &AppHandle) -> Result<PathBuf, Refusal> {
    Ok(app.path().app_config_dir().map_err(other)?.join("project"))
}

#[tauri::command]
fn projects(app: AppHandle) -> Result<Vec<Project>, Refusal> {
    let boards = match std::fs::read_dir(home()?.join(".config/bdvr")) {
        Ok(boards) => boards,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(other(e)),
    };
    let chosen = std::fs::read_to_string(memory(&app)?).map(PathBuf::from).ok();
    let mut all: Vec<Project> = boards
        .flatten()
        .filter_map(|board| Board::peek(&board.path()).ok())
        .filter_map(|peek| {
            let path = lasting(peek.projects, Path::is_dir)?;
            Some(Project { chosen: chosen.as_ref() == Some(&path), path, running: peek.running })
        })
        .collect();
    all.sort_by(|a, b| a.path.file_name().cmp(&b.path.file_name()).then_with(|| a.path.cmp(&b.path)));
    Ok(all)
}

/// Начинает слать странице снимки проекта `path` и запоминает выбор.
#[tauri::command]
fn watch(
    app: AppHandle,
    window: WebviewWindow,
    watching: State<'_, Watching>,
    path: PathBuf,
    channel: Channel<View>,
) -> Result<(), Refusal> {
    let alive = Arc::new(());
    *watching.lock() = Watch { alive: Arc::clone(&alive), wake: None };
    let memory = memory(&app)?;
    let kept = memory.parent().map_or(Ok(()), std::fs::create_dir_all);
    if let Err(e) = kept.and_then(|()| std::fs::write(&memory, path.display().to_string())) {
        eprintln!("выбор проекта не запомнен: {e}");
    }
    let visible = move || window.is_visible().unwrap_or(true) && !window.is_minimized().unwrap_or(false);
    let send = move |view| {
        if let Err(e) = channel.send(view) {
            eprintln!("снимок не ушёл на страницу: {e}");
        }
    };
    let wake = feed::follow(&home()?, &path, &alive, visible, send).map_err(other)?;
    let mut now = watching.lock();
    // Пока начинали, могли выбрать другой проект.
    if Arc::ptr_eq(&now.alive, &alive) {
        now.wake = Some(wake);
    }
    Ok(())
}

/// Следующие снимки — с карточкой задачи `id`.
#[tauri::command]
fn look(watching: State<'_, Watching>, id: String) {
    watching.wake(feed::Wake::Look(id));
}

#[tauri::command]
fn act(watching: State<'_, Watching>, path: PathBuf, what: act::Act) -> Result<(), Refusal> {
    act::perform(&home()?, &path, what)?;
    watching.wake(feed::Wake::Reread);
    Ok(())
}

/// Терминала у окна нет: не взял `pbcopy` — это отказ, а не строка OSC 52.
struct NoTerminal;

impl Write for NoTerminal {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(std::io::ErrorKind::Unsupported.into())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[tauri::command]
fn copy(path: PathBuf, session: Option<String>) -> Result<(), Refusal> {
    let line = act::command(&home()?, &path, session.as_deref())?;
    clip::copy(Command::new("pbcopy"), &line, &mut NoTerminal).map_err(|_| Refusal::NoClipboard)
}

fn main() {
    let run = tauri::Builder::default()
        .manage(Watching::default())
        .invoke_handler(tauri::generate_handler![projects, watch, look, act, copy])
        .run(tauri::generate_context!());
    if let Err(e) = run {
        eprintln!("окно не открылось: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Страница двуязычна: текст отсюда человек с английской системой увидел бы по-русски.
    #[test]
    fn the_program_writes_no_texts_for_a_person() {
        let sources = [include_str!("main.rs"), include_str!("act.rs"), include_str!("feed.rs")];
        let russian = |line: &str| {
            let code = line.split("//").next().unwrap_or_default();
            // Вывод в stderr окно не показывает.
            !code.contains("eprintln!")
                && code.split('"').skip(1).step_by(2).any(|s| s.chars().any(|c| ('а'..='я').contains(&c)))
        };
        let found: Vec<_> = sources
            .iter()
            .flat_map(|s| s.lines().take_while(|line| *line != "#[cfg(test)]"))
            .filter(|line| russian(line))
            .collect();
        assert!(found.is_empty(), "перенесите текст в window/ui/words.ts, а отсюда верните Refusal: {found:#?}");
    }

    #[test]
    fn temporary_and_missing_folders_are_not_projects() {
        let paths = |all: &[&str]| all.iter().map(PathBuf::from).collect();
        let there = |p: &Path| p != Path::new("/work/gone");

        let found = lasting(paths(&["/work/shop", "/private/tmp/stand", "/work/gone"]), there);
        assert_eq!(found, Some("/work/shop".into()));
        let temporary = ["/private/var/folders/ab/T/x", "/var/folders/ab/T/x", "/tmp/stand"];
        assert_eq!(lasting(paths(&temporary), there), None);
    }
}
