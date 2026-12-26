pub const NAME: &str = "Найти или выполнить";
pub const TASKS: &str = "Задачи";
pub const EPICS: &str = "Эпики";
pub const COMMANDS: &str = "Команды";
pub const SETTINGS: &str = "Настройки";
pub const RECENT: &str = "Недавнее";

pub fn write(title: &str) -> String {
    format!("Записать задачу «{title}»")
}
