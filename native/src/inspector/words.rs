//! Слова инспектора.
use bdvr::kinds::Before;
use bdvr::kinds::Kind;
use bdvr::rate::Level;
use bdvr::view::{Mode, StepName};

pub const NAME: &str = "Инспектор";
pub const CRITERIA: &str = "Критерии";
pub const NO_CRITERIA: &str = "Критериев нет";
pub const AFTER: &str = "Начнётся после";
pub const BEFORE: &str = "Её ждут";
pub const HIDE: &str = "Скрыть инспектор";
pub const RESIZE: &str = "Ширина инспектора";
pub const MONEY: &str = "Рискованная";
pub const SENT: &str = "Ответ передан очереди";
pub const KEPT: &str = "Ответ записан и не потеряется: очередь прочтёт его, когда продолжится.";

pub const ASKS: &str = "Агент спрашивает";
pub const NEEDS_YOU: &str = "Нужно ваше решение";
pub const CONSENT: &str = "Нужно ваше согласие";
pub fn held(before: Before) -> &'static str {
    match before {
        Before::Check => "Остановка перед проверкой",
        Before::Accept => "Остановка перед приёмкой",
        Before::Merge => "Остановка перед слиянием",
    }
}
pub const FAILED: &str = "Не проходит проверку";
pub const DONE_ALREADY: &str = "Что\u{a0}уже\u{a0}сделано";
pub const OTHERS: &str = "Пока вы думаете, остальные задачи идут.";
pub const OTHERS_GO: &str = "Остальные задачи идут дальше.";
pub const DECIDE: &str = "Пусть решит сама";
pub const DECIDE_TEXT: &str = "Реши сама, как считаешь лучше, и запиши решение в комментарии задачи.";
pub const SEND: &str = "Передать";
pub const SENDING: &str = "Передаю…";
pub const OWN_WORDS: &str = "Или своими словами";
pub const REMARK: &str = "Вернуть с замечанием";
pub const AGAIN: &str = "Проверить ещё раз";
pub const AGREE: &str = "Согласиться";
pub const RETRY: &str = "Начать заново";
pub const UNMET: &str = "Убрать этот критерий";
pub const AUTO_OFF: &str = "Сразу отдаю модели сильнее — выключить";
pub const AUTO_ON: &str = "Впредь сразу отдавать модели сильнее";
pub const LAND: &str = "Влить";

/// Слово на кнопке, что отпускает остановку.
pub fn pass(before: Before) -> &'static str {
    match before {
        Before::Check => "Проверить",
        Before::Accept => "К приёмке",
        Before::Merge => LAND,
    }
}
pub const EPIC: &str = "Эпик";
pub const GROUP: &str = "Группа";

pub fn whole(epic: bool, title: &str) -> String {
    format!("{} «{title}»", if epic { EPIC } else { GROUP })
}

pub fn read_of(number: &str, title: &str) -> String {
    format!("{}, «{title}»", task(number))
}

pub fn stands_before(base: &str) -> String {
    format!("Остановка перед {base}")
}

pub fn land_into(base: &str) -> String {
    format!("Влить в {base}")
}

pub const PASSED: &str = "Проверки программы прошли.";
pub const RULE_LABEL: &str = "остановку выбрали вы";
pub const RULE_ASK: &str = "эпик вливаете вы";
pub const RULE_READS: &str = "рискованное читаете перед основной веткой";
pub const DROPPED_LABEL: &str = "Остановка снята с задачи. Вернуть: режим «С остановкой».";
pub const DROPPED_CALL: &str =
    "Теперь очередь принимает сама, и убранные тесты тоже. Вернуть: «Звать меня: на важном».";
pub const WHO_PROGRAM: &str = "программа";
pub const WHO_YOU: &str = "нужны вы";

pub fn land_ask(title: &str, base: &str) -> String {
    format!("Влить «{title}» в {base}?")
}

pub fn rule(name: &str) -> String {
    format!("Правило «{name}».")
}

/// `project` и `person` — из чьих настроек правило убрано.
pub fn dropped_land(project: bool, person: bool) -> String {
    let command = |of: &str| format!("bdvr config set git.land ask{of}");
    let back: Vec<String> =
        [project.then(|| command(" --project")), person.then(|| command(""))].into_iter().flatten().collect();
    format!("Правило «{RULE_ASK}» убрано из настроек. Вернуть: {}", back.join(", "))
}

/// Шаг пути эпика в списке под «Влить».
pub fn after(name: StepName, live: bool) -> &'static str {
    match name {
        StepName::Base if !live => "Влито",
        StepName::Run => "Полный прогон",
        name => crate::words::step(Some(name)),
    }
}

pub fn waits(secs: i64) -> String {
    format!("ждёт {}", minutes(secs))
}

pub fn minutes(secs: i64) -> String {
    match secs.max(0) / 60 {
        m if m < 60 => format!("{m}\u{a0}мин"),
        m => format!("{}\u{a0}ч {}\u{a0}мин", m / 60, m % 60),
    }
}

