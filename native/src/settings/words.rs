//! Слова окна настроек, общие для всех разделов.
use super::When;

pub const WINDOW: &str = "Настройки";
pub const FIND: &str = "Найти";
pub const FIND_NAME: &str = "Найти настройку";
pub const FIND_CLEAR: &str = "Очистить поиск";
pub const EVERYWHERE: &str = "Все проекты";
pub const DEFAULT: &str = "Умолчание";
pub const FOUND_ABOUT: &str = "Правьте прямо здесь.";
pub const NOT_FOUND: &str = "Такой настройки нет. Попробуйте другое слово или ключ, например queue.parallel.";
pub const CHANGED: &str = "изменено";
pub const FOR_ALL: &str = "для всех";
pub const IDLE: &str = "не действует";
pub const NOT_SET: &str = "не задано";
pub const NEVER: &str = "не бывает";
pub const PERSONAL: &str = "Задаётся только для всех проектов: чужой репозиторий это не поменяет.";
pub const STRONGER: &str = "Проект может это только усилить.";
pub const KEEP: &str = "Оставить как было";
pub const WEAKEN: &str = "Ослабить";
pub const OWN: &str = "Своё имя…";
pub const OWN_HINT: &str = "claude-…";
pub const COPY: &str = "Скопировать команду";
/// Подпись кнопки в системном окне выбора папки: папки с точкой оно прячет.
pub const SERVICE_KEY: &str = "это служебная клавиша: стрелки, Enter и Tab не переназначить";
pub const CHOOSE: &str = "Папка аккаунта (скрытые — ⇧⌘.)";

/// «каждые 3 эпика».
pub fn every(n: u32) -> String {
    match (n, n % 10, n % 100) {
        (0, ..) => "никогда".into(),
        (1, ..) => "каждый эпик".into(),
        (_, 1, t) if t != 11 => format!("каждый {n} эпик"),
        (_, 2..=4, t) if !(12..=14).contains(&t) => format!("каждые {n} эпика"),
        _ => format!("каждые {n} эпиков"),
    }
}

/// «Только shop».
pub fn only(project: &str) -> String {
    format!("Только {project}")
}

/// То же пометкой у строки.
pub fn only_mark(project: &str) -> String {
    format!("только {project}")
}

pub fn found(n: usize) -> String {
    format!("Найдено: {n}")
}

pub fn back_to(value: &str) -> String {
    format!("Вернуть: {value}")
}

pub fn less(title: &str) -> String {
    format!("Меньше: {title}")
}

pub fn more(title: &str) -> String {
    format!("Больше: {title}")
}

pub fn remove(word: &str) -> String {
    format!("Убрать {word}")
}

pub fn remove_account(name: &str) -> String {
    format!("Убрать аккаунт {name} из списка")
}

pub fn add_to(title: &str) -> String {
    format!("{title}: добавить")
}

pub fn weakens(project: Option<&str>) -> String {
    match project {
        Some(name) => format!("Это ослабит проверки в {name}."),
        None => "Это ослабит проверки во всех проектах.".into(),
    }
}

/// У проекта записано своё: значение для всех в нём не видно.
pub fn own_there(project: &str, value: &str) -> String {
    format!("В {project} действует своё: {value}.")
}

/// То же под самой строкой.
pub fn own_here(project: &str, value: &str) -> String {
    format!("В {project} действует {value}")
}

pub fn skipped(what: &str) -> String {
    format!("В файле настроек не понято и пропущено: {what}")
}

pub fn when(when: When) -> &'static str {
    match when {
        When::Now => "Действует сразу.",
        When::Run => "Со следующего запуска очереди.",
        // Кнопки «Применить» у очереди нет: новое она берёт по `bdvr resume`.
        When::Resume => "Идущая очередь возьмёт, когда вы остановите её и продолжите.",
        When::Clean => "При следующей уборке.",
    }
}

// «Проект».
pub const CHECKING: &str = "Проверяю проект…";
pub const FIXING: &str = "Сессия работает: это несколько минут. Окно можно закрыть, она не остановится.";
pub const RUN: &str = "Запустить";
pub const REPLACE: &str = "Заменить";
pub const DONT: &str = "Не надо";
pub const ASK_REPLACE: &str = "Скиллы, отличающиеся от вшитых в программу, будут заменены. Ваши правки в них пропадут; закоммиченное остаётся в git.";
pub const SKILLS: &str = "Скиллы очереди";
pub const LOADED: &str = "Попадает в каждую сессию";

pub fn readiness(ready: bool, bad: usize) -> String {
    match (ready, bad) {
        (_, 0) => "Всё готово, можно начинать".into(),
        (true, n) => format!("Можно начинать, но лучше исправить: {n}"),
        (false, n) => format!("Начинать рано. Исправить: {n}"),
    }
}

