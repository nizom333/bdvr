//! Папка проекта `.bdvr/` и её прежнее имя `.bdv/`. Каждый файл ищется сам по себе: сначала в новой,
//! потом в старой.

pub const DIR: &str = ".bdvr";
pub const OLD: &str = ".bdv";

/// Оба пути файла из папки проекта, действует первый найденный. `file` — путь в `.bdvr/`.
pub fn names(file: &str) -> [String; 2] {
    [file.to_owned(), file.replacen(DIR, OLD, 1)]
}
