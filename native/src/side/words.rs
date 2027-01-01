//! Слова панели слева.
pub const NEW_TASK: &str = "Новая задача";
pub const FOLD: &str = "Сжать панель";
pub const PROJECT: &str = "Проект";
pub const QUEUE: &str = "Очередь";
pub const NOW: &str = "Сейчас";
pub const WHOLE_QUEUE: &str = "Вся очередь";
pub const READING: &str = "Читаю задачи…";
pub const NO_QUEUE: &str = "Очереди нет";
pub const IDLE: &str = "Никто не работает";
pub const LAND: &str = "ждёт «Влить»";
/// Кнопка терминала в строке «Сейчас».
pub const SESSION: &str = "Открыть сессию";
pub const NEXT: &str = "Дальше";
pub const CHAIN: &str = "сама";
pub const CHAIN_NAME: &str = "Начинать следующее без вас";
pub const SOON: &str = "следом";
pub const LIMIT: &str = "Лимит подписки";
pub const FIVE_HOURS: &str = "5 часов";
pub const WEEK: &str = "Неделя";

pub fn of(done: usize, total: usize) -> String {
    format!("{done} из {total}")
}

pub fn minutes(n: i64) -> String {
    match n {
        ..60 => format!("{n}\u{a0}мин"),
        _ => format!("{}\u{a0}ч {}\u{a0}мин", n / 60, n % 60),
    }
}

pub fn left(n: i64) -> String {
    format!("ещё {}", minutes(n))
}

pub fn at(clock: &str) -> String {
    format!("в {clock}")
}

pub fn tasks_left(n: usize) -> String {
    format!("{n}\u{a0}зад.")
}

pub fn resets(clock: &str) -> String {
    format!("5 часов обновятся в {clock}")
}

pub fn spent(clock: &str) -> String {
    format!("Кончился, обновится в {clock}")
}
pub const TASKS: &str = "Задачи";
pub const AUTO: &str = "Автоматика";
pub const SET_UP: &str = "Настроить";
pub const DIGEST: &str = "Итоги";
pub const CLEAN: &str = "Уборка";
pub const SETTINGS: &str = "Настройки";
