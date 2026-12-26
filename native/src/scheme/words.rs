//! Слова «Схемы»: этажи, кнопки камеры и подсказки. Те же, что у старого окна (`window/ui/words.ts`).
use bdvr::list::Mark;
use bdvr::view::Row;

pub const TASK: &str = "Ветка задачи";
pub const EPIC: &str = "Ветка эпика";
pub const SHARED: &str = "Общая ветка";
pub const RELEASE: &str = "Выпуск";
pub const OWN: &str = "своя у каждой";
pub const TOGETHER: &str = "готовые задачи вместе";
pub const GATHERS: &str = "готовое собирается здесь";
pub const READY: &str = "готовое ждёт выпуска";
pub const YOURS: &str = "выпускаете вы";
pub const USERS: &str = "это видят покупатели";
pub const DONE: &str = "Сделана";
pub const NONE: &str = "задач нет";

pub const LEFT: &str = "Повернуть влево";
pub const RIGHT: &str = "Повернуть вправо";
pub const HINT: &str = "Кубик это задача, этаж это ветка.";
pub const LOWER: &str = "Чем ниже, тем ближе к покупателям";
/// Что значат цвета: синий, чёрный, оранжевый.
pub const LEGEND: [&str; 3] = ["агент", "программа", "нужны вы"];

fn form(n: usize, [one, few, many]: [&str; 3]) -> String {
    let word = match (n % 100, n % 10) {
        (11..=14, _) => many,
        (_, 1) => one,
        (_, 2..=4) => few,
        _ => many,
    };
    format!("{n}\u{a0}{word}")
}

pub fn epics(n: usize) -> String {
    form(n, ["эпик", "эпика", "эпиков"])
}

pub fn bugs(n: usize) -> String {
    form(n, ["баг", "бага", "багов"])
}

pub fn epic(title: &str) -> String {
    format!("Эпик «{title}»")
}

pub fn waiting(what: &str) -> String {
    format!("ждут выпуска: {what}")
}

pub fn shipped(version: &str) -> String {
    format!("v{version}, это видят покупатели")
}

pub fn more(number: &str) -> String {
    format!("и ещё ждут: {number}")
}

pub fn at_step(step: &str) -> String {
    format!("Шаг: {step}")
}

/// Кто занят задачей.
pub fn doing(row: &Row) -> String {
    let who = match row.mark {
        Mark::Yours => "Вы",
        Mark::Own => "Вы",
        Mark::Works if row.program => "Программа",
        Mark::Works => "Агент",
        _ => return row.words.clone(),
    };
    format!("{who}: {}", row.words)
}

pub fn spent(lasted: &str) -> String {
    format!("идёт {lasted}")
}

pub fn left(lasted: &str) -> String {
    format!("ещё {lasted}")
}
