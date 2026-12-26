//! Слова чтения изменений.
use bdvr_desk::diff::{File, Kind, Mark, Rule};

pub const NAME: &str = "Изменения";
pub const CLOSE: &str = "Закрыть";
pub const YOURSELF: &str = "Прочитайте сами";
pub const CHECKED: &str = "Проверила программа";
pub const READ: &str = "Прочитал";
pub const DONE: &str = "Прочитано";
pub const READING: &str = "Читаю изменения…";
pub const NO_LINES: &str = "Строк для показа нет";
pub const CUT: &str = "Показано не всё: дальше читайте в редакторе";
pub const ALL_READ: &str = "Всё отмеченное прочитано";
pub const LAND: &str = "Влить";

pub fn left(count: usize) -> String {
    format!("Осталось прочитать {count}")
}

pub fn open_in(editor: &str) -> String {
    format!("Открыть в {editor}")
}

/// Почему файл читать самому: совет ревью — его словами.
pub fn reason(mark: &Mark) -> &str {
    match (&mark.why, mark.rule) {
        (Some(why), _) => why,
        (None, Rule::Risky) => "вход, доступ или схема базы",
        (None, Rule::High) => "задача помечена рискованной",
        (None, Rule::Advised) => "",
    }
}

/// «12-18» — с длинным тире, как пишут диапазон.
pub fn range(mark: &Mark) -> Option<String> {
    mark.lines.as_ref().map(|lines| lines.replace('-', "–"))
}

pub fn path(file: &File) -> String {
    let kind = match file.kind {
        Kind::Changed => return file.path.clone(),
        Kind::New => "новый файл",
        Kind::Deleted => "удалён",
        Kind::Binary => "двоичный файл",
    };
    format!("{}, {kind}", file.path)
}
