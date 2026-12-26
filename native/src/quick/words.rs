//! Слова строки быстрой задачи.
pub const TITLE: &str = "Быстрая задача";
pub const NAME: &str = "Что сделать?";
pub const WRITE: &str = "Записать";
pub const OPEN_ALIKE: &str = "Открыть её";
pub const OTHER: &str = "Это другое";
pub const HINT: &str = "Tab меняет режим. Критерии и сложность допишет sonnet.";
pub const NO_PROJECT: &str = "Записать некуда: откройте проект в окне bdvr.";

pub fn alike(id: &str, title: &str, done: bool) -> String {
    let what = if done { "Похожая уже сделана" } else { "Похожая уже есть" };
    format!("{what}: {id} «{title}». Enter запишет и эту.")
}

pub fn project(name: &str) -> String {
    format!("в проект {name}")
}

pub fn keyless(project: &str) -> String {
    format!("⌃⌥Пробел занят, строка — в меню «Файл» · {project}")
}
