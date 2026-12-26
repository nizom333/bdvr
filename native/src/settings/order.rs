//! Раздел «Порядок»: сколько задач вести сразу, когда начинать следующую и кто ставит метки.
use super::{Control, Group, Row, Section, Side, View, When};
use crate::parts::Icon;

pub const SECTION: Section = Section {
    name: "Порядок",
    about: "Сколько задач вести сразу и кто решает, когда начинать следующую.",
    glyph: Icon::Queue,
    side: Side::Program,
    groups: &[
        Group {
            title: "",
            view: View::Rows,
            rows: &[
                Row {
                    key: "queue.parallel",
                    title: "Задач сразу",
                    hint: "Каждая идёт в своей ветке и своей сессии",
                    why: "Две задачи, у которых назван один и тот же файл, вместе не пойдут: вторая подождёт. На \
                          перегруженном компьютере новая тоже ждёт.",
                    when: When::Resume,
                    glyph: Icon::Par,
                    control: Control::Segments(&[("1", "1"), ("2", "2"), ("3", "3")]),
                },
                Row {
                    key: "queue.ahead",
                    title: "Начинать следующую во время проверки",
                    hint: "Пока сданную задачу проверяют, берётся другая, независимая",
                    why: "Замер 21–24.12.2026: раньше могли начаться 30 задач из 56, это около 7% времени очереди. \
                          Оставьте выключенным, если стенд один на всех: порты, база.",
                    when: When::Run,
                    glyph: Icon::Auto,
                    control: Control::Switch,
                },
                Row {
                    key: "queue.ask",
                    title: "Спрашивать перед каждой задачей",
                    hint: "Очередь ждёт вашего «да» и только потом начинает следующую",
                    why: "Удобно на новом проекте: видно, что уходит агенту. Ночью такая очередь встанет на первой \
                          же задаче.",
                    when: When::Resume,
                    glyph: Icon::Ask,
                    control: Control::Switch,
                },
            ],
        },
        Group {
            title: "Сложность и риск",
            view: View::Rows,
            rows: &[
                Row {
                    key: "rate.enabled",
                    title: "Оценивать сложность и риск",
                    hint: "Одна короткая сессия на все задачи без метки",
                    why: "По сложности выбирается модель. Рискованный код вы читаете сами перед слиянием. Без \
                          оценки задача без метки идёт как средняя.",
                    when: When::Run,
                    glyph: Icon::Review,
                    control: Control::Switch,
                },
                Row {
                    key: "rate.model",
                    title: "Модель оценщика",
                    hint: "Ставит метки: простая, средняя, сложная",
                    why: "Три задачи на пробном проекте оценены за $0,01.",
                    when: When::Run,
                    glyph: Icon::Robot,
                    control: Control::Select(&[("account", "модель аккаунта")]),
                },
            ],
        },
    ],
};
