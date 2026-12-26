//! «Первый запуск»: окно открывается само у неготового проекта и само в него ничего не пишет.
#![cfg(target_os = "macos")]
mod common;

use std::fs;

use anyhow::{Context, Result};
use bdvr::first::Folder;
use bdvr_native::first;
use common::settings::{folder, project};

/// Все файлы проекта с содержимым.
fn files(dir: &std::path::Path) -> Vec<(std::path::PathBuf, Vec<u8>)> {
    let mut all = Vec::new();
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        match entry.path() {
            path if path.is_dir() => all.extend(files(&path)),
            path => all.push((path.clone(), fs::read(path).unwrap_or_default())),
        }
    }
    all.sort();
    all
}

#[test]
fn it_opens_by_itself_for_a_project_that_is_not_ready_and_writes_nothing() -> Result<()> {
    let (home, mut desk) = project("first-greet")?;
    let before = files(&home.0.join("shop"));
    let state = desk.shared()?.state;
    desk.update(|cx| first::greet(&state, None, cx));
    desk.settle()?;
    let window = desk.update(first::window).context("окно не открылось")?;
    let startable = desk.update(|cx| window.update(cx, |first, _, cx| first.startable(cx)))?;
    assert!(!startable, "проверки слияния нет: начинать нечем");
    assert_eq!(files(&home.0.join("shop")), before);
    Ok(())
}

#[test]
fn start_is_offered_only_for_a_ready_project() -> Result<()> {
    for (asked, ready) in [(folder(), true), (Folder::default(), false)] {
        let (_home, mut desk) = project(&format!("first-ready-{ready}"))?;
        let state = desk.shared()?.state;
        desk.update(|cx| first::open_with(&state, None, asked, cx));
        desk.settle()?;
        let window = desk.update(first::window).context("окно не открылось")?;
        assert_eq!(desk.update(|cx| window.update(cx, |first, _, cx| first.startable(cx)))?, ready);
    }
    Ok(())
}
