//! Слова вкладки «По часам».
use super::DAYS;

pub const BRUSHES: [&str; 2] = ["Очередь работает", "Я на месте"];
pub const BRUSH: &str = "Что рисовать";
pub const PAINT: &str = "Проведите по часам, чтобы закрасить или стереть";
pub const WEEK_GRID: &str = "Часы недели";
pub const LAST_HOUR: &str = "Хоть один час очереди должен остаться: пустую неделю настройка не запоминает.";
pub const SCHEDULE: &str = "Что делает по расписанию";
pub const DIGEST_TIME: &str = "Присылать итоги утром: время";
pub const BAD_TIME: &str = "Время пишут как 08:30.";
pub const START: &str = "Начинать самой";
pub const START_SAID: &str = "Если есть готовые задачи";
pub const START_NEVER: &str = "Отметьте часы очереди: круглые сутки сама не начнёт";
pub const DIGEST: &str = "Присылать итоги утром";
pub const DIGEST_SAID: &str = "Уведомлением";
pub const TIDY_UP: &str = "Убирать мусор после эпика";
pub const TIDY_UP_SAID: &str = "Влитые копии и ветки";
pub const SEARCH: &str = "Искать плохие места";
pub const ARCH: &str = "Напоминать об архитектуре";
pub const HOLD: &str = "Копить вопросы до утра";
pub const HOLD_SAID: &str = "Ночью сначала пойдут задачи без остановок";
pub const HOLD_IDLE: &str = "Отметьте часы «Я на месте»: без них не действует";
pub const AWAKE: &str = "Не давать Mac уснуть";
pub const AWAKE_SAID: &str = "Пока очередь работает";
pub const PLUGGED: &str = "Без розетки новых не начинать";
pub const PLUGGED_SAID: &str = "Начатое доведёт";

pub fn hour_name(day: usize, hour: usize, works: bool, present: bool) -> String {
    let works = if works { "очередь работает" } else { "очередь стоит" };
    let present = if present { ", вы на месте" } else { "" };
    format!("{}, {hour}:00: {works}{present}", DAYS[day % 7])
}

pub fn weekday(day: usize) -> &'static str {
    DAYS[day % 7]
}

/// `alone` — `None`, пока часы человека не отмечены.
pub fn hours_said(works: usize, alone: Option<usize>) -> String {
    let hours = plural(works, ["час", "часа", "часов"]);
    let said = format!("Очередь работает {works} {hours} в неделю");
    match alone {
        Some(alone) => format!("{said}, из них {alone} без вас."),
        None => format!("{said}. Когда вы на месте, не отмечено."),
    }
}

fn plural(n: usize, [one, few, many]: [&'static str; 3]) -> &'static str {
    match (n % 100, n % 10) {
        (11..=14, _) => many,
        (_, 1) => one,
        (_, 2..=4) => few,
        _ => many,
    }
}

pub fn painted(brush: usize, on: bool) -> String {
    let what = if on { "отмечены часы" } else { "стёрты часы" };
    format!("{}: {what}", BRUSHES[brush % 2])
}

pub fn every(n: u32, and: &str) -> String {
    match n {
        0 => "Сама не будет".into(),
        1 => format!("После каждого эпика, {and}"),
        n => {
            let epics = plural(n as usize, ["эпик", "эпика", "эпиков"]);
            format!("Раз в {n} {epics}, {and}")
        }
    }
}

pub fn flipped(title: &str, on: bool) -> String {
    format!("{title}: {}", if on { "да" } else { "нет" })
}
