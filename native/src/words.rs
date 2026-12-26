//! Слова, общие для частей окна; свои у каждой части — в её `words.rs`.
//! В готовом окне их место — `words/` ядра.
use bdvr::view::StepName;
use jiff::Timestamp;
use jiff::tz::TimeZone;

pub fn step(step: Option<StepName>) -> &'static str {
    match step {
        None => "Ждут",
        Some(StepName::Code) => "Код",
        Some(StepName::Check) => "Проверка",
        Some(StepName::Accept) => "Приёмка",
        Some(StepName::Merge) => "Слияние",
        Some(StepName::Review) => "Ревью",
        Some(StepName::Run) => "Прогон",
        Some(StepName::Base) => "Готов к выпуску",
        Some(StepName::Release) => "Выпуск",
        Some(StepName::Live) => "У покупателей",
    }
}

pub fn tasks(n: usize) -> String {
    let word = match (n % 100, n % 10) {
        (11..=14, _) => "задач",
        (_, 1) => "задача",
        (_, 2..=4) => "задачи",
        _ => "задач",
    };
    format!("{n} {word}")
}

pub fn clock(at: i64) -> String {
    Timestamp::from_second(at)
        .map(|t| t.to_zoned_datetime(TimeZone::system()).strftime("%H:%M").to_string())
        .unwrap_or_default()
}

pub fn lasted(secs: i64) -> String {
    match secs {
        ..60 => format!("{} с", secs.max(0)),
        60..3600 => format!("{} мин", secs / 60),
        _ => format!("{} ч {} мин", secs / 3600, secs % 3600 / 60),
    }
}

pub fn tokens(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1} млн", n as f64 / 1e6).replace('.', ",")
    } else {
        format!("{} тыс.", n / 1000)
    }
}
