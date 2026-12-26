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
