//! Настройки для окна: что записано в файлах и запись той же дорогой, что у `bdvr config set`.
use std::path::Path;

use bdvr::settings::{self, Layer, Origin, Value};
use bdvr::{config, prefs};

/// Что лежит в файлах человека и проекта.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Files {
    pub layers: Vec<Layer>,
    /// Что в файлах не понято и пропущено.
    pub skipped: Vec<String>,
}

/// Почему значение не записано.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum No {
    /// Ослабит проверки: сначала пусть человек согласится.
    Weakens,
    /// Словами `bdvr config set`.
    Refused(String),
}

pub fn read(home: &Path, project: &Path) -> Files {
    let (layers, skipped) = config::layers(home, project);
    Files { layers, skipped }
}

/// Записывает значение, а без него — убирает, и отдаёт перечитанные файлы.
/// `shared` — в файл проекта; `sure` — человек уже согласился ослабить проверки.
pub fn set(
    home: &Path,
    project: &Path,
    key: &str,
    value: Option<Value>,
    shared: bool,
    sure: bool,
) -> Result<Files, No> {
    let entry = settings::find(key).map_err(No::Refused)?;
    let was = read(home, project).layers;
    // Отказ раньше вопроса: незачем соглашаться на то, чего не будет.
    let refused = settings::refusal(&was, entry, value.as_ref(), shared).is_some();
    let to = if shared { Origin::Project } else { Origin::Person };
    if !sure && !refused && settings::weakens(&was, to, entry, value.clone()) {
        return Err(No::Weakens);
    }
    prefs::write(home, project, entry, value, shared).map_err(|why| No::Refused(format!("{why:#}")))?;
    Ok(read(home, project))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::*;

    /// Свой дом с проектом внутри.
    fn stand(name: &str) -> (PathBuf, PathBuf) {
        let home = std::env::temp_dir().join(format!("bdvr-settings-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        let project = home.join("shop");
        fs::create_dir_all(&project).expect("папка проекта");
        (home, project)
    }

    fn now(files: &Files, key: &str) -> (Value, Origin) {
        settings::resolve(settings::find(key).expect("настройка"), &files.layers)
    }

    #[test]
    fn the_person_and_the_project_are_written_to_different_files_and_the_rest_of_the_file_stays() {
        let (home, project) = stand("files");
        let person = config::person(&home);
        fs::create_dir_all(person.parent().expect("папка")).expect("папка настроек");
        fs::write(&person, r#"{"queue": {"cap": 7}, "mine": {"x": 1}}"#).expect("файл");

        let files = set(&home, &project, "queue.parallel", Some(Value::Int(2)), false, false).expect("записано");
        assert_eq!(now(&files, "queue.parallel"), (Value::Int(2), Origin::Person));
        assert!(!project.join(".bdvr/config.json").exists());
        let text = fs::read_to_string(&person).expect("файл человека");
        assert!(text.contains("\"cap\": 7") && text.contains("mine"), "{text}");

        let files = set(&home, &project, "queue.parallel", Some(Value::Int(3)), true, false).expect("записано");
        assert_eq!(now(&files, "queue.parallel"), (Value::Int(3), Origin::Project));
        assert_eq!(fs::read_to_string(&person).expect("файл человека"), text);

        let files = set(&home, &project, "queue.parallel", None, true, false).expect("убрано");
        assert_eq!(now(&files, "queue.parallel"), (Value::Int(2), Origin::Person));
    }

    #[test]
    fn a_personal_setting_is_refused_to_the_project_in_the_words_of_the_command() {
        let (home, project) = stand("personal");
        let program = Some(Value::Text("~/bin/call".into()));
        let no = set(&home, &project, "queue.call_command", program, true, false).expect_err("отказ");
        assert_eq!(no, No::Refused(bdvr::words::key_is_personal("queue.call_command")));
        assert!(!project.join(".bdvr").exists());
    }

    #[test]
    fn checks_get_weaker_only_after_a_yes() {
        let (home, project) = stand("weaker");
        let off = || Some(Value::Bool(false));
        assert_eq!(set(&home, &project, "review.enabled", off(), false, false), Err(No::Weakens));
        assert!(!config::person(&home).exists());
        let files = set(&home, &project, "review.enabled", off(), false, true).expect("согласились");
        assert_eq!(now(&files, "review.enabled").0, Value::Bool(false));
        let on = Some(Value::Bool(true));
        assert!(set(&home, &project, "review.enabled", on, false, false).is_ok());
    }

    #[test]
    fn a_broken_file_is_not_rewritten() {
        let (home, project) = stand("broken");
        let person = config::person(&home);
        fs::create_dir_all(person.parent().expect("папка")).expect("папка настроек");
        fs::write(&person, "{ сломан").expect("файл");
        let no = set(&home, &project, "queue.ask", Some(Value::Bool(true)), false, false);
        assert!(matches!(no, Err(No::Refused(_))), "{no:?}");
        assert_eq!(fs::read_to_string(&person).expect("файл"), "{ сломан");
        assert!(!read(&home, &project).skipped.is_empty());
    }
}
