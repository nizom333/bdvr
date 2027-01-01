//! Слова шкалы времени. Те же, что в `window/ui/words.ts`; пометки прогноза и прошлого короче, чтобы
//! входить в строку рядом с двумя кнопками.
use bdvr::forecast::Stop;
use bdvr::spans::Stage;

use super::model::Kind;

pub const YOU: &str = "Вы";
pub const NOW: &str = "сейчас";
pub const AHEAD: &str = "дальше прогноз";
pub const PLAY: &str = "Пустить время";
pub const HALT: &str = "Остановить время";
pub const BACK: &str = "Вернуться к сейчас";
pub const FORECAST: &str = "Прогноз. Esc вернёт настоящее.";
pub const BEFORE: &str = "Прошлое. Esc вернёт настоящее.";
pub const FREE: &str = "Вы не нужны";
pub const FINISHED: &str = "Всё готово";
pub const PAUSED: &str = "Очередь на паузе, поэтому срока нет.";
pub const NO_DATE: &str = "Срока назвать нельзя.";
pub const STOPPED: &str = "Очередь не идёт, прогноза нет.";
pub const WHOLE: &str = "Эпик";
pub const FORESEEN: &str = "прогноз";
pub const ROUGH: &str = "срок примерный";

pub const SAY_CODE: &str = "пишет код";
pub const SAY_CHECK: &str = "идут проверки";
pub const SAY_YOURS: &str = "ждёт вас";
pub const SAY_READY: &str = "ждёт свободного места";
pub const SAY_DONE: &str = "сделана";

pub fn place(n: usize) -> String {
    format!("Место {n}")
}

pub(crate) fn times(n: usize) -> String {
    let word = match (n % 100, n % 10) {
        (11..=14, _) => "раз",
        (_, 2..=4) => "раза",
        _ => "раз",
    };
    format!("{n} {word}")
}

/// Заголовок шкалы: нужен ли человек и сколько раз ещё понадобится; `first` — когда впервые.
pub fn head(asks: bool, later: usize, first: Option<String>, forecast: bool, finished: bool) -> String {
    match (asks, later, first) {
        (true, _, _) if !forecast => "Вы нужны сейчас".into(),
        (true, 0, _) => "Вы нужны сейчас, больше не позовёт".into(),
        (true, n, _) => format!("Вы нужны сейчас и ещё {}", times(n)),
        (false, n, Some(first)) => format!("Вы понадобитесь {}, первый около {first}", times(n)),
        _ if finished => FINISHED.into(),
        _ => FREE.into(),
    }
}

pub fn into(branch: &str, time: &str) -> String {
    format!("В {branch} около {time}.")
}

/// Под прогнозом не начатого: вопросы агента в него не входят.
pub fn unless(branch: &str, time: &str) -> String {
    format!("В {branch} около {time}, если агент ни о чём не спросит.")
}

/// «прогноз на 15:00» или «было в 13:30» на черте пущенного времени.
pub fn seen(time: &str, ahead: bool) -> String {
    if ahead { format!("прогноз на {time}") } else { format!("было в {time}") }
}

pub fn what(kind: Kind) -> &'static str {
    match kind {
        Kind::Agent => "код",
        Kind::Program => "проверки и слияние",
        Kind::Limit => "пауза, кончился лимит",
        Kind::Sleep => "компьютер спал",
        Kind::You => "ждали вас",
        Kind::Mine => "делаете вы",
    }
}

pub fn stop(stop: Stop) -> &'static str {
    match stop {
        Stop::Answer => "ждёт ответа",
        Stop::Start => "спросит перед началом",
        Stop::Plan => "согласиться с планом",
        Stop::Criteria => "нужны критерии готовности",
        Stop::Own => "делаете вы",
        Stop::Check => "посмотреть до проверки",
        Stop::Accept => "посмотреть до приёмки",
        Stop::Read => "прочитать до слияния",
        Stop::Land => "влить готовое",
    }
}

pub fn stage(stage: Stage) -> &'static str {
    match stage {
        Stage::Review => "ревью",
        Stage::Run => "полный прогон",
        Stage::Merge => "слияние",
    }
}

pub fn until(number: &str, time: &str) -> String {
    format!("{number}, пауза до {time}")
}
