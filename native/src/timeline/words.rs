//! Слова шкалы времени.
use bdvr::view::Who;

pub const YOU: &str = "Вы";
pub const NOW: &str = "сейчас";
pub const AHEAD: &str = " · прогноз";

pub fn place(n: usize) -> String {
    format!("Место {n}")
}

pub fn who(kind: Option<Who>) -> &'static str {
    match kind {
        Some(Who::Agent) => "Работает агент",
        Some(Who::Program) => "Работает программа",
        Some(Who::Limit) => "Ждали лимита",
        Some(Who::Sleep) => "Компьютер спал",
        None => "Нужны вы",
    }
}
