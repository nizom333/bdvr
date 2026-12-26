//! Списки в файлах проекта, которые пополняют и чистят из окна: что принести в копию задачи
//! (`.worktreeinclude`), какие переменные окружения отдать сессии (`.bdvr/env`) и правку каких файлов
//! вливает только человек (`.bdvr/guard`). Комментарии и порядок остального в файле не меняются.
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail, ensure};

use crate::{dotdir, environ, scripts, words, work};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum List {
    Worktree,
    Env,
    Guard,
}

impl List {
    /// Путь в проекте: в папке `.bdvr` — того из двух имён, где файл уже есть.
    fn name(self, root: &Path) -> String {
        match self {
            List::Worktree => ".worktreeinclude".to_owned(),
            List::Env => in_dot(root, environ::FILE),
            List::Guard => in_dot(root, scripts::GUARD),
        }
    }
}

pub(crate) fn in_dot(root: &Path, file: &str) -> String {
    let [new, old] = dotdir::names(file);
    if !root.join(&new).exists() && root.join(&old).exists() { old } else { new }
}

/// Файл списка. Ссылка наружу — отказ: чужой репозиторий перенаправил бы запись на файл человека.
fn file(project: &Path, list: List) -> Result<PathBuf> {
    let root = work::main_folder(project);
    let name = list.name(&root);
    let path = root.join(&name);
    if path.symlink_metadata().is_ok() || path.parent().is_some_and(|dir| dir.symlink_metadata().is_ok()) {
        let real = fs::canonicalize(if path.symlink_metadata().is_ok() {
            &path
        } else {
            path.parent().context("папка")?
        });
        let want = fs::canonicalize(&root).map(|root| match path.symlink_metadata() {
            Ok(_) => root.join(&name),
            Err(_) => root.join(Path::new(&name).parent().unwrap_or(Path::new(""))),
        });
        ensure!(matches!((real, want), (Ok(a), Ok(b)) if a == b), words::not_plain(&path));
    }
    Ok(path)
}

fn text(path: &Path) -> Result<String> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(e).with_context(|| format!("не прочитать {}", path.display())),
    }
}

/// Строка `.bdvr/guard` так, как её сравнивает сторож.
pub(crate) fn guarded(line: &str) -> &str {
    line.trim_start_matches("./").trim_matches('/')
}

fn entry(line: &str) -> Option<&str> {
    let line = line.trim();
    (!line.is_empty() && !line.starts_with('#')).then_some(line)
}

pub fn read(project: &Path, list: List) -> Result<Vec<String>> {
    Ok(text(&file(project, list)?)?.lines().filter_map(entry).map(str::to_owned).collect())
}

/// Дописывает строку; уже есть — ничего не делает. Значение переменной не принимается и в отказе не
/// повторяется: это может быть ключ.
pub fn add(project: &Path, list: List, new: &str) -> Result<()> {
    let new = new.trim();
    match list {
        List::Env => {
            ensure!(!new.contains('='), words::ONLY_NAME);
            let name = new.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                && new.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
            ensure!(name, words::NOT_A_NAME);
        }
        List::Worktree | List::Guard => {
            ensure!(entry(new).is_some() && !new.chars().any(char::is_control), words::NOT_A_PATH);
            // Сторож сравнивает пути буквально: такая строка ничего бы не сторожила, а выглядела бы так.
            let parts = guarded(new).split('/');
            let literal = !new.starts_with('/')
                && !new.contains(['*', '?'])
                && parts.into_iter().all(|p| !["", ".", ".."].contains(&p));
            ensure!(list != List::Guard || literal, words::NOT_PLAIN_PATH);
        }
    }
    let path = file(project, list)?;
    let mut all = text(&path)?;
    if all.lines().filter_map(entry).any(|line| line == new) {
        return Ok(());
    }
    if !all.is_empty() && !all.ends_with('\n') {
        all.push('\n');
    }
    all.push_str(new);
    all.push('\n');
    write(&path, &all)
}

