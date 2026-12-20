//! Docker, который сессия подняла в своей рабочей копии. Compose называет проект по папке, и
//! без уборки базы и тома каждой задачи остались бы навсегда. Удаляются данные, поэтому только
//! то, что точно принадлежит этой копии.

use std::path::{Component, Path};
use std::time::Duration;

use anyhow::Result;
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

/// Останавливает compose-проекты рабочей копии `copy` и удаляет их тома; возвращает имена.
/// Docker нет или он не отвечает — убирать нечего.
pub fn clean(copy: &Path, project: &Path) -> Result<Vec<String>> {
    let Ok(out) = docker(copy, &["compose", "ls", "-a", "--format", "json"]) else { return Ok(Vec::new()) };
    let all: Vec<Project> = if out.trim().is_empty() { Vec::new() } else { serde_json::from_str(&out)? };
    let own = compose_name(copy);
    let mut names: Vec<String> = all.iter().filter(|p| inside(&p.files, copy)).map(|p| p.name.clone()).collect();
    // Контейнеры сессия могла убрать сама, а тома оставить. Проект с тем же именем, но с чужими
    // файлами — не наш.
    if !all.iter().any(|p| p.name == own) && !volumes(copy, &own)?.is_empty() {
        names.push(own);
    }
    let keep = compose_name(project);
    names.retain(|n| !n.is_empty() && *n != keep);
    for name in &names {
        docker(copy, &["compose", "-p", name, "down", "-v", "--remove-orphans"])?;
        let left = volumes(copy, name)?;
        if !left.is_empty() {
            let args: Vec<&str> = ["volume", "rm"].into_iter().chain(left.iter().map(String::as_str)).collect();
            docker(copy, &args)?;
        }
    }
    Ok(names)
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
    fn left_volume_of_the_copy_is_removed_and_a_foreign_one_stays() {
        let copy = std::env::temp_dir().join("bdvr-dock-check-1");
        let make = |name: &str| {
            let label = format!("com.docker.compose.project={name}");
            docker(&copy, &["volume", "create", "--label", &label, &format!("{name}_data")]).unwrap();
        };
        make("bdvr-dock-check-1");
        make("bdvr-dock-check-12");
        assert_eq!(clean(&copy, &copy).unwrap(), Vec::<String>::new(), "тома самого проекта не трогаются");
        assert_eq!(clean(&copy, Path::new("/p/shop")).unwrap(), ["bdvr-dock-check-1"]);
        let foreign = volumes(&copy, "bdvr-dock-check-12").unwrap();
        docker(&copy, &["volume", "rm", "bdvr-dock-check-12_data"]).unwrap();
        assert_eq!(foreign, ["bdvr-dock-check-12_data"]);
        assert!(volumes(&copy, "bdvr-dock-check-1").unwrap().is_empty());
    }
}
