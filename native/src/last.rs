//! Какой проект открыть, когда папку не назвали: из Finder и при входе в Mac она — корень диска.
use std::path::{Path, PathBuf};

fn file(home: &Path) -> PathBuf {
    home.join(".config/bdvr/native-project")
}

/// Помнит показанный проект между запусками.
pub fn remember(home: &Path, project: &Path) {
    let file = file(home);
    // Не записалось — в следующий раз откроется другой проект, и только.
    let _ = file
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(file, project.as_os_str().as_encoded_bytes()));
}

/// Папка запуска, а без неё — последний показанный проект, идущий, первый из известных или домашняя папка:
/// в ней окно само предложит выбрать другую.
pub fn project(home: &Path, here: Option<PathBuf>) -> PathBuf {
    if let Some(here) = here.filter(|p| p.parent().is_some()) {
        return here;
    }
    let last = std::fs::read_to_string(file(home)).ok().map(PathBuf::from).filter(|p| p.is_dir());
    last.unwrap_or_else(|| {
        let all = bdvr_desk::projects::list(home, None).unwrap_or_default();
        let found = all.iter().find(|p| p.running).or(all.first());
        found.map_or_else(|| home.to_owned(), |p| p.path.clone())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_without_a_folder_returns_to_the_last_project() {
        let home = std::env::temp_dir().join(format!("bdvr-last-{}", std::process::id()));
        let shop = home.join("shop");
        std::fs::create_dir_all(&shop).expect("папка");
        assert_eq!(project(&home, Some("/".into())), home);
        remember(&home, &shop);
        assert_eq!(project(&home, Some("/".into())), shop);
        assert_eq!(project(&home, Some("/work/blog".into())), Path::new("/work/blog"));
        // Проект с диска убрали.
        std::fs::remove_dir(&shop).expect("папка");
        assert_eq!(project(&home, None), home);
        std::fs::remove_dir_all(&home).expect("уборка");
    }
}
