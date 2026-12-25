//! Окно bdvr. Данные берёт из библиотеки `bdvr`, рисует страница из `ui/`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod feed;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use bdvr::board::Board;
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

/// Жетон идущей слежки: новый останавливает прежнюю.
#[derive(Default)]
struct Watching(Mutex<Arc<()>>);

/// Из всех папок доски — последняя, что есть на диске и не временная.
fn lasting(paths: Vec<PathBuf>, there: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    paths.into_iter().rev().find(|p| !TEMPORARY.iter().any(|t| p.starts_with(t)) && there(p))
}

fn home() -> Result<PathBuf, String> {
    Ok(std::env::home_dir().ok_or("не найти домашнюю папку")?)
}

/// Файл с проектом, выбранным последним.
fn memory(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app.path().app_config_dir().map_err(|e| e.to_string())?.join("project"))
}

#[tauri::command]
fn projects(app: AppHandle) -> Result<Vec<Project>, String> {
    let boards = match std::fs::read_dir(home()?.join(".config/bdvr")) {
        Ok(boards) => boards,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.to_string()),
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
) -> Result<(), String> {
    let alive = Arc::new(());
    *watching.0.lock().unwrap_or_else(PoisonError::into_inner) = Arc::clone(&alive);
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
    feed::follow(&home()?, &path, &alive, visible, send).map_err(|e| format!("{e:#}"))
}

fn main() {
    let run = tauri::Builder::default()
        .manage(Watching::default())
        .invoke_handler(tauri::generate_handler![projects, watch])
        .run(tauri::generate_context!());
    if let Err(e) = run {
        eprintln!("окно не открылось: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
