//! Раздел «Код»: какая модель делает задачу и что будет, если она застрянет.
use bdvr::rate::Level;

use super::{Control, Group, Row, Section, Side, Tier, View, When};
use crate::parts::Icon;

const ACCOUNT: &[(&str, &str)] = &[("account", "модель аккаунта")];
const ADVISOR: &[(&str, &str)] = &[("none", "нет")];
const EFFORT: &[(&str, &str)] = &[("model", "уровень модели")];
const ALL: &[(&str, &str)] = &[("auto", "по таблице"), ("model", "уровень модели")];

pub const COLUMNS: [&str; 3] = ["Модель", "Усилие", "Советник"];

const TIERS: &[Tier] = &[
    Tier {
        level: Level::Simple, name: "Простая", hint: "Файлы и правка известны заранее"
    },
    Tier { level: Level::Medium, name: "Средняя", hint: "Всё остальное" },
    Tier { level: Level::Hard, name: "Сложная", hint: "Решение ещё надо найти" },
];

const fn model(key: &'static str, title: &'static str, why: &'static str) -> Row {
    Row {
        key, title, hint: "Модель", why, when: When::Run, glyph: Icon::Robot, control: Control::Select(ACCOUNT)
    }
}

const fn effort(key: &'static str, title: &'static str) -> Row {
    let why = "Чем выше усилие, тем дольше модель думает и тем дороже задача.";
    Row { key, title, hint: "Усилие", why, when: When::Run, glyph: Icon::Mode, control: Control::Effort(EFFORT) }
}

const fn advisor(key: &'static str, title: &'static str) -> Row {
    let why = "Вторая модель, которую сессия спрашивает по ходу. Её ответы оплачиваются отдельно.";
    Row {
        key, title, hint: "Советник", why, when: When::Run, glyph: Icon::Ask, control: Control::Select(ADVISOR)
    }
}

pub const SECTION: Section = Section {
    name: "Код",
    about: "Какая модель делает задачу и что будет, если она застрянет.",
    glyph: Icon::Code,
    side: Side::Agent,
    groups: &[
        // По три строки на сложность, в порядке столбцов.
        Group {
            title: "",
            view: View::Table(TIERS),
            rows: &[
                model("models.simple", "Модель простой задачи", "Задачи, где искать и решать уже нечего."),
                effort("effort.simple", "Усилие простой задачи"),
                advisor("advisor.simple", "Советник простой задачи"),
                model("models.medium", "Модель средней задачи", "Задача без оценки идёт как средняя."),
                effort("effort.medium", "Усилие средней задачи"),
                advisor("advisor.medium", "Советник средней задачи"),
                model("models.hard", "Модель сложной задачи", "Задачи, где решение ещё надо найти."),
                effort("effort.hard", "Усилие сложной задачи"),
                advisor("advisor.hard", "Советник сложной задачи"),
            ],
        },
        Group {
            title: "",
            view: View::Rows,
            rows: &[Row {
                key: "queue.effort",
                title: "Одно усилие для всех",
                hint: "Сильнее, чем усилие в таблице",
                why: "«По таблице» берёт усилие по сложности задачи.",
                when: When::Run,
                glyph: Icon::Mode,
                control: Control::Effort(ALL),
            }],
        },
        Group {
            title: "Если застряла",
            view: View::Rows,
            rows: &[
                Row {
                    key: "queue.launches",
                    title: "Запусков одной задачи",
                    hint: "Потом она ждёт вас",
                    why: "Считаются все запуски, и после сбоя тоже.",
                    when: When::Resume,
                    glyph: Icon::Again,
                    control: Control::Step { by: 1, from: 3, unit: "", unset: "" },
                },
                Row {
                    key: "queue.silence",
                    title: "Сколько сессия может молчать",
                    hint: "Потом её место отдают другой задаче",
                    why: "Долгая команда без вывода — тоже молчание: не ставьте меньше, чем идут ваши тесты.",
                    when: When::Resume,
                    glyph: Icon::Time,
                    control: Control::Step { by: 10, from: 60, unit: "мин", unset: "" },
                },
                Row {
                    key: "queue.fresh_above",
                    title: "Исправления отдавать новой сессии",
                    hint: "Если контекст прежней больше этого",
                    why: "Новая сессия читает код заново, зато не платит за длинную переписку в каждом запросе.",
                    when: When::Resume,
                    glyph: Icon::Again,
                    control: Control::Step { by: 50, from: 100, unit: "тыс.", unset: "никогда" },
                },
            ],
        },
    ],
};

/// «6–13 мин, около 1 млн»; журнала с токенами не было — только время.
pub fn usual((low, high): (u64, u64), tokens: Option<u64>) -> String {
    let (low, high) = (((low + 30) / 60).max(1), ((high + 30) / 60).max(1));
    let time = if low == high { format!("{low} мин") } else { format!("{low}–{high} мин") };
    match tokens {
        Some(n) if n >= 950_000 => format!("{time}, около {} млн", millions(n)),
        Some(n) => format!("{time}, около {} тыс.", (n + 500) / 1000),
        None => time,
    }
}

fn millions(n: u64) -> String {
    let tenths = (n + 50_000) / 100_000;
    match tenths % 10 {
        0 => (tenths / 10).to_string(),
        rest => format!("{},{rest}", tenths / 10),
    }
}

pub const USUAL_FROM: &str = "Время и токены под названием — по влитым задачам этого проекта.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_and_tokens_are_said_the_way_people_say_them() {
        assert_eq!(usual((360, 780), Some(1_040_000)), "6–13 мин, около 1 млн");
        assert_eq!(usual((240, 900), Some(320_000)), "4–15 мин, около 320 тыс.");
        assert_eq!(usual((1680, 1700), Some(11_450_000)), "28 мин, около 11,5 млн");
        assert_eq!(usual((5, 20), None), "1 мин");
    }
}
