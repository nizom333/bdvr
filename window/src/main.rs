//! Окно bdvr. Данные берёт из библиотеки `bdvr`, рисует страница из `ui/`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;

use bdvr::board::Board;
use serde::Serialize;

/// Проект, у которого есть доска очереди.
#[derive(Serialize)]
struct Project {
    path: PathBuf,
    running: bool,
}

#[tauri::command]
fn projects() -> Result<Vec<Project>, String> {
    let home = std::env::home_dir().ok_or("не найти домашнюю папку")?;
    let boards = match std::fs::read_dir(home.join(".config/bdvr")) {
        Ok(boards) => boards,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.to_string()),
    };
    Ok(boards
        .flatten()
        .filter_map(|board| Board::peek(&board.path()).ok())
        .filter_map(|peek| {
            let path = peek.projects.into_iter().rev().find(|p| p.is_dir())?;
            Some(Project { path, running: peek.running })
        })
        .collect())
}

fn main() {
    if let Err(e) =
        tauri::Builder::default().invoke_handler(tauri::generate_handler![projects]).run(tauri::generate_context!())
    {
        eprintln!("окно не открылось: {e}");
        std::process::exit(1);
    }
}
