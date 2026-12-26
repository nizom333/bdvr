//! Раздел «Ревью»: вторая модель читает работу перед слиянием.
use super::{Control, Group, Row, Section, Side, View, When};
use crate::parts::Icon;

const EFFORTS: &[(&str, &str)] =
    &[("low", "low"), ("medium", "medium"), ("high", "high"), ("xhigh", "xhigh"), ("max", "max")];

const fn budget(key: &'static str, title: &'static str, hint: &'static str, from: u32) -> Row {
    Row {
        key,
        title,
        hint,
        why: "Дороже этого одно ревью не станет. Меньшие пределы не поднимаются выше верхнего.",
        when: When::Resume,
        glyph: Icon::Money,
        control: Control::Step { by: 1, from, unit: "$", unset: "" },
    }
}

pub const SECTION: Section = Section {
    name: "Ревью",
    about: "Вторая модель читает весь эпик перед слиянием. Её замечания становятся задачами.",
    glyph: Icon::Review,
    side: Side::Agent,
    groups: &[
        Group {
            title: "",
            view: View::Rows,
            rows: &[
                Row {
                    key: "review.enabled",
                    title: "Ревью перед слиянием",
                    hint: "Одно на весь эпик или группу",
                    why: "За 22–24.12.2026 замечания нашлись в 18 ревью из 24, а полный прогон по-настоящему упал один \
                          раз из 31.",
                    when: When::Resume,
                    glyph: Icon::Review,
                    control: Control::Switch,
                },
                Row {
                    key: "review.model",
                    title: "Модель",
                    hint: "Новая сессия, она только читает",
                    why: "Ревьюер не правит код: свои замечания он отдаёт задачами.",
                    when: When::Resume,
                    glyph: Icon::Robot,
                    control: Control::Select(&[("account", "модель аккаунта")]),
                },
                Row {
                    key: "review.effort",
                    title: "Усилие первого ревью",
                    hint: "Смотрит всю работу целиком",
                    why: "Чем выше усилие, тем дольше модель думает и тем дороже ревью.",
                    when: When::Resume,
                    glyph: Icon::Mode,
                    control: Control::Segments(EFFORTS),
                },
                Row {
                    key: "review.fixes_effort",
                    title: "Усилие ревью исправлений",
                    hint: "Смотрит только правки",
                    why: "Правки меньше всей работы, и смотреть их можно дешевле.",
                    when: When::Resume,
                    glyph: Icon::Mode,
                    control: Control::Segments(EFFORTS),
                },
                Row {
                    key: "review.rounds",
                    title: "Кругов",
                    hint: "Остались замечания после последнего, и очередь зовёт вас",
                    why: "Круг — это ревью и исправление того, что оно нашло.",
                    when: When::Resume,
                    glyph: Icon::Repeat,
                    control: Control::Segments(&[("1", "1"), ("2", "2"), ("3", "3")]),
                },
            ],
        },
        Group {
            title: "Предел одного ревью",
            view: View::Rows,
            rows: &[
                budget("review.small_budget", "До 100 строк", "", 2),
                budget("review.medium_budget", "От 101 до 500 строк", "", 5),
                budget("review.budget", "Больше 500 строк", "Верхний предел", 10),
            ],
        },
        Group {
            title: "Безопасность",
            view: View::Rows,
            rows: &[Row {
                key: "review.security_stop",
                title: "Проверка безопасности в конце хода",
                hint: "Плагин security-guidance. Коммиты он проверяет всегда",
                why: "Замечания о безопасности агент получает сразу и чинит в той же сессии.",
                when: When::Resume,
                glyph: Icon::Lock,
                control: Control::Switch,
            }],
        },
    ],
};
