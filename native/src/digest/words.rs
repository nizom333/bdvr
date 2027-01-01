//! Слова экрана «Итоги».
use bdvr::study::Purpose;
use bdvr::words::{lasted, money, tokens};
use jiff::civil::Date;
use jiff::{SignedDuration, Timestamp, tz::TimeZone};

pub const TITLE: &str = "Итоги";
pub const TAB_NIGHT: &str = "Прошлая ночь";
pub const TAB_WEEK: &str = "Неделя";
pub const READING: &str = "Читаю записи очереди…";
pub const NOTHING: &str = "Проект не выбран.";
pub const EMPTY_NIGHT: &str = "Этой ночью ничего не делали";
pub const EMPTY_NIGHT_SAID: &str = "С прошлого вечера очередь задач не вела. Неделя — на соседней вкладке.";
pub const EMPTY_WEEK: &str = "За неделю ничего не делали";
pub const NOTHING_WAITS: &str = "От вас больше ничего не нужно.";
pub const LOOK: &str = "Посмотреть";
pub const COPY: &str = "Скопировать команду";
pub const REPLY: &str = "Ответить";
pub const REPLY_HINT: &str = "Ответ агенту";
pub const SEND: &str = "Отправить";
pub const CANCEL: &str = "Отмена";
pub const RESUME: &str = "Продолжить";
pub const STANDS: &str = "Очередь стоит";
pub const SECRET: &str = "Не отправлена: в ветке похожее на ключ";
pub const DECIDED: &str = "Решила без вас";
pub const ALL_DECISIONS: &str = "Все решения";
pub const MERGED: &str = "Влито";
pub const ANSWER: &str = "Изменить ответ";
pub const FLAKY: &str = "Завести задачу";
pub const REMOVE: &str = "Убрать";
pub const LEAVE: &str = "Оставить";
pub const FIRST_TRY: &str = "Приняты с первого раза";
pub const TOKENS: &str = "Токены";
pub const SUBSCRIPTION: &str = "Неделя подписки";
pub const PURPOSES: &str = "На что ушли токены";
pub const SAVE: &str = "Сохранить итоги…";
pub const SAVED: &str = "Итоги сохранены";
pub const YOU: &str = "Вы";
pub const BY_ITSELF: &str = "сделала сама";
pub const CALLED: &str = "звала вас";
pub const LIMIT: &str = "лимит";
pub const WAITS_YOU: &str = "ждёт вас";
pub const HIDE_ALL: &str = "Свернуть";

const MONTHS: [&str; 12] = [
    "января",
    "февраля",
    "марта",
    "апреля",
    "мая",
    "июня",
    "июля",
    "августа",
    "сентября",
    "октября",
    "ноября",
    "декабря",
];
const DAYS: [&str; 7] = ["пн", "вт", "ср", "чт", "пт", "сб", "вс"];
const FROM_DAYS: [&str; 7] = ["понедельника", "вторника", "среды", "четверга", "пятницы", "субботы", "воскресенья"];

pub fn date(at: Timestamp) -> Date {
    at.to_zoned_datetime(TimeZone::system()).date()
}

pub fn clock(at: Timestamp) -> String {
    at.to_zoned_datetime(TimeZone::system()).strftime("%H:%M").to_string()
}

fn month(date: Date) -> &'static str {
    MONTHS[date.month() as usize - 1]
}

/// «ночь с 23 на 24 декабря».
pub fn night_of(since: Timestamp, until: Timestamp) -> String {
    let (from, to) = (date(since), date(until));
    if from == to {
        return format!("{} {}", to.day(), month(to));
    }
    if from.month() == to.month() {
        return format!("ночь с {} на {} {}", from.day(), to.day(), month(to));
    }
    format!("ночь с {} {} на {} {}", from.day(), month(from), to.day(), month(to))
}

pub fn week_of(since: Timestamp) -> String {
    let from = date(since);
    let day = from.weekday().to_monday_zero_offset() as usize;
    format!("с {}, {} {}", FROM_DAYS[day], from.day(), month(from))
}

