//! Раздел «Сессия»: с чем агент начинает задачу.
use super::{Control, Group, List, Row, Section, Side, View, When};
use crate::parts::Icon;

const COMPACT: &[(&str, &str)] =
    &[("150000", "150 тыс."), ("200000", "200 тыс."), ("300000", "300 тыс."), ("auto", "сам")];

const TESTS: &[(&str, &str, &str)] = &[
    ("part", "Сессия, свою часть", "Ошибку чинит тот, кто её сделал, пока код в контексте"),
    ("later", "Программа, в конце эпика", "Тесты идут один раз, когда влиты все задачи"),
];

pub const SECTION: Section = Section {
    name: "Сессия",
    about: "С чем агент начинает задачу. Всё, что лежит в начале, оплачивается в каждом запросе.",
    glyph: Icon::Robot,
    side: Side::Agent,
    groups: &[
        Group { title: "", view: View::Start, rows: &[] },
        Group {
            title: "",
            view: View::Rows,
            rows: &[
                Row {
                    key: "session.mcp",
                    title: "MCP-серверы проекта",
                    hint: "Берутся из .mcp.json, личные остаются отключены",
                    why: "Описания их инструментов идут в каждый запрос. Если в Claude Code нет разрешения на \
                          инструмент, сессия встанет с вопросом.",
                    when: When::Resume,
                    glyph: Icon::Link,
                    control: Control::Switch,
                },
                Row {
                    key: "session.keep_plugins",
                    title: "Плагины в сессии",
                    hint: "Сверх security-guidance, он остаётся всегда",
                    why: "Скиллы и инструменты оставленного плагина тоже лежат в начале каждого запроса.",
                    when: When::Resume,
                    glyph: Icon::Cube,
                    control: Control::Words("никаких"),
                },
                Row {
                    key: "session.compact",
                    title: "Когда сжимать переписку",
                    hint: "Контекст дорос до этого размера, и сессия пересказывает его короче",
                    why: "Чем позже сжатие, тем дороже каждый следующий запрос; «сам» оставляет это Claude Code.",
                    when: When::Resume,
                    glyph: Icon::Join,
                    control: Control::Segments(COMPACT),
                },
                Row {
                    key: "queue.prompt",
                    title: "Команда сессии",
                    hint: "Вместо {id} встанет номер задачи",
                    why: "С неё начинается первое сообщение сессии. Своя команда заменяет наш скилл вместе с тем, \
                          что он просит.",
                    when: When::Resume,
                    glyph: Icon::Term,
                    control: Control::Text("/bdvr-implement {id}"),
                },
                Row {
                    key: "session.tests",
                    title: "Кто запускает тесты",
                    hint: "Пишет их агент в любом случае",
                    why: "Прогон в конце есть не у всякой цели: без него сессия гоняет тесты сама.",
                    when: When::Resume,
                    glyph: Icon::Tests,
                    control: Control::Cards(TESTS),
                },
            ],
        },
        Group {
            title: "Копия проекта",
            view: View::Rows,
            rows: &[Row {
                key: "queue.min_free",
                title: "Свободное место на диске",
                hint: "Стало меньше, и новые задачи ждут. 0 отключает проверку",
                why: "Каждой задаче нужна своя копия проекта.",
                when: When::Resume,
                glyph: Icon::Server,
                control: Control::Step { by: 1, from: 5, unit: "ГБ", unset: "" },
            }],
        },
        Group { title: "", view: View::Lists(&[List::Worktree, List::Env]), rows: &[] },
    ],
};
