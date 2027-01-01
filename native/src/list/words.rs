//! Слова «Списка».
use bdvr::view::{Mode, StepName};

pub const TASK: &str = "Задача";
pub const MODE: &str = "Режим";
pub const STEPS: [(StepName, &str); 4] = [
    (StepName::Code, "Код"),
    (StepName::Check, "Проверка"),
    (StepName::Accept, "Приёмка"),
    (StepName::Merge, "Слияние"),
];

/// Слово на плитке идущего шага, по колонкам.
pub const WORKS: [&str; 4] = ["пишет", "тесты", "сверка", "влить"];
pub const LAND: &str = "влить?";
/// Остановка перед проверкой или приёмкой: какая — видно по колонке.
pub const HELD: &str = "начать?";
pub const ASK: &str = "вопрос";
pub const STUCK: &str = "стоит";
pub const PLAN: &str = "план";
pub const PAUSE: &str = "пауза";

pub const WHOLE: &str = "Эпик целиком";
pub const ALL: &str = "Всё целиком";
pub const FULL_RUN: &str = "Полный прогон";
pub const NOW: &str = "идёт";
pub const YOU: &str = "ждёт вас";
pub const DONE: &str = "пройден";
pub const YOU_READ: &str = "прочитаете вы";
pub const YOU_RELEASE: &str = "выпускаете вы";

pub const ADD: &str = "Задача";
pub const SEARCH: &str = "Найти по номеру и названию";
pub const NOTHING: &str = "Ничего не нашлось";
pub const READING: &str = "Читаю задачи…";
pub const EMPTY: &str = "В очереди нет задач";
pub const NO_QUEUE: &str = "Очереди нет";

pub const COPY_SESSION: &str = "Скопировать команду сессии";
pub const COPY: &str = "Скопировать команду";
pub const RETRY: &str = "Вернуть";
pub const DEFER: &str = "Отложить";

pub fn mode(mode: Mode) -> &'static str {
    match mode {
        Mode::Auto => "Сама",
        Mode::Stop => "С остановкой",
        Mode::Step => "По шагам",
        Mode::Mine => "Делаю сам",
    }
}

pub fn until(time: &str) -> String {
    format!("до {time}")
}

pub fn merged(at: &str, took: &str) -> String {
    format!("влита в {at}, заняла {took}")
}

pub fn minutes(count: i64) -> String {
    match count {
        ..60 => format!("{count}\u{a0}мин"),
        _ => format!("{}\u{a0}ч {}\u{a0}мин", count / 60, count % 60),
    }
}

pub fn about(time: &str) -> String {
    format!("около {time}")
}

pub fn at(time: &str) -> String {
    format!("в {time}")
}

pub fn spoken(number: &str, title: &str, said: &str) -> String {
    format!("Задача {number}, {title}, {said}")
}
