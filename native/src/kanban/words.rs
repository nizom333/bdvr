//! Слова доски «Канбан».
use bdvr::view::Version;
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::words as say;

pub const TASK_BRANCH: &str = "Ветка задачи";
pub const OWN_COPY: &str = "своя копия проекта у каждой задачи";
pub const NOTHING: &str = "Пусто";
pub const ADD: &str = "Задача";
pub const NEW_TASK: &str = "Новая задача";
pub const NEW_TITLE: &str = "Что сделать? Enter — записать";
pub const READING: &str = "Читаю задачи…";
pub const NO_QUEUE: &str = "Очереди нет";
pub const EMPTY: &str = "В очереди нет задач";
pub const WHOLE: &str = "Вся очередь";
pub const EPIC_BRANCH: &str = "Ветка эпика";
pub const SHARED_BRANCH: &str = "Общая ветка";
pub const REVIEW: &str = "Ревью";
pub const RUN: &str = "Полный прогон";
pub const WAITS_RELEASE: &str = "готовое ждёт выпуска";
pub const YOU_RELEASE: &str = "выпускаете вы";
pub const WITH_CUSTOMERS: &str = "у покупателей";
pub const COPY_SESSION: &str = "Скопировать команду сессии";
pub const COPY: &str = "Скопировать команду";
pub const RETRY: &str = "Вернуть";
pub const DEFER: &str = "Отложить";

pub fn next_step(epic: bool) -> &'static str {
    if epic { "Дальше эпик целиком" } else { "Дальше всё вместе" }
}

pub fn outrun(task: &str, blocker: &str) -> String {
    format!("Задача {task} ждёт задачу {blocker}: раньше неё не поставить")
}

pub fn of(done: usize, all: usize) -> String {
    format!("{done} из {all}")
}

pub fn since(time: &str) -> String {
    format!("с {time}")
}

pub fn left(secs: i64, rough: bool) -> String {
    format!("ещё {}{}", if rough { "≈" } else { "" }, say::lasted(secs))
}

/// Сегодняшнее — временем, остальное — числом.
pub fn day(at: Timestamp, now: Timestamp) -> String {
    const MONTHS: [&str; 12] = [
        "января",
        "февраля",
        "марта",
        "апреля",
        "мая",
        "июня",
        "июля",
        "августа",
        "сентября",
        "октября",
        "ноября",
        "декабря",
    ];
    let zone = TimeZone::system();
    let (at_local, today) = (at.to_zoned_datetime(zone.clone()), now.to_zoned_datetime(zone).date());
    if at_local.date() == today {
        return since(&say::clock(at.as_second()));
    }
    since(&format!("{} {}", at_local.day(), MONTHS[at_local.month() as usize - 1]))
}

pub fn release(version: Option<&Version>) -> String {
    let next = version.and_then(|v| v.next.as_deref());
    next.map_or_else(|| "release".to_owned(), |v| format!("release/{}", v.strip_suffix(".0").unwrap_or(v)))
}

pub fn live(version: Option<&Version>) -> String {
    version.map_or_else(|| WITH_CUSTOMERS.to_owned(), |v| format!("{WITH_CUSTOMERS} {}", v.current))
}

pub fn spoken(number: &str, title: &str, said: &str) -> String {
    [format!("Задача {number}"), title.to_owned(), said.to_owned()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}
