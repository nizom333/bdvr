//! Docker, который сессия подняла в своей рабочей копии. Compose называет проект по папке, и
//! без уборки базы и тома каждой задачи остались бы навсегда. Удаляются данные, поэтому только
//! то, что точно принадлежит этой копии.

use std::fs;
use std::path::{Component, Path};
use std::time::Duration;

use anyhow::Result;
use jiff::{SignedDuration, Timestamp};
use serde::Deserialize;

use crate::proc::{self, Cmd};

#[derive(Deserialize)]
struct Project {
    #[serde(rename = "Name")]
    name: String,
    /// Через запятую.
    #[serde(rename = "ConfigFiles", default)]
    files: String,
}

/// Останавливает compose-проект рабочей копии `copy` и удаляет его тома; возвращает, что убрано.
/// Docker нет или он не отвечает — убирать нечего.
///
/// Свой только проект, названный по папке копии. Общее имя из `compose.yml` или `.env` копия
/// делит с основным проектом, и вместе с ней ушла бы его база.
pub fn clean(copy: &Path, project: &Path) -> Result<Vec<String>> {
    let own = compose_name(copy);
    // Знаки в имени теряются: shop-1.2 и shop-12 для compose одно и то же.
    let beside = fs::read_dir(copy.parent().unwrap_or(copy)).into_iter().flatten().flatten().map(|e| e.path());
    let shared = beside.filter(|p| p != copy).chain([project.to_owned()]).any(|p| compose_name(&p) == own);
    if own.is_empty() || shared {
        return Ok(Vec::new());
    }
    let Ok(out) = docker(copy, &["compose", "ls", "-a", "--format", "json"]) else { return Ok(Vec::new()) };
    let all: Vec<Project> = if out.trim().is_empty() { Vec::new() } else { serde_json::from_str(&out)? };
    let running = all.iter().find(|p| p.name == own);
    if running.is_some_and(|p| !inside(&p.files, copy)) {
        return Ok(Vec::new());
    }
    let volumes = volumes(copy, &own)?;
    if running.is_none() && volumes.is_empty() {
        return Ok(Vec::new());
    }
    // Том старше копии подняла не она.
    let born = Timestamp::try_from(fs::metadata(copy)?.created()?)?;
    let mut ours = true;
    for v in &volumes {
        let made = docker(copy, &["volume", "inspect", "--format", "{{.CreatedAt}}", v])?;
        ours &= made.trim().parse::<Timestamp>()? >= born - SignedDuration::from_secs(2);
    }
    if running.is_some() {
        let down = ["compose", "-p", &own, "down", "--remove-orphans", "-v"];
        docker(copy, &down[..if ours { 6 } else { 5 }])?;
    }
    if !ours {
        return Ok(Vec::new());
    }
    let left = self::volumes(copy, &own)?;
    if !left.is_empty() {
        let args: Vec<&str> = ["volume", "rm"].into_iter().chain(left.iter().map(String::as_str)).collect();
        docker(copy, &args)?;
    }
    Ok(vec![own])
}

fn volumes(at: &Path, name: &str) -> Result<Vec<String>> {
    let label = format!("label=com.docker.compose.project={name}");
    let out = docker(at, &["volume", "ls", "-q", "--filter", &label])?;
    Ok(out.split_whitespace().map(str::to_owned).collect())
}

fn docker(at: &Path, args: &[&str]) -> Result<String> {
    proc::run(&Cmd {
        program: "docker".into(),
        args: args.iter().map(ToString::to_string).collect(),
        only: None,
        env: Vec::new(),
        // Папку копии могли уже убрать.
        dir: at.parent().unwrap_or(at).to_owned(),
        timeout: Duration::from_secs(120),
    })
}

/// Имя, которое compose даёт проекту папки: строчные a-z, цифры, «_» и «-», в начале не знак.
fn compose_name(dir: &Path) -> String {
    let name = dir.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    let name: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || "_-".contains(*c)).collect();
    name.trim_start_matches(['_', '-']).to_owned()
}

/// Все файлы проекта лежат в `dir`. С файлом снаружи он общий или чужой.
fn inside(files: &str, dir: &Path) -> bool {
    !files.is_empty()
        && files
            .split(',')
            .map(|f| Path::new(f.trim()))
            .all(|f| f.starts_with(dir) && f != dir && !f.components().any(|c| c == Component::ParentDir))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_lies_in_the_copy_is_ours() {
        let copy = Path::new("/p/shop/.claude/worktrees/shop-12");
        assert!(inside("/p/shop/.claude/worktrees/shop-12/compose.yml", copy));
        for foreign in [
            "",
            "/p/shop/compose.yml",
            "/p/shop/.claude/worktrees/shop-12.1/compose.yml",
            "/p/shop/.claude/worktrees/shop-12/compose.yml,/p/shop/compose.yml",
            "/p/shop/.claude/worktrees/shop-12/../../../compose.yml",
        ] {
            assert!(!inside(foreign, copy), "{foreign}");
        }
        assert_eq!(compose_name(Path::new("/p/_Shop-12.1")), "shop-121");
    }

    /// Нужен живой Docker: cargo test --lib dock -- --ignored
    #[test]
    #[ignore = "нужен живой Docker"]
    fn only_fresh_volumes_of_the_copy_are_removed() {
        let dir = tempfile::TempDir::new().unwrap();
        let copy = dir.path().join("bdvr-dock-check.1");
        let data = |name: &str| format!("{name}_data");
        let make = |name: &str| {
            let label = format!("com.docker.compose.project={name}");
            docker(&copy, &["volume", "create", "--label", &label, &data(name)]).unwrap();
        };
        let exists = |name: &str| !volumes(&copy, name).unwrap().is_empty();
        let none = Vec::<String>::new();
        let shop = Path::new("/p/shop");
        make("bdvr-dock-check1");
        std::thread::sleep(Duration::from_secs(4));
        fs::create_dir(&copy).unwrap();
        let old = clean(&copy, shop).unwrap();
        let old_stays = exists("bdvr-dock-check1");
        docker(&copy, &["volume", "rm", &data("bdvr-dock-check1")]).unwrap();

        make("bdvr-dock-check1");
        make("bdvr-dock-check12");
        let of_project = clean(&copy, &copy).unwrap();
        let twin = dir.path().join("bdvr-dock-check1");
        fs::create_dir(&twin).unwrap();
        let of_twin = clean(&copy, shop).unwrap();
        fs::remove_dir(&twin).unwrap();
        let own = clean(&copy, shop).unwrap();
        let (own_stays, foreign_stays) = (exists("bdvr-dock-check1"), exists("bdvr-dock-check12"));
        docker(&copy, &["volume", "rm", &data("bdvr-dock-check12")]).unwrap();

        assert_eq!((old, old_stays), (none.clone(), true), "том был до копии");
        assert_eq!((of_project, of_twin), (none.clone(), none), "имя общее с проектом или другой копией");
        assert_eq!((own, own_stays, foreign_stays), (vec!["bdvr-dock-check1".into()], false, true));
    }
}
