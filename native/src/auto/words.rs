//! Слова экрана «Автоматика».
use bdvr::kinds::{Answer, Kind};

pub const TITLE: &str = "Автоматика";
pub const SAID: &str = "когда звать вас и что решать самой";
pub const TAB_WHEN: &str = "Когда звать";
pub const TAB_FIX: &str = "Что чинит сама";
pub const TAB_TIME: &str = "По часам";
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

// «Что чинит сама».
pub const FIX_SAID: &str = "Программа идёт по шагам слева направо. Выключенная строка показывает, что будет вместо.";
pub const CHECK_FAILED: &str = "Проверка не прошла";
pub const AGENT_SILENT: &str = "Агент молчит";
pub const FIVE_HOURS: &str = "Кончились 5 часов";
pub const WEEK: &str = "Неделя дошла до черты";
pub const CLASH: &str = "Две задачи спорят о строке";
pub const REVIEWED: &str = "Ревью нашло замечания";
pub const RUN_FAILED: &str = "Упал полный прогон";
pub const TOO_BIG: &str = "Задача слишком большая";
pub const OUTAGE: &str = "Нет сети, сон, мало места";
pub const FIXES: &str = "Агент чинит по тексту ошибки, до";
pub const STRONGER: &str = "Модель сильнее";
pub const SILENCE: &str = "Отдаёт место другой задаче после";
pub const WAIT_RESET: &str = "Ждёт сброса и продолжает";
pub const WEEK_STOP: &str = "Не берёт новых задач с";
pub const WEEK_WAIT: &str = "Ждёт сброса недели";
pub const MERGES: &str = "Агент задачи сливает сам и проверяет ещё раз";
pub const REMERGES: &str = "Вливает свежее и повторяет полный прогон, до";
pub const ROUNDS: &str = "Делает из них задачи и чинит, до";
pub const NO_REVIEW: &str = "Ревью выключено в настройках";
pub const WHOLE: &str = "Заводит задачу с текстом ошибки, до";
pub const SPLITS: &str = "Делит по критериям перед началом";
pub const WHOLE_TASK: &str = "Берёт целиком";
pub const RIDES_OUT: &str = "Пережидает и продолжает с того же места";
pub const THEN_CALLS: &str = "потом зовёт вас";
pub const CALLS_AT_ONCE: &str = "сразу зовёт вас";
pub const BY_PROJECT: &str = "задано в проекте";

pub fn moved(base: &str) -> String {
    format!("В {base} пришло новое")
}

pub fn retries_then_calls(n: u32) -> String {
    format!("после {n} повторов зовёт вас")
}

/// Родительный после «до» и «после»: «1 раза», но «3 раз».
fn upto(n: u32, one: &str, many: &str) -> String {
    let word = if n % 10 == 1 && n % 100 != 11 { one } else { many };
    format!("{n} {word}")
}

pub fn times(n: u32) -> String {
    upto(n, "раза", "раз")
}

pub fn rounds(n: u32) -> String {
    upto(n, "круга", "кругов")
}

pub fn minutes(n: u32) -> String {
    upto(n, "минуты", "минут")
}

pub fn percent(n: u32) -> String {
    format!("{n}%")
}

pub fn fewer(title: &str) -> String {
    format!("{title}: меньше")
}

pub fn more(title: &str) -> String {
    format!("{title}: больше")
}

pub fn switch(title: &str) -> String {
    format!("{title}: чинить самой")
}

// «По часам».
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
