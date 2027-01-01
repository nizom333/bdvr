//! Слова экрана «Задачи».
use super::By;

pub const TITLE: &str = "Задачи";
pub const READING: &str = "Читаю задачи…";
pub const BY: [&str; 3] = ["Состояния", "Эпики", "Группы"];
pub const FIND: &str = "Найти";
pub const FIND_NAME: &str = "Найти задачу";
pub const NOTHING: &str = "Ничего не нашлось";
pub const NO_TASKS: &str = "Незакрытых задач нет";
pub const NUMBER: &str = "№";
pub const TASK: &str = "Задача";
pub const SAID: &str = "Что сейчас";
pub const PATH: &str = "Путь";
pub const MODE: &str = "Режим";
pub const LEVEL: &str = "Сложность";
pub const DONE: &str = "Сделано";
pub const NO_EPIC: &str = "Без эпика";
pub const NO_GROUP: &str = "Без группы";
pub const WRITE: &str = "Записать задачу: что сделать";
pub const WRITE_NAME: &str = "Записать задачу";
pub const ENTER: &str = "Enter запишет";
pub const CHOSEN: &str = "Выбрано";
pub const MODE_ALL: &str = "Режим для всех";
pub const FIRST: &str = "Начать с этих";
pub const FIRST_ONE: &str = "Начать с этой";
pub const GROUP: &str = "В группу";
pub const START: &str = "Начать";
pub const OPEN_ALIKE: &str = "Открыть её";

pub fn alike(title: &str, done: bool) -> String {
    let what = if done { "Такое уже сделано" } else { "Похожая уже есть" };
    format!("{what}: {title}. Если это другое, записывайте.")
}
pub const GROUP_NAME: &str = "Имя группы";
pub const ADD: &str = "Добавить";
pub const MERGE: &str = "Объединить";
pub const DEFER: &str = "Отложить";
pub const RETRY: &str = "Вернуть";
pub const COPY: &str = "Скопировать команду сессии";
pub const PAUSE: &str = "Пауза";
pub const RESUME: &str = "Продолжить";
pub const BACK: &str = "Назад";
pub const FORWARD: &str = "Вперёд";
pub const BY_RULE: &str = "По правилу";
pub const AS_TABLE: &str = "Таблицей";
pub const AS_BOARDS: &str = "Досками";
pub const PANEL: &str = "Колонка справа";
pub const COLUMNS: [&str; 7] =
    ["Нужны вы", "В работе", "Делаете вы", "Можно начать", "Ждут других", "Отложены", "Сделано"];
pub const ADD_TASK: &str = "Задача";
pub const UP: &str = "Выше в очереди";
pub const DOWN: &str = "Ниже в очереди";
pub const UNQUEUED: &str = "Очередь эти задачи не ведёт: порядок им не задать";
pub const SEARCHED: &str = "Пока идёт поиск, порядок не меняют: сотрите набранное";
pub const FIXES: &str = "Поправить до очереди";
pub const NO_FIXES: &str = "Нечего поправить";
pub const CHECKING: &str = "Проверяю задачи…";
pub const WILL_PROPOSE: &str = "Sonnet предложит их по нажатию. Без них очередь задачу пропустит";
pub const PROPOSING: &str = "Sonnet читает проект…";
pub const TAKE: &str = "Взять";
pub const SAVE: &str = "Записать";
pub const DISMISS: &str = "Не надо";
pub const REPAIR: &str = "Исправить";
pub const FIX_ALL: &str = "Исправить всё";
pub const OPEN_BOTH: &str = "Открыть обе";
pub const CLOSE_DUPLICATE: &str = "Закрыть как дубль";
pub const KEEP: &str = "Оставить";
pub const HINT: &str = "⌘ и ⇧ выбирают несколько задач, перетаскивание меняет порядок.";

pub fn into_group(name: &str) -> String {
    format!("В группу «{name}»")
}

pub fn no_criteria(task: &str) -> String {
    format!("У «{task}» нет критериев")
}

pub fn together(a: &str, b: &str) -> String {
    format!("«{a}» и «{b}» правят один файл")
}

pub fn together_why(path: &str) -> String {
    format!("{path}: одной сессией выйдет быстрее")
}

pub fn needed(task: &str) -> String {
    format!("«{task}»: нужна ли ещё?")
}

pub fn lost(task: &str) -> String {
    format!("«{task}» называет удалённый файл")
}

pub fn moved(from: &str, to: &str) -> String {
    format!("{from} теперь {to}")
}

pub fn gone(from: &str) -> String {
    format!("Файла {from} в проекте нет: уберу его из описания")
}

/// Почему колонка `key` не берёт перетащенную карточку.
pub fn refuses(by: By, key: &str) -> &'static str {
    match (by, key) {
        (By::Epic, _) => "Эпик задачи перетаскиванием не меняется",
        (By::Group, "done") => "Сделанной задачу отмечает очередь после проверок",
        (By::Group, "rest") => "Из группы задачу перетаскиванием не убрать",
        (By::Group, _) => "Эту задачу в группу не добавить",
        (By::State, "yours") => "Сюда задача попадает сама, когда очередь о чём-то спросит",
        (By::State, "works") => "В работу задачу берёт очередь, перетаскиванием это не делается",
        (By::State, "own") => "Отдать задачу себе перетаскиванием нельзя",
        (By::State, "ready") => "Сюда задача встаёт сама, когда ей некого ждать",
        (By::State, "waits") => "Ждать другую задачу заставляет зависимость, а не перетаскивание",
        (By::State, "later") => "Эту задачу отложить нельзя",
        (By::State, _) => "Сделанной задачу отмечает очередь после проверок",
    }
}
