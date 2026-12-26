//! Слова окна настроек, общие для всех разделов.
use super::When;

pub const WINDOW: &str = "Настройки";
pub const FIND: &str = "Найти";
pub const FIND_NAME: &str = "Найти настройку";
pub const FIND_CLEAR: &str = "Очистить поиск";
pub const EVERYWHERE: &str = "Все проекты";
pub const DEFAULT: &str = "Умолчание";
pub const FOUND_ABOUT: &str = "Правьте прямо здесь.";
pub const NOT_FOUND: &str = "Такой настройки нет. Попробуйте другое слово или ключ, например queue.parallel.";
pub const CHANGED: &str = "изменено";
pub const FOR_ALL: &str = "для всех";
pub const IDLE: &str = "не действует";
pub const NOT_SET: &str = "не задано";
pub const NEVER: &str = "не бывает";
pub const PERSONAL: &str = "Задаётся только для всех проектов: чужой репозиторий это не поменяет.";
pub const STRONGER: &str = "Проект может это только усилить.";
pub const KEEP: &str = "Оставить как было";
pub const WEAKEN: &str = "Ослабить";
pub const OWN: &str = "Своё имя…";
pub const OWN_HINT: &str = "claude-…";
pub const COPY: &str = "Скопировать команду";
/// Подпись кнопки в системном окне выбора папки: папки с точкой оно прячет.
pub const SERVICE_KEY: &str = "это служебная клавиша: стрелки, Enter и Tab не переназначить";
pub const CHOOSE: &str = "Папка аккаунта (скрытые — ⇧⌘.)";

/// «каждые 3 эпика».
pub fn every(n: u32) -> String {
    match (n, n % 10, n % 100) {
        (0, ..) => "никогда".into(),
        (1, ..) => "каждый эпик".into(),
        (_, 1, t) if t != 11 => format!("каждый {n} эпик"),
        (_, 2..=4, t) if !(12..=14).contains(&t) => format!("каждые {n} эпика"),
        _ => format!("каждые {n} эпиков"),
    }
}

/// «Только shop».
pub fn only(project: &str) -> String {
    format!("Только {project}")
}

/// То же пометкой у строки.
pub fn only_mark(project: &str) -> String {
    format!("только {project}")
}

pub fn found(n: usize) -> String {
    format!("Найдено: {n}")
}

pub fn back_to(value: &str) -> String {
    format!("Вернуть: {value}")
}

pub fn less(title: &str) -> String {
    format!("Меньше: {title}")
}

pub fn more(title: &str) -> String {
    format!("Больше: {title}")
}

pub fn remove(word: &str) -> String {
    format!("Убрать {word}")
}

pub fn remove_account(name: &str) -> String {
    format!("Убрать аккаунт {name} из списка")
}

pub fn add_to(title: &str) -> String {
    format!("{title}: добавить")
}

pub fn weakens(project: Option<&str>) -> String {
    match project {
        Some(name) => format!("Это ослабит проверки в {name}."),
        None => "Это ослабит проверки во всех проектах.".into(),
    }
}

/// У проекта записано своё: значение для всех в нём не видно.
pub fn own_there(project: &str, value: &str) -> String {
    format!("В {project} действует своё: {value}.")
}

/// То же под самой строкой.
pub fn own_here(project: &str, value: &str) -> String {
    format!("В {project} действует {value}")
}

pub fn skipped(what: &str) -> String {
    format!("В файле настроек не понято и пропущено: {what}")
}

pub fn when(when: When) -> &'static str {
    match when {
        When::Now => "Действует сразу.",
        When::Run => "Со следующего запуска очереди.",
        // Кнопки «Применить» у очереди нет: новое она берёт по `bdvr resume`.
        When::Resume => "Идущая очередь возьмёт, когда вы остановите её и продолжите.",
        When::Clean => "При следующей уборке.",
    }
}