pub fn remove(project: &Path, list: List, old: &str) -> Result<()> {
    let path = file(project, list)?;
    let all = text(&path)?;
    let left: String = all.split_inclusive('\n').filter(|line| entry(line) != Some(old)).collect();
    if left == all {
        return Ok(());
    }
    write(&path, &left)
}

fn write(path: &Path, text: &str) -> Result<()> {
    let Some(dir) = path.parent() else { bail!("нет папки у {}", path.display()) };
    fs::create_dir_all(dir)?;
    fs::write(path, text).with_context(|| format!("не записать {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_grows_and_shrinks_and_the_rest_of_the_file_stays() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path();
        assert!(read(project, List::Env).unwrap().is_empty(), "файла нет");
        add(project, List::Env, " APP_KEY ").unwrap();
        add(project, List::Env, "APP_KEY").unwrap();
        add(project, List::Env, "DB_PORT").unwrap();
        assert_eq!(fs::read_to_string(project.join(".bdvr/env")).unwrap(), "APP_KEY\nDB_PORT\n");

        fs::write(project.join(".worktreeinclude"), "# для тестов\n.env.testing").unwrap();
        add(project, List::Worktree, "certs/*.pem").unwrap();
        remove(project, List::Worktree, ".env.testing").unwrap();
        assert_eq!(fs::read_to_string(project.join(".worktreeinclude")).unwrap(), "# для тестов\ncerts/*.pem\n");
        assert_eq!(read(project, List::Worktree).unwrap(), ["certs/*.pem"]);
    }

    #[test]
    fn the_guarded_files_are_listed_in_the_old_folder_when_it_is_the_one_in_use() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path();
        add(project, List::Guard, "package.json").unwrap();
        assert_eq!(fs::read_to_string(project.join(".bdvr/guard")).unwrap(), "package.json\n");
        for idle in ["docker/*", "../x", "/etc/hosts", "a?.sh", ".", "./", "a//b", "a/./b"] {
            assert!(add(project, List::Guard, idle).is_err(), "{idle}");
        }
        add(project, List::Guard, "./docker/").unwrap();
        remove(project, List::Guard, "./docker/").unwrap();
        remove(project, List::Guard, "package.json").unwrap();
        assert!(read(project, List::Guard).unwrap().is_empty());

        let old = tempfile::tempdir().unwrap();
        fs::create_dir(old.path().join(".bdv")).unwrap();
        fs::write(old.path().join(".bdv/guard"), "a\n").unwrap();
        add(old.path(), List::Guard, "b").unwrap();
        assert_eq!(read(old.path(), List::Guard).unwrap(), ["a", "b"]);
        assert!(!old.path().join(".bdvr").exists());
    }

    #[test]
    fn a_value_is_not_taken_and_not_repeated_in_the_refusal() {
        let dir = tempfile::tempdir().unwrap();
        for bad in ["TOKEN=s3cret", "TOKEN =s3cret", "=", "1ST", "A B", "", "# A"] {
            let why = add(dir.path(), List::Env, bad).unwrap_err().to_string();
            assert!(!why.contains("s3cret"), "{why}");
        }
        for bad in ["", "  ", "#x", "a\nb"] {
            assert!(add(dir.path(), List::Worktree, bad).is_err(), "{bad:?}");
        }
        assert!(!dir.path().join(".bdvr").exists() && !dir.path().join(".worktreeinclude").exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_out_of_the_project_is_not_written_through() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let (project, outside) = (dir.path().join("shop"), dir.path().join("secret"));
        fs::create_dir(&project).unwrap();
        fs::write(&outside, "KEEP\n").unwrap();
        symlink(&outside, project.join(".worktreeinclude")).unwrap();
        assert!(add(&project, List::Worktree, "a").is_err());
        symlink(dir.path(), project.join(".bdvr")).unwrap();
        assert!(add(&project, List::Env, "A").is_err());
        assert_eq!(fs::read_to_string(&outside).unwrap(), "KEEP\n");
        assert!(!dir.path().join("env").exists());
    }
}
