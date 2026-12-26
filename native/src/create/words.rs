//! Слова «Новой задачи».
use bdvr::rate::Level;

pub const TITLE: &str = "Новая задача";
pub fn project(name: &str) -> String {
    format!("проект {name}")
}
pub const KINDS: [&str; 3] = ["Задача", "Баг", "Большая работа"];
pub const NAME: &str = "Название";
pub const BROKEN: &str = "Что сломалось";
pub const DETAILS: &str = "Подробности";
pub const ENOUGH: &str = "Хватит и этого: sonnet прочитает проект и допишет критерии, файлы и сложность.";
pub const ENOUGH_BIG: &str = "Sonnet прочитает проект и разделит работу на задачи: вы увидите их до записи.";
pub const FILL: &str = "Дописать";
pub const FILLING: &str = "Читает проект…";
pub const SLICE: &str = "Разделить на задачи";
/// Записано, но поправленное после нажатия осталось только в форме.
pub const WRITTEN_BEFORE: &str = "Задача записана без того, что вы поправили после нажатия.";
pub fn written_elsewhere(title: &str, project: &str) -> String {
    format!("Задача «{title}» записана в проекте {project} без того, что вы поправили после нажатия.")
}
pub const STALE: &str = "Название изменилось, пока модель читала проект: спросите ещё раз";
pub const PROPOSED: &str = "Предлагает модель";
pub const TAKE_ALL: &str = "Взять всё";
pub const TAKE: &str = "Взять";
pub const READY: &str = "Готова, когда";
pub const CRITERION: &str = "Критерий";
pub const OWN: &str = "Свой критерий, потом Enter";
pub const FILES: &str = "Где менять";
pub const PARTS: &str = "Задачи";
pub fn part(n: usize) -> String {
    format!("Задача {n}")
}
pub fn after(list: &str) -> String {
    format!("после {list}")
}
pub fn remove(what: &str) -> String {
    format!("Убрать: {what}")
}
pub fn last_error(name: &str) -> String {
    format!("Последняя ошибка из {name}")
}
pub fn logged(error: &str, time: &str) -> String {
    format!("{error}, в {time}")
}
pub const LOG_FILE: &str = "Лог";
pub const SHOT: &str = "Снимок из буфера";
pub const SHOT_HINT: &str = "Можно перетащить файл прямо сюда";

pub const MODE: &str = "Режим";
pub const HINT_AUTO: &str = "Дойдёт до конца без вас, если агент ни о чём не спросит.";
pub const HINT_STOP: &str = "Остановится один раз, перед слиянием.";
pub const HINT_STEP: &str = "Сначала покажет план, потом остановится перед слиянием.";
pub const HINT_MINE: &str = "Код напишете вы: дойдя до задачи, очередь отдаст её вам.";
pub const EPIC: &str = "Эпик";
pub const NO_EPIC: &str = "Без эпика";
pub const WHERE: &str = "Куда пойдёт";
pub fn goes(into: &str, live: Option<&str>) -> String {
    match live {
        Some(version) if !version.is_empty() => format!("В {into}, а к покупателям с {version}"),
        Some(_) => format!("В {into}, а к покупателям — с выпуском"),
        None => format!("В {into}"),
    }
}
pub const STARTS: &str = "Начнётся";
pub const DONE: &str = "Готова";
pub const NOW: &str = "сейчас";
pub fn around(time: &str) -> String {
    format!("около {time}")
}
pub const COMPLEXITY: &str = "Сложность";
pub const RATED: &str = "оценит sonnet";
pub const LEVELS: [(Level, &str); 3] =
    [(Level::Simple, "простая"), (Level::Medium, "средняя"), (Level::Hard, "сложная")];
pub const MODEL: &str = "Модель";
pub const BY_LEVEL: &str = "по сложности";
pub const NO_CRITERIA: &str = "Нет критериев: допишите сами или нажмите «Дописать»";
pub const NO_PARTS: &str = "Задач ещё нет: нажмите «Разделить на задачи»";
pub const QUEUE: &str = "Записать в очередь";
pub const ASIDE: &str = "Просто записать";
pub const LATER: &str = "Отложить";
pub fn alike(task: &str, done: bool) -> String {
    let what = if done { "Такое уже сделано" } else { "Похожая уже есть" };
    format!("{what}: {task}. Если это другое, скажите об этом — тогда запишется.")
}
pub const OPEN_ALIKE: &str = "Открыть её";
pub const OTHER: &str = "Это другое";
