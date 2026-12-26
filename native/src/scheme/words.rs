//! Слова «Схемы»: этажи, кнопки камеры и подсказки.
pub const TASK: (&str, &str) = ("Ветка задачи", "своя у каждой");
pub const RELEASE: (&str, &str) = ("Выпуск", "по вашему слову");
pub const LIVE: &str = "У покупателей";
pub const NEVER: &str = "ещё не было";
pub const MAIN: &str = "основная ветка";
pub const TOGETHER: &str = "готовые задачи вместе";

pub const LEFT: &str = "Повернуть влево";
pub const RIGHT: &str = "Повернуть вправо";
pub const LESS: &str = "Отдалить";
pub const MORE: &str = "Приблизить";
pub const ALL: &str = "Показать всё";

pub fn waiting(release: usize) -> String {
    format!("ждут выпуска: {release}")
}

pub fn total(lasted: &str) -> String {
    format!("всего {lasted}")
}
