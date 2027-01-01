//! Слова экрана «Уборка».
use bdvr::clean::Kind;

pub const TITLE: &str = "Уборка";
pub const READING: &str = "Смотрю, что накопилось…";
pub const NOTHING: &str = "У проекта нет очереди: убирать нечего.";

pub const TAB_JUNK: &str = "Мусор";
pub const TAB_OWN: &str = "Решить вам";
pub const TAB_BAD: &str = "Плохие места";

pub const REMOVE_ALL: &str = "Убрать всё";
pub const REMOVE: &str = "Убрать";
pub const KEEP_ALL: &str = "Не надо";
pub const JUNK_SUB: &str = "Удаляет программа, токены не тратятся. Каждая запись проверяется ещё раз.";
pub const AUTO: &str = "убирать самой";
pub const STAYED: &str = "Осталось и почему";

pub const OWN_SUB: &str = "Программа не уверена, чьё это, поэтому сама не трогает.";
pub const OWN_NONE: &str = "Решать больше нечего.";
pub const SHOW: &str = "Показать";
pub const OPEN: &str = "Открыть";
pub const COMMITS: &str = "Коммиты";
pub const NO_COMMITS: &str = "Своих коммитов в ветке нет.";

pub const SEARCH: &str = "Поискать сейчас, не дороже $3";
pub const SEARCHING: &str = "Sonnet читает проект, не дороже $3…";
pub const BAD_SUB: &str = "Нашла программа, без модели. Открытие этого списка ничего не стоит.";
pub const RECORD_ALL: &str = "Записать все в задачи";
pub const RECORD: &str = "В задачи";
pub const FINE: &str = "Так и надо";
pub const BAD_NONE: &str = "Плохих мест в списке нет.";

pub fn hint(kind: Kind, count: usize) -> String {
    let what = match kind {
        Kind::Copies => "рабочие копии задач, что уже влиты",
        Kind::Branches => "ветки очереди, всё из которых уже в основной",
        Kind::Logs => "журналы сессий старше срока хранения",
        Kind::Shots => "картинки проверок по закрытым задачам",
        Kind::Servers => "процессы баз, чьих папок больше нет",
        Kind::Boards => "доски очередей, чьих проектов больше нет",
    };
    if count == 0 { what.into() } else { format!("{count}: {what}") }
}

pub fn said(project: &str, extra: &str) -> String {
    if extra.is_empty() { project.to_owned() } else { format!("{project}, {extra} лишнего") }
}

pub fn can_free(size: &str) -> String {
    format!("Можно освободить {size}")
}

pub fn can_remove(count: usize) -> String {
    format!("Можно убрать: {count}")
}

pub const SPOTLESS: &str = "Чисто";

pub fn freed(size: &str) -> String {
    format!("Чисто: освобождено {size}")
}

pub fn memory(size: &str) -> String {
    format!("{size} памяти")
}

pub fn ask(parts: &[(&str, usize)], size: &str) -> String {
    let count: usize = parts.iter().map(|(_, n)| n).sum();
    let what: Vec<String> = parts.iter().map(|(kind, n)| format!("{} — {n}", kind.to_lowercase())).collect();
    let size = if size.is_empty() { String::new() } else { format!(" ({size})") };
    format!("Убрать {count}{size}: {}?", what.join(", "))
}

pub fn auto_name(kind: &str) -> String {
    format!("{kind}: {AUTO}")
}

pub fn footer(on: usize, of: usize) -> String {
    match on {
        0 => "Само ничего не убирается".into(),
        _ if on == of => "Всё убирается само после каждого эпика".into(),
        _ => format!("После каждого эпика само убирается {on} из {of}"),
    }
}

pub fn searches(every: u32) -> String {
    match every {
        0 => "Сама не ищет".into(),
        1 => "Ищет сама после каждого эпика".into(),
        n => format!("Ищет сама раз в {n} эп."),
    }
}

pub fn recorded(ids: &[String]) -> String {
    format!("Записано в задачи, группа tidy: {}", ids.join(", "))
}
