//! Слова экрана «Сессия»; те же, что у окна в `window/ui/words.ts`.
pub const FULL: &str = "На весь экран";
pub const LIST: &str = "Вернуть список";
pub const POPIN: &str = "Вернуть к списку";
pub const CLOSE: &str = "Закрыть терминал";
pub const SCREEN: &str = "Терминал агента";
pub const COPY: &str = "Скопировать команду";
pub const COPIED: &str = "Скопировано";
pub const ASKS: &str = "Агент спрашивает и ждёт вас. Место он освободил, остальные задачи идут";
pub const ASKS_STOPPED: &str = "Агент спрашивает и ждёт вас";
pub const SENT: &str = "Ответ передан очереди";
pub const ANSWER: &str = "Цифра или свой ответ";
pub const WRITE: &str = "Напишите агенту";
pub const KEPT: &str = "Ответить можно здесь или в карточке задачи. Закроете терминал, вопрос останется";
pub const GOES: &str = "Закроете терминал, агент продолжит работать";
pub const NONE: &str = "Сессии у этой задачи нет";
pub const NO_PROJECT: &str = "Проект не выбран: терминалу неоткуда взяться";
pub const CHANGES: &str = "Изменения";

pub fn about(number: &str, model: Option<&str>, said: &str) -> String {
    let task = (!number.is_empty()).then(|| format!("Задача {number}"));
    [task.as_deref(), model, Some(said).filter(|s| !s.is_empty())].into_iter().flatten().collect::<Vec<_>>().join(", ")
}

pub fn ended(last: &str) -> String {
    format!("Терминал закрылся: {last}")
}

pub fn code(code: u32) -> String {
    format!("код {code}")
}

pub fn ready(number: &str) -> String {
    format!("Задача {number} готова, когда")
}
