//! Слова экрана «Начать»; те же, что в `window/ui/words.ts`.
use crate::timeline::times;
use crate::words as say;

pub const ROW: &str = "Начать";
pub const NEXT: &str = "Следом";
pub const NIGHT: &str = "Ночью";
pub const TOMORROW: &str = "Завтра";
pub const OWN: &str = "Начать в своё время";
pub const OWN_HINT: &str = "23:30";
pub const OWN_BAD: &str = "Время пишется так: 23:30";
pub const PARALLEL: [&str; 3] = ["По одной", "По две", "По три"];
pub const START: &str = "Начать";
pub const PUT: &str = "Поставить следующим";
pub const CANCEL: &str = "Отменить запуск";
pub const CALL_ME: &str = "Звать меня";
/// Название карточки и сколько черт после него.
pub const CARDS: [(&str, usize); 3] = [("Только в беде", 0), ("На важном", 1), ("На каждом шаге", 3)];
pub const NEVER: &str = "не позовёт";
pub const ALONE: &str = "Ночью решать самой";
pub const STOPS_BACK: &str = "Вернуть остановки";
pub const ALONE_KEEPS: &str =
    "Деньги, вход, базу данных, проверки и выбранный задаче режим кнопка не трогает. Только этот запуск.";
pub const NIGHT_PUT: &str = "Поставить на ночь";
pub const MORNING_PUT: &str = "Поставить на утро";
pub const SHOW: &str = "Показать";
pub const TAKE: &str = "Взять предложенные";
pub const KEEP: &str = "Записать эти";
pub const SKIPS: &str = "нет критериев, пропустит";
pub const SKIPPED: &str = "Очередь её пропустит: непонятно, когда она готова";
pub const IDLE_BARE: &str = "Очередь сейчас никто не ведёт: начнёт при следующем запуске.";
pub const READING: &str = "Читаю задачи…";
pub const NOTHING: &str = "Этого эпика или группы в задачах больше нет.";

pub fn start_at(time: &str) -> String {
    format!("Начать в {time}")
}

pub fn idle(command: &str) -> String {
    format!("Очередь сейчас никто не ведёт: начнёт при следующем запуске — {command}")
}

pub fn calls(n: usize) -> String {
    format!("позовёт {}", times(n))
}

/// «Одна остановка придётся на ночь, задача подождёт до 08:00».
pub fn waits(stops: usize, until: &str) -> String {
    let (count, said, tasks) = match (stops % 100, stops % 10) {
        _ if stops == 1 => ("Одна".to_owned(), "остановка придётся", "задача подождёт"),
        (11..=14, _) => (stops.to_string(), "остановок придутся", "задачи подождут"),
        (_, 1) => (stops.to_string(), "остановка придётся", "задача подождёт"),
        (_, 2..=4) => (stops.to_string(), "остановки придутся", "задачи подождут"),
        _ => (stops.to_string(), "остановок придутся", "задачи подождут"),
    };
    format!("{count} {said} на ночь, {tasks} до {until}")
}

pub fn alone(left: usize, until: &str) -> String {
    match left {
        0 => "Ночью решит сама".into(),
        n => format!("Ночью решит сама. Остановок на ночь осталось: {n}, первая подождёт до {until}"),
    }
}

pub fn into(base: &str) -> String {
    format!("в {base}")
}

pub fn no_criteria(title: &str) -> String {
    format!("У «{title}» нет критериев.")
}

pub fn skipped(others: usize) -> String {
    match others {
        0 => SKIPPED.into(),
        n => format!("{SKIPPED}. И ещё у {n}."),
    }
}

pub fn after(numbers: &[String]) -> String {
    format!("после {}", numbers.join(" и "))
}

pub fn fresh(tasks: usize, epic: bool) -> String {
    format!("{}, ещё не {}", say::tasks(tasks), if epic { "начат" } else { "начата" })
}