pub fn day(of: Date) -> String {
    format!("{} {}", DAYS[of.weekday().to_monday_zero_offset() as usize], of.day())
}

fn many(n: usize, one: &str, few: &str, lots: &str) -> String {
    let word = match (n % 10, n % 100) {
        (_, 11..=14) => lots,
        (1, _) => one,
        (2..=4, _) => few,
        _ => lots,
    };
    format!("{n} {word}")
}

/// Заголовок: что сделано и что уже в основной ветке.
pub fn head(week: bool, done: usize, landed: &[(String, String)]) -> String {
    let when = if week { "За неделю" } else { "За ночь" };
    let tasks = many(done, "задача", "задачи", "задач");
    let made = if done % 10 == 1 && done % 100 != 11 { "сделана" } else { "сделано" };
    let also = match landed {
        [] => String::new(),
        [(title, base)] => format!(", «{title}» уже в {base}"),
        all => format!(" и {}", many(all.len(), "эпик целиком", "эпика целиком", "эпиков целиком")),
    };
    format!("{when} {made} {tasks}{also}")
}

pub fn said_night(hours: Option<(Timestamp, Timestamp)>, decided: usize) -> String {
    let hours = hours.map(|(from, to)| format!("С {} до {}. ", clock(from), clock(to))).unwrap_or_default();
    let alone = match decided {
        0 => "Пока вас не было, программе решать самой было нечего.".to_owned(),
        n => format!("Пока вас не было, программа решила сама {}.", many(n, "раз", "раза", "раз")),
    };
    hours + &alone
}

pub fn said_week(since: Timestamp, called: usize) -> String {
    let from = week_of(since);
    let mut first = from.chars();
    let from: String = first.next().map(|c| c.to_uppercase().chain(first).collect()).unwrap_or_default();
    format!("{from}. Звала вас {}.", many(called, "раз", "раза", "раз"))
}

pub fn day_said(of: Date, done: usize, called: usize) -> String {
    format!("{}: задач {done}, звала {called}", day(of))
}

pub fn lane(at: usize) -> String {
    format!("Место {at}")
}

pub fn unread(n: usize) -> String {
    format!("Прочитайте {} перед влитием", many(n, "место", "места", "мест"))
}

pub fn show_all(n: usize) -> String {
    format!("Показать все {n}")
}

pub fn took(seconds: u64) -> String {
    lasted(SignedDuration::from_secs(seconds.try_into().unwrap_or(i64::MAX)))
}

pub fn lines(added: u64, removed: u64) -> String {
    format!("+{added} −{removed}")
}

pub fn first_try(first: usize, of: usize) -> String {
    format!("{first} из {of}")
}

pub fn spent(n: u64) -> String {
    tokens(n)
}

pub fn price(micros: u64) -> String {
    format!("Отдельно от подписки это стоило бы около {}", money(micros))
}

pub fn week_used(from: u32, to: u32) -> String {
    format!("{from}% → {to}%")
}

pub fn purpose(of: Purpose) -> &'static str {
    match of {
        Purpose::Edit => "Правки",
        Purpose::Read => "Чтение файлов",
        Purpose::Test => "Тесты и сборка",
        Purpose::Search => "Поиск",
        Purpose::Git => "git и задачи",
        Purpose::Returns => "Возвраты",
        Purpose::Other => "Прочее",
    }
}

pub fn remove_epic(title: &str, base: &str) -> (String, String) {
    (
        format!("Убрать эпик из {base}…"),
        format!("Убрать «{title}» из {base}? Появится один коммит, который отменяет эпик целиком. Ветка останется."),
    )
}

pub fn revert(base: &str) -> String {
    format!("Убрать из {base}")
}

pub fn ask_revert(what: &str, base: &str) -> String {
    format!("Убрать «{what}» из {base}? В {base} уйдёт коммит отмены, задача откроется снова.")
}

pub fn file(project: &str, until: Timestamp) -> String {
    let day = date(until);
    format!("{project}-{}-{}.md", day.day(), month(day))
}
