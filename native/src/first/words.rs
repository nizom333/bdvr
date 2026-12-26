use bdvr::first::{Branches, Folder};

pub const WINDOW: &str = "Первый запуск";
pub const LOOKING: &str = "Смотрю, что в папке…";
pub const OTHER: &str = "Другая папка…";
pub const WHEN: &str = "Когда звать вас";
pub const LEVELS: [&str; 3] = [
    "Чинит и решает сама. Позовёт, если застряла",
    "Спросит о непонятном, деньгах и базе",
    "Покажет план и код каждой задачи",
];
pub const LATER: &str = "Для любой задачи это можно поменять отдельно";
pub const COPY: &str = "Скопировать";
pub const COPIED: &str = "Скопировано";
pub const AGAIN: &str = "Проверить снова";
pub const GUIDE: &str = "Показать, где что";
pub const START: &str = "Начать очередь";
pub const EMPTY: &str = "В очереди пока пусто: начинать нечего";
pub const NO_GIT: &str = "Папка не под git";

pub fn title(folder: &Folder) -> &'static str {
    match folder {
        f if !f.there => "Такой папки нет",
        f if f.ready() => "Проект готов к очереди",
        _ => "Очереди чего-то не хватает",
    }
}

/// Строка под путём: только то, что нашлось.
pub fn found(folder: &Folder, tasks: Option<usize>) -> String {
    let parts = [
        folder.stack.map(str::to_owned),
        tasks.map(|n| format!("задач {n}")),
        folder.gate.as_ref().map(|gate| format!("проверка {gate} на месте")),
    ];
    parts.into_iter().flatten().collect::<Vec<_>>().join(", ")
}

pub fn branches(b: &Branches) -> String {
    let releases = b.release.is_some();
    format!("Ветки: {}", if releases { "Git Flow" } else { "Одна ветка" })
}

pub fn told(b: &Branches) -> String {
    let main = &b.main;
    let tags = b.tag.as_deref().and_then(|t| t.split_once('.')).map(|(major, _)| format!(" и метки {major}.x"));
    let found = match b.found {
        true => format!("Нашла {main}{}.", tags.unwrap_or_default()),
        false => format!("Ветки {main} ещё нет."),
    };
    let goes = match b.release {
        Some(_) => format!("Готовое копится в {main}, к покупателям уходит версиями"),
        None => format!("Готовое вливается сразу в {main}"),
    };
    format!("{found} {goes}")
}
