//! Слова меню, что складываются из состояния; названия команд — в самой таблице.
pub const UNDO: &str = "Отменить";
pub const REDO: &str = "Повторить";
pub const RECENT: &str = "Открыть недавний";
pub const WEAKENS: &str = "Это ослабит проверки: верните прежнее значение в настройках, там спросят согласия.";

pub fn undo(what: &str) -> String {
    format!("{UNDO}: {what}")
}

pub fn redo(what: &str) -> String {
    format!("{REDO}: {what}")
}

/// Номер — когда задача одна.
fn about(what: &str, one: &str, number: Option<&str>, count: usize) -> String {
    match number {
        Some(number) => format!("{what} {one} {number}"),
        None => format!("{what}, {}", crate::words::tasks(count)),
    }
}

pub fn deferring(number: Option<&str>, count: usize) -> String {
    about("отложить", "задачу", number, count)
}

pub fn duplicating(number: Option<&str>, count: usize) -> String {
    about("закрыть как дубль", "задачу", number, count)
}

pub fn mode_of(number: Option<&str>, count: usize) -> String {
    about("режим", "задачи", number, count)
}

pub fn setting(title: &str) -> String {
    format!("настройка «{title}»")
}
