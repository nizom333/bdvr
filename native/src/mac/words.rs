//! Слова значка в строке меню и в Dock.
use bdvr::kinds::Before;
use bdvr::view::{Ask, AskKind};

pub const PAUSE: &str = "Поставить на паузу";
pub const RESUME: &str = "Продолжить";
pub const OPEN: &str = "Открыть окно";
pub const QUIT: &str = "Завершить bdvr";
pub const NO_QUEUE: &str = "нет очереди";
pub const CALM: &str = "bdvr: никто не ждёт";

pub const CLOSED: &str = "bdvr остался в строке меню";
pub const CLOSED_ABOUT: &str = "Окно закрыто, очередь от этого не останавливается. Когда понадобитесь, значок вверху \
                               экрана станет оранжевым: ответить можно прямо из его меню.";
pub const CLOSED_QUIT: &str =
    "⌘Q завершает программу, очередь при этом остаётся. Значок убирается в настройках, раздел «Окно».";
pub const CLEAR: &str = "Понятно";
pub const QUICK: &str = "Быстрая задача";

pub const MUTED: &str = "Уведомления bdvr выключены";
pub const MUTED_ABOUT: &str = "Очередь ждёт вашего ответа, а сказать об этом поверх других программ система не даёт. \
                              Пока так, зовёт сама очередь, но без кнопок ответа.";
pub const MUTED_MORE: &str = "Включаются они в «Системных настройках»: «Уведомления» → bdvr.";
pub const MUTED_OPEN: &str = "Открыть настройки";

pub const KEYLESS: &str = "⌃⌥Пробел занят";
pub const KEYLESS_ABOUT: &str = "Это сочетание уже держит другая программа или сама система: обычно им переключают \
                                раскладку. Быструю задачу по нему не открыть.";
pub const KEYLESS_MORE: &str = "Она есть в меню «Файл» и в меню значка в Dock. Освободится сочетание — bdvr возьмёт его \
                               при следующем запуске.";

/// Кто и чего ждёт — до самого вопроса.
pub fn asks(title: &str, ask: &Ask) -> String {
    let what = match ask.kind {
        AskKind::Question | AskKind::Dialog => "спрашивает",
        AskKind::Held => match ask.before.unwrap_or_default() {
            Before::Check => "остановилась перед проверкой",
            Before::Accept => "остановилась перед приёмкой",
            Before::Merge => "остановилась перед слиянием",
        },
        AskKind::Check => "не проходит проверку",
        AskKind::Consent => "ждёт вашего согласия",
        AskKind::Plan => "показывает план",
        AskKind::Other => "ждёт вас",
    };
    format!("«{title}» {what}")
}

pub fn lands(title: &str) -> String {
    format!("«{title}» ждёт «Влить»")
}

pub fn more(n: usize) -> String {
    format!("Ещё ждут вас: {n}")
}

pub fn waiting(n: usize) -> String {
    match n {
        0 => CALM.to_owned(),
        1 => "bdvr: один ждёт вас".to_owned(),
        n => format!("bdvr: ждут вас — {n}"),
    }
}

/// Ход проекта в его строке; цвет квадрата говорит то же, но один он не говорит ничего.
pub fn progress((done, all): (usize, usize), state: Option<&str>) -> String {
    let count = format!("{done} из {all}");
    state.map_or_else(|| count.clone(), |state| format!("{state} · {count}"))
}
pub const WAITS: &str = "ждёт вас";
pub const PAUSED: &str = "пауза";
pub const STANDS: &str = "стоит";

pub fn of(what: &str, project: &str) -> String {
    format!("{what}: {project}")
}

pub fn refused(why: &str) -> String {
    format!("Не вышло: {why}")
}

pub const LOGIN_BUNDLE: &str = "вход в Mac доступен только собранной программе bdvr.app";
pub const LOGIN_ALLOW: &str = "разрешите bdvr в «Системные настройки → Основные → Объекты входа»";
pub const CHANGED: &str = "на этот вопрос уже ответили или он сменился";
