//! Слова экрана «Автоматика».
use bdvr::kinds::{Answer, Kind};

pub const TITLE: &str = "Автоматика";
pub const SAID: &str = "когда звать вас и что решать самой";
pub const TAB_WHEN: &str = "Когда звать";
pub const TAB_LOG: &str = "Решила сама";
pub const READING_LOG: &str = "Читаю записи очереди…";
pub const LAST_NIGHT: &str = "Прошлой ночью решила без вас";
pub const EMPTY: &str = "С прошлого вечера решать без вас было нечего. Здесь появится, что очередь сделала сама: \
    влила, повторила проверку, отдала вопрос агенту, с причиной и возвратом.";
pub const QUEUE: &str = "Очередь";
pub const DONE: &str = "сделано";
pub const ANSWER: &str = "Изменить ответ";
pub const FLAKY: &str = "Завести задачу";
pub const REPLY: &str = "Ответ агенту";
pub const SEND: &str = "Отправить";
pub const LEAVE: &str = "Оставить";
pub const CAN_LET_GO: &str = "Эти задачи можно отпустить";
pub const CALL_EARLIER: &str = "Звать раньше по таким задачам";
pub const LET_GO: &str = "Пусть решает сама";
pub const SHOW_PLAN: &str = "Показывать план";
pub const HOLD_MERGE: &str = "Ждать перед слиянием";
pub const AS_IS: &str = "Оставить как есть";

pub fn revert(base: &str) -> String {
    format!("Убрать из {base}")
}

pub fn ask_revert(what: &str, base: &str) -> String {
    format!(
        "Убрать «{what}» из {base}? В {base} уйдёт коммит отмены, задача откроется снова. \
        Если ветка отправляется на сервер, коммит уйдёт и туда."
    )
}

pub fn undo_advice(kind: &str, said: &str) -> String {
    format!("{kind}: {}", said.to_lowercase())
}

pub const READING: &str = "Читаю правила проекта…";
pub const NOTHING: &str = "Проект не выбран.";

pub const CALL: &str = "Звать меня";
/// Уровни, как в макете: название и сколько полосок.
pub const LEVELS: [(&str, usize); 3] = [("только в беде", 0), ("на важном", 1), ("на каждом шаге", 3)];

pub const KIND: &str = "Вид задачи";
pub const STEPS: [&str; 4] = ["Код", "Проверка", "Приёмка", "Слияние"];
pub const ASKS: &str = "Если агент спросит";
const PLACES: [&str; 4] = ["перед кодом", "перед проверкой", "перед приёмкой", "перед слиянием"];

/// Что сделает нажатие на клетку.
pub fn cell(on: bool, step: usize, kind: &str) -> String {
    let what = if on { "Не останавливать" } else { "Остановить" };
    format!("{what} {}: {kind}", PLACES[step])
}

/// Название и подпись вида.
pub fn kind(kind: Kind) -> (&'static str, &'static str) {
    match kind {
        Kind::Simple => ("Простые", "до 3 критериев, один файл"),
        Kind::Medium => ("Средние", "обычная работа"),
        Kind::Hard => ("Сложные", "много файлов"),
        Kind::Bug => ("Баги", "чинится по одной ошибке"),
        Kind::Money => ("Деньги и вход", "ошибка стоит дорого"),
        Kind::Database => ("База данных", "назад не откатить"),
        Kind::Checks => ("Тронуты проверки", "поломку не видно"),
    }
}

pub fn answer(answer: Option<Answer>) -> String {
    match answer.unwrap_or(Answer::Wait) {
        Answer::Wait => "ждёт ответа".into(),
        Answer::After(0) => "решает сама".into(),
        Answer::After(n) => format!("сама через {}", bdvr::words::minutes(n)),
    }
}

pub fn answer_name(kind: &str, said: &str) -> String {
    format!("Если агент спросит, {kind}: {said}")
}

pub fn undo_stop(kind: &str, on: bool, step: usize) -> String {
    let what = if on { "остановка" } else { "без остановки" };
    format!("{kind}: {what} {}", PLACES[step])
}

pub fn undo_answer(kind: &str, said: &str) -> String {
    format!("{kind}: на вопросы {said}")
}

pub fn undo_level(level: &str) -> String {
    format!("Звать меня: {level}")
}

pub const EPIC: &str = "Эпик целиком";
pub const REVIEW: &str = "Ревью";
pub const FINAL: &str = "Прогон";
pub const RELEASE: &str = "Выпуск";

pub fn land_name(on: bool, base: &str) -> String {
    let what = if on { "Не останавливать" } else { "Остановить" };
    format!("{what} перед {base}: {EPIC}")
}

pub fn release_stop(live: &str) -> String {
    format!("Перед {live} остановка всегда: выпуск начинает только человек")
}

pub fn epic_said(hold: bool, base: &str, release: bool) -> String {
    match (hold, release) {
        (true, true) => format!("ждёт вас перед {base} и перед выпуском"),
        (true, false) => format!("ждёт вас перед {base}"),
        (false, true) => "ждёт вас перед выпуском".into(),
        (false, false) => "сама до конца".into(),
    }
}

pub fn undo_land(hold: bool, base: &str) -> String {
    let what = if hold { "остановка" } else { "без остановки" };
    format!("{EPIC}: {what} перед {base}")
}

pub const LAND_EVERYWHERE: &str = "Это ваша настройка git.land: она действует во всех ваших проектах.";
pub const LAND_PR: &str = "Здесь готовое принимают через pull request (git.land = pr): переключатель это не меняет.";

pub fn land_kept(base: &str) -> String {
    format!("проект велит ждать вас перед {base} (git.land в его настройках)")
}

pub const OWN: &str = "Свой вид задач";
pub const HINT: &str = "Нажмите на путь, чтобы поставить или снять остановку. \
    Если задача подходит под несколько строк, остановится на каждой.";
pub const LEGEND: &str = "Остановка перед кодом: сначала покажет план";

pub const NAME: &str = "Название вида";
pub const BY_LABEL: &str = "метка";
pub const BY_PATH: &str = "папка или файл";
pub const SIGN: &str = "Метка или путь от корня проекта";
pub const CREATE: &str = "Завести";
pub const SAVE: &str = "Сохранить";
pub const REMOVE: &str = "Убрать";
pub const CANCEL: &str = "Отмена";
pub const NO_NAME: &str = "Назовите вид.";
pub const TAKEN: &str = "Такой вид уже есть.";
pub const NO_LABEL: &str = "Напишите метку.";
pub const BAD_PATH: &str = "Напишите путь от корня проекта, без «..» и без «/» в начале.";
pub const THEIRS: &str = "задано файлом проекта";

pub fn own_sub(label: bool, value: &str) -> String {
    if label { format!("метка {value}") } else { format!("путь {value}") }
}

pub fn edit(name: &str) -> String {
    format!("Изменить вид «{name}»")
}

pub fn undo_own(name: &str) -> String {
    format!("Свой вид «{name}»")
}

pub const WHATIF: &str = "Если бы так было последние 7 ночей";
pub const CHART: &str = "Сколько раз позвала бы каждую ночь";
pub const CLEAN: &str = "Все задачи, которые вы потом правили, она бы показала.";
pub const NO_PAST: &str = "Очередь здесь ещё не ходила: считать не по чему.";
const DAYS: [&str; 7] = ["пн", "вт", "ср", "чт", "пт", "сб", "вс"];

/// `weekday` — с нуля от понедельника.
pub fn night(weekday: usize, day: i8) -> String {
    format!("{} {day}", DAYS[weekday % 7])
}