pub fn fix_all(budget: f64) -> String {
    format!("Исправить всё одной сессией, до ${budget}")
}

pub fn ask_session(only: Option<&str>, budget: f64) -> String {
    let what = only.map_or_else(|| "все находки, что ей по силам".to_owned(), |what| format!("«{what}»"));
    format!("Запустить одну сессию Claude Code, она исправит {what}. Цена — до ${budget}. Правки она не коммитит.")
}

pub fn fixed(said: &str) -> String {
    let said: String = said.chars().take(600).collect();
    format!("Сессия закончила. Правки не закоммичены, посмотрите их. {said}")
}

pub fn cure(cure: bdvr_desk::project::Cure) -> &'static str {
    use bdvr_desk::project::Cure;
    match cure {
        Cure::Place => "Поставить",
        Cure::Replace => REPLACE,
        Cure::Drafts => "Перенести",
        Cure::Prime => "Положить справку",
        Cure::Session => "Поручить сессии",
        Cure::Copy => "Скопировать",
    }
}

pub fn stands(stands: bdvr_desk::project::Stands) -> &'static str {
    use bdvr_desk::project::Stands;
    match stands {
        Stands::Yes => "стоит",
        Stands::Differs => "отличается",
        Stands::No => "нет",
    }
}

pub fn purpose(skill: &str) -> &'static str {
    match skill {
        "bdvr" => "вопросы об очереди",
        "bdvr-spec" => "обсудить спеку",
        "bdvr-tickets" => "поделить на задачи",
        "bdvr-checks" => "проверки до кода",
        "bdvr-implement" => "сделать задачу",
        _ => "",
    }
}

pub fn tasks_there(own: bool) -> String {
    if own { "Задачи в bdvr" } else { "Задачи в .beads" }.into()
}

pub fn committed(file: &str) -> String {
    format!("{file} в общей ветке")
}

pub fn branch_there(base: &str) -> String {
    format!("Ветка {base}")
}

pub fn programs_there(own: bool) -> String {
    if own { "claude найден" } else { "bd и claude найдены" }.into()
}

pub fn lines(n: usize) -> String {
    let word = match (n % 10, n % 100) {
        (1, t) if t != 11 => "строка",
        (2..=4, t) if !(12..=14).contains(&t) => "строки",
        _ => "строк",
    };
    format!("{n} {word}")
}

pub fn total(n: usize, limit: usize) -> String {
    format!("Вместе {}. После {limit} инструкции выполняются хуже и стоят дороже.", lines(n))
}

// «Файл».
pub const FILE_TEXT: &str = "Файл настроек";
pub const FILE_PERSON: &str = "Ваш файл, действует во всех проектах. Доступен только вам.";
pub const FILE_PROJECT: &str = "Файл проекта, действует только здесь. Обычно лежит в git.";
pub const FILE_ABSENT: &str = "Файла ещё нет: всё по умолчанию.";
pub const EDIT: &str = "Править";
pub const SAVE: &str = "Сохранить";
pub const SAVE_ANYWAY: &str = "Всё равно сохранить";
pub const COPY_PATH: &str = "Скопировать путь к файлу";
pub const RESET_ALL: &str = "Вернуть всё к умолчаниям";
pub const RESET_YES: &str = "Вернуть всё";
pub const NOTHING_TO_RESET: &str = "В этом файле и так всё по умолчанию.";
pub const IMPORT_BDV: &str = "Перенести настройки из прежней bdv";
pub const UNDO: &str = "Отменить";
pub const FILE_EDITED: &str = "правка файла настроек";
pub const FILE_RESET: &str = "сброс настроек";
pub const FILE_IMPORTED: &str = "перенос настроек из bdv";

pub fn ask_reset(lost: &str, shared: bool) -> String {
    let file = if shared { "файла проекта" } else { "вашего файла" };
    format!("Из {file} пропадут: {lost}. Аккаунты и место задач останутся. Сразу после этого можно отменить.")
}

pub fn ask_weaken(keys: &str) -> String {
    format!("Эта запись ослабит проверки: {keys}.")
}

pub fn all_keys(count: usize) -> String {
    format!("Все ключи: {count}")
}

pub fn changed(count: usize) -> String {
    format!("Изменено: {count}. Нажмите на ключ, чтобы поменять")
}

/// Незаданное значение ключа, у которого в окне нет своей строки.
pub fn unset(key: &str) -> &'static str {
    match key {
        "queue.base" => "develop, если есть",
        _ => NOT_SET,
    }
}

/// Что под находкой. Где чинит кнопка, команда терминала ни к чему.
pub fn advice(how: bdvr_desk::project::Cure, said: &str) -> String {
    match how {
        bdvr_desk::project::Cure::Replace => "Если это не ваша правка, его можно заменить".into(),
        bdvr_desk::project::Cure::Place => "Программа поставит их сама".into(),
        _ => said.to_owned(),
    }
}