pub fn stronger(model: &str) -> String {
    format!("Отдать модели {model}")
}

pub fn stronger_about(tokens: Option<u64>) -> String {
    match tokens {
        Some(t) => format!("Начнёт с этого места, около {} млн токенов", millions(t)),
        None => "Начнёт с этого места".to_owned(),
    }
}

pub const PLAN_HEAD: &str = "План до кода";
pub const PLAN_TITLE: &str = "Делать так?";
pub const PLAN_ABOUT: &str = "Кода ещё нет.";
pub const PLAN_CHANGE: &str = "Что поменять в плане";
pub const PLAN_GO: &str = "Писать код";
pub const PLAN_NEVER: &str = "Больше не останавливать здесь";

pub const MINE: &str = "Код пишете вы";
pub const PREPARING: &str = "Готовлю ветку и копию проекта";
pub const READY: &str = "Ветка и копия проекта готовы";
pub const EDITOR: &str = "Открыть в редакторе";
pub const COPY_PATH: &str = "Скопировать путь";
pub const WATCH: &str = "Проверяю при каждом сохранении";
pub const SUBMIT: &str = "Сдать на проверку";
pub const GIVE: &str = "Дальше пусть пишет агент";
pub const FOOT: &str = "Тесты, приёмку и слияние сделает программа, как у задач агента.";

pub fn check(passed: Option<bool>) -> &'static str {
    match passed {
        None => "Проверка ещё не запускалась",
        Some(true) => "Проверка прошла",
        Some(false) => "Проверка не прошла",
    }
}

pub const OPEN_SESSION: &str = "Открыть сессию";
pub const MORE: &str = "Ещё";
pub const IN_TERMINAL_APP: &str = "Открыть в программе терминала";
pub const COPY_COMMAND: &str = "Скопировать команду";
pub const NOT_LED: &str = "Очередь никто не ведёт. Продолжить её:";
pub const COPY: &str = "Скопировать";
/// Где открыть терминал программой, неизвестно.
#[cfg(not(target_os = "macos"))]
pub const NO_TERMINAL: &str = "Терминал здесь открыть нечем: скопируйте команду.";

pub const MODE: &str = "Режим";
pub const MODES: [&str; 5] = ["По правилу", "Сама", "С остановкой", "По шагам", "Делаю сам"];

pub fn mode(mode: Mode) -> &'static str {
    MODES[match mode {
        Mode::Auto => 1,
        Mode::Stop => 2,
        Mode::Step => 3,
        Mode::Mine => 4,
    }]
}

pub const RULE_CHOSEN: &str = "Остановку перед слиянием выбрали вы";
pub const RULE_OWN: &str = "Этот режим выбрали вы";
pub const RULE_ALWAYS: &str = "По правилу «звать меня всегда»";
pub const RULE_RISKY: &str = "По правилу «рискованное читаете перед основной веткой»";
pub const RULE_AUTO: &str = "По правилу «сливать без остановки»";

/// «По правилу «сложные»»: названы все виды, чьи правила ведут задачу.
pub fn by_kinds(kinds: &[Kind], own: &[String]) -> String {
    let known = kinds.iter().map(|&k| crate::auto::words::kind(k).0.to_lowercase());
    let names: Vec<String> = known.chain(own.iter().cloned()).map(|name| format!("«{name}»")).collect();
    format!("По правилу {}", names.join(" и "))
}

pub const STOP_MARK: &str = "остановка";
pub const WITH_EPIC: &str = "Потом с эпиком";

pub fn step(name: StepName) -> &'static str {
    match name {
        StepName::Code => "Код",
        StepName::Check => "Проверка",
        StepName::Accept => "Приёмка",
        StepName::Merge => "Слияние",
        StepName::Review => "Ревью",
        StepName::Run => "Полный прогон",
        StepName::Base => "В develop",
        StepName::Release => "Выпуск",
        StepName::Live => "Уже у людей",
    }
}

pub fn step_of(step: u8, all: usize) -> String {
    format!("шаг {step} из {all}")
}

pub fn task(number: &str) -> String {
    format!("Задача {number}")
}

pub fn level(level: Level) -> &'static str {
    match level {
        Level::Simple => "простая",
        Level::Medium => "средняя",
        Level::Hard => "сложная",
    }
}

pub const MODEL: &str = "Модель";
pub const TOKENS: &str = "Токены";
pub const BY_SETTINGS: &str = "по настройкам";
pub const COPY_BRANCH: &str = "Скопировать имя ветки";
pub const FEED: &str = "Лента";

pub fn spent(spent: u64, cap: u64) -> String {
    format!("{} из {} млн", millions(spent), millions(cap))
}

fn millions(tokens: u64) -> String {
    let tenths = (tokens + 50_000) / 100_000;
    match tenths % 10 {
        0 => format!("{}", tenths / 10),
        t => format!("{},{t}", tenths / 10),
    }
}

pub fn files(count: usize) -> String {
    format!("файлов: {count}")
}
