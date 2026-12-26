//! Слова «Показать путь».
use bdvr::view::{StepName, View};

pub const START: &str = "Показать путь";
pub const END: &str = "Закончить показ";
pub const PREVIOUS: &str = "Прошлый шаг";
pub const PAUSE: &str = "Остановить показ";
pub const PLAY: &str = "Пустить показ";
pub const NEXT: &str = "Следующий шаг";
pub const PANEL: &str = "Показ пути";
/// Видно, что на экране не настоящая очередь.
pub const SHOW: &str = "Это показ: очередь не меняется.";
pub const WHO: &str = "Кто";
pub const WHERE: &str = "Где";
pub const AGENT: &str = "Агент";
pub const MODEL: &str = "Модель";
pub const PROGRAM: &str = "Программа, без токенов";
pub const YOU_AND_AGENT: &str = "Вы и агент";
pub const YOU_AND_PROGRAM: &str = "Вы и программа";
pub const STOPS: &str = "Здесь очередь ждёт вас.";

pub fn flow(releases: bool) -> &'static str {
    if releases { "Git Flow" } else { "Одна ветка" }
}

pub fn count(at: usize, of: usize) -> String {
    format!("{} из {of}", at + 1)
}

pub fn head(releases: bool, at: usize, of: usize) -> String {
    format!("{}, шаг {}", flow(releases), count(at, of))
}

pub fn next(step: &str) -> String {
    format!("Дальше: {step}")
}

/// Что знает про проект рассказ о шаге.
#[derive(Clone, Copy)]
pub struct Told<'a> {
    /// Есть общая ветка эпика или группы.
    pub shared: bool,
    pub epic: bool,
    pub base: &'a str,
    pub live: Option<&'a str>,
    /// Очередь ждёт здесь человека.
    pub stops: bool,
}

impl<'a> Told<'a> {
    pub fn of(view: &'a View, stops: bool) -> Self {
        let road = &view.road;
        Self { shared: road.branch.is_some(), epic: road.epic, base: &road.base, live: road.live.as_deref(), stops }
    }
}

/// Первое предложение без точки: строке под путём её ставит путь.
pub fn first(what: &str) -> String {
    what.split(". ").next().unwrap_or(what).trim_end_matches('.').to_owned()
}

/// Что происходит на шаге и что делать, если не так.
pub fn tell(step: StepName, told: Told) -> (String, String) {
    let Told { shared, epic, base, live, stops } = told;
    let branch = if epic { "ветку эпика" } else { "общую ветку" };
    let whole = if epic { "эпик" } else { "группу" };
    let main = live.unwrap_or(base);
    let conflict = "Две задачи правили одну строку: программа покажет вам обе правки.";
    let (what, wrong): (String, &str) = match step {
        StepName::Code => (
            "Агент пишет код в своей ветке. Другим задачам он не мешает.".into(),
            "Непонятно, как делать: спросит вас, а место отдаст следующей.",
        ),
        StepName::Check => (
            "Программа запускает тесты и проверки проекта. Токены не тратятся.".into(),
            "Не прошла: агент чинит, а не вышло за несколько раз — зовёт вас.",
        ),
        StepName::Accept => (
            "Отдельные скрипты проверяют каждое условие задачи. Агент их не видит и подогнать код не может.".into(),
            "Условие не выполнено: задача вернётся агенту.",
        ),
        StepName::Merge if shared => (format!("Программа вливает задачу в {branch} и убирает её копию."), conflict),
        StepName::Merge => (format!("Программа вливает задачу сразу в {base} и убирает её копию."), conflict),
        StepName::Review => (
            "Модель читает всю работу за один раз. Нашла замечания: агент правит, и она смотрит правки ещё раз.".into(),
            "Замечания остались и после нескольких кругов: зовёт вас.",
        ),
        StepName::Run => (
            format!("Программа вливает свежую ветку {base} и запускает все тесты проекта."),
            "Упал тест: появится задача с текстом ошибки.",
        ),
        StepName::Base => {
            let gets = if stops {
                "Вы читаете опасные места, программа"
            } else {
                "Программа"
            };
            let gets = format!("{gets} вливает {whole} в {base}.");
            let waits = if live.is_some() { " Там он ждёт выпуска." } else { "" };
            (gets + waits, "Что-то не так: верните с замечанием, и работа пойдёт ещё на круг.")
        }
        StepName::Release => (
            format!("От {base} отходит ветка выпуска: номер версии и список изменений."),
            "Нашли баг: его чинят здесь же и возвращают в основную работу.",
        ),
        StepName::Live => (
            format!("Программа вливает выпуск в {main} и ставит метку версии. Теперь это видят покупатели."),
            "Сломалось: заведите срочный баг, он пойдёт вперёд всех.",
        ),
    };
    (what, wrong.into())
}
