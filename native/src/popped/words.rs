//! Слова отдельных окон; те же, что у окна в `window/ui/words.ts`.
pub const GONE: &str = "Задачи в очереди больше нет";
pub const READY: &str = "Готова, когда";
pub const DOING: &str = "Что делает агент";
pub const WRITE: &str = "Написать агенту, потом Enter";

pub fn task(number: &str, title: &str) -> String {
    format!("Задача {number}, «{title}»")
}

pub fn session(number: &str, title: &str) -> String {
    format!("Сессия агента: задача {number}, «{title}»")
}
