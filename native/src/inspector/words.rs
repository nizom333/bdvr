//! Слова карточки выбранной задачи.
pub const PATH: &str = "Путь";
pub const CHANGES: &str = "Изменения";
pub const FEED: &str = "Лента";
pub const MODEL: &str = "Модель";
pub const TOKENS: &str = "Токены";

pub fn of(spent: &str, cap: &str) -> String {
    format!("{spent} из {cap}")
}
