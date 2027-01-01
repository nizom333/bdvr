//! Слова, общие для частей окна; свои у каждой части — в её `words.rs`.
//! В готовом окне их место — `words/` ядра.
use bdvr::view::StepName;
use bdvr_desk::act::Refusal;
use jiff::Timestamp;
use jiff::tz::TimeZone;

pub const READING: &str = "Читаю задачи…";
pub const ACCESS_ASK: &str = "Если Mac спрашивает доступ к папке («Документы», «Рабочий стол» или другой), нажмите «Разрешить»: в ней лежит проект, без неё показать нечего.";
pub const ACCESS_LATER: &str =
    "Отказали — разрешить позже: Системные настройки → Конфиденциальность и безопасность → Файлы и папки → bdvr.";

pub fn step(step: Option<StepName>) -> &'static str {
    match step {
        None => "Ждут",
        Some(StepName::Code) => "Код",
        Some(StepName::Check) => "Проверка",
        Some(StepName::Accept) => "Приёмка",
        Some(StepName::Merge) => "Слияние",
        Some(StepName::Review) => "Ревью",
        Some(StepName::Run) => "Прогон",
        Some(StepName::Base) => "Готов к выпуску",
        Some(StepName::Release) => "Выпуск",
        Some(StepName::Live) => "У покупателей",
    }
}

pub fn bugs(n: usize) -> String {
    let word = match (n % 100, n % 10) {
        (11..=14, _) => "багов",
        (_, 1) => "баг",
        (_, 2..=4) => "бага",
        _ => "багов",
    };
    format!("{n} {word}")
}

pub fn tasks(n: usize) -> String {
    let word = match (n % 100, n % 10) {
        (11..=14, _) => "задач",
        (_, 1) => "задача",
        (_, 2..=4) => "задачи",
        _ => "задач",
    };
    format!("{n} {word}")
}

pub fn clock(at: i64) -> String {
    Timestamp::from_second(at)
        .map(|t| t.to_zoned_datetime(TimeZone::system()).strftime("%H:%M").to_string())
        .unwrap_or_default()
}

pub fn lasted(secs: i64) -> String {
    match secs {
        ..60 => format!("{} с", secs.max(0)),
        60..3600 => format!("{} мин", secs / 60),
        _ => format!("{} ч {} мин", secs / 3600, secs % 3600 / 60),
    }
}

/// Почему очередь отказала в поручении; те же слова, что в `window/ui/words.ts`.
pub fn refusal(why: &Refusal) -> String {
    use Refusal as R;
    match why {
        R::NoHome => "не найти домашнюю папку".into(),
        R::NoBoard => "у проекта нет очереди".into(),
        R::NoQueue => "очереди нет".into(),
        R::AlreadyStopped => "очередь и так стоит".into(),
        R::NotLed { command } => format!("очередь никто не ведёт, продолжить: {command}"),
        R::EmptyAnswer => "пустой ответ не отправляется".into(),
        R::EmptyTitle => "без названия задача не записывается".into(),
        R::ForeignTask { issue } => format!("{issue}: такой задачи нет в очереди проекта"),
        R::Coded { issue } => format!("{issue}: код уже пишут, плана до кода не будет"),
        R::NotTaken { reason } => reason.clone(),
        R::NotAsked { issue } => format!("{issue} ни о чём не спрашивает: ответ не передан"),
        R::AwaitsLand { issue } => format!("{issue} ждёт «Влить»: прочитайте изменения и нажмите эту кнопку"),
        R::AlreadyTold { issue } => format!("{issue}: ответ уже передан"),
        R::Runs { issue } => format!(
            "{issue}: проверка после «Влить» ещё идёт и вольёт готовое, если пройдёт. Вернуть можно, когда она ответит"
        ),
        R::Changed { issue } => format!("{issue} ждёт уже другого: посмотрите карточку ещё раз"),
        R::Started { issue } => format!("{issue} уже начата: модель не изменить"),
        R::Held { issue } => format!("{issue}: задачу держит очередь, отложить нельзя"),
        R::NotSession { session } => format!("это не сессия: {session}"),
        R::ForeignSession { session } => {
            format!("{session}: эту сессию очередь проекта не ведёт, писать в неё отсюда нельзя")
        }
        R::Unread { issue } => format!("{issue}: сначала прочитайте отмеченные места"),
        R::NoEditor => "редактор не найден".into(),
        R::NoFile => "этого файла здесь нет".into(),
        R::Unsent => "Агенту не доставлено: сессия не принимает ввод. Откройте сессию".into(),
        R::NoClipboard => "не скопировать: буфер обмена не отвечает".into(),
        R::Denied => "Mac не дал доступ к папке проекта. Разрешить: Системные настройки → Конфиденциальность и \
                      безопасность → Файлы и папки → bdvr, включите папку и откройте bdvr заново."
            .into(),
        R::ProjectCalls => uncalled(bdvr::how::Uncalled::Project),
        R::NoReview => uncalled(bdvr::how::Uncalled::NoReview),
        R::ProjectForbids => "Подъём модели выключен в настройках проекта".into(),
        R::Other { text } => text.clone(),
    }
}

/// Середина окна без очереди.
pub const EMPTY: &str = "Очередь пуста";
pub const NEW_TASK: &str = "Новая задача";
pub const PUT_EPIC: &str = "Поставить эпик";

/// `epic` — ближайший эпик и сколько в нём задач.
pub fn empty_hint(epic: Option<(&str, usize)>) -> String {
    let start = "Запишите задачу, и агент начнёт сразу.";
    match epic {
        Some((title, left)) => format!("{start} Готов и эпик «{title}», в нём {}.", tasks(left)),
        None => start.into(),
    }
}

/// Полоса выбранной задачи, когда инспектору нет места.
pub const ANSWER: &str = "Ответить";
pub const OPEN: &str = "Подробнее";
pub const STRIP: &str = "Выбранная задача";

/// Кнопка и строка меню: задача или сессия отдельным окном.
pub const POPOUT: &str = "Отдельное окно";

/// Почему «не звать» выбрать нельзя.
pub fn uncalled(why: bdvr::how::Uncalled) -> String {
    use bdvr::how::Uncalled;
    match why {
        Uncalled::Project => "проект велит звать вас (queue.accept_changes в его настройках)".into(),
        Uncalled::NoReview => "ревью всей работы выключено: без него очередь сама не принимает".into(),
    }
}
