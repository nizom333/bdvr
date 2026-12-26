//! Слова шапки и пути задачи.
use bdvr::view::{State, StepName};

use crate::state::Call;
use crate::words as say;

pub const TITLE: &str = "bdvr";
pub const QUEUE: &str = "Очередь";
pub const WHOLE: &str = "Вся очередь";
pub const NO_QUEUE: &str = "Очереди нет";
pub const READING: &str = "Читаю задачи…";

pub const BACK: &str = "Назад";
pub const FORWARD: &str = "Вперёд";
pub const PAUSE: &str = "Пауза";
pub const RESUME: &str = "Продолжить";
pub const FIND: &str = "Найти или выполнить";
pub const INSPECTOR: &str = "Инспектор";
pub const CALL_ME: &str = "Звать меня";
/// Положение и сколько остановок оно ставит чертами.
pub const CALLS: [(Call, &str, usize); 3] =
    [(Call::Trouble, "в беде", 0), (Call::Important, "на важном", 1), (Call::Always, "всегда", 3)];

pub const SCHEME: &str = "Схема";
pub const BOARD: &str = "Канбан";
pub const LIST: &str = "Список";

pub const NEXT: &str = "Дальше";
pub const STOP_BEFORE: &str = "остановка перед шагом";
pub const PLAN_READY: &str = "План готов. Код агент начнёт писать после вашего «да».";
pub const YOURS: &str = "Код пишете вы. Дальше всё сделает программа.";
pub const ASKED: &str = "Агент спросил и ждёт вас. Место он освободил, остальные идут.";
pub const LAND: &str = "Остановка: прочитайте опасные места и влейте.";
pub const LAND_SENT: &str = "Ответ передан, очередь сейчас его прочтёт.";

pub fn begins(at: i64) -> String {
    format!("начнётся в {}", say::clock(at))
}

pub fn done(done: usize, all: usize) -> String {
    format!("сделано {done} из {all}")
}

pub fn stopped(said: &str) -> String {
    format!("{said} · очередь не идёт")
}

pub fn limited(said: &str) -> String {
    format!("ждёт лимит, {said}")
}

pub fn limit_over() -> &'static str {
    "Лимит «5 часов» кончился."
}

pub fn limit_goes_on(at: i64) -> String {
    format!("Агенты продолжат сами в {}, проверки идут", say::clock(at))
}

pub fn limit_line(at: i64) -> String {
    format!("Пауза до {}: кончился лимит «5 часов». Потом агент продолжит сам.", say::clock(at))
}

pub fn task_step(number: &str, step: usize, of: usize) -> String {
    format!("Задача {number}, шаг {step} из {of}.")
}

pub fn whole_step(epic: bool, step: usize, of: usize) -> String {
    format!("{}, шаг {step} из {of}.", if epic { "Эпик" } else { "Группа" })
}

/// Слова очереди о задаче отдельным предложением.
pub fn sentence(words: &str) -> String {
    let mut rest = words.chars();
    rest.next().map(|first| format!("{}{}.", first.to_uppercase(), rest.as_str())).unwrap_or_default()
}

pub fn state(state: State) -> &'static str {
    match state {
        State::Done => "пройден",
        State::Now => "идёт",
        State::You => "ждёт вас",
        State::Ahead => "впереди",
    }
}

/// Название шага в пути; `live` — есть ветка выпусков, без неё слияние в основную ветку — конец.
pub fn step(name: StepName, live: bool) -> &'static str {
    match name {
        StepName::Base if !live => "Влито",
        name => say::step(Some(name)),
    }
}

/// Короткое: для узкого окна.
pub fn short(name: StepName, live: bool) -> &'static str {
    match name {
        StepName::Check => "Тесты",
        StepName::Accept => "Приём",
        StepName::Merge => "Влить",
        StepName::Base if live => "Готов",
        StepName::Live => "Люди",
        name => step(name, live),
    }
}

pub fn task_branch() -> &'static str {
    "Ветка задачи"
}

pub fn shared_branch(epic: bool) -> &'static str {
    if epic { "Ветка эпика" } else { "Общая ветка" }
}

pub fn release(next: Option<&str>) -> String {
    next.map_or_else(|| "release".to_owned(), |v| format!("release/{}", v.strip_suffix(".0").unwrap_or(v)))
}

/// Кнопка с тем, что не поместилось.
pub const MORE: &str = "Ещё";
