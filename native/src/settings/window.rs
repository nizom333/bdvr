//! Раздел «Окно»: тема, где открывать сессию и чем — файлы.
use super::{Control, Group, Row, Section, Side, View, When};
use crate::parts::Icon;

const THEME: &[(&str, &str)] = &[("system", "как в Mac"), ("light", "светлая"), ("dark", "тёмная")];
const SESSION: &[(&str, &str)] = &[("inside", "справа от списка"), ("window", "в отдельном окне")];
// Остальные редакторы задаются в файле: все девять в ряд не помещаются.
const EDITOR: &[(&str, &str)] = &[("phpstorm", "PhpStorm"), ("vscode", "VS Code"), ("zed", "Zed")];

pub const SECTION: Section = Section {
    name: "Окно",
    about: "Это окно. Очередь работает и без него.",
    glyph: Icon::Win,
    side: Side::Around,
    groups: &[Group {
        title: "",
        view: View::Rows,
        rows: &[
            Row {
                key: "window.theme",
                title: "Тема",
                hint: "Меняет только это окно",
                why: "«Как в Mac» — светлая днём и тёмная, когда тёмная вся система.",
                when: When::Now,
                glyph: Icon::Show,
                control: Control::Segments(THEME),
            },
            Row {
                key: "window.session",
                title: "Сессию агента открывать",
                hint: "Терминал свой, tmux и другие программы не нужны",
                why: "Куда ведёт «Открыть сессию» задачи.",
                when: When::Now,
                glyph: Icon::Side,
                control: Control::Segments(SESSION),
            },
            Row {
                key: "window.editor",
                title: "Изменения и файлы открывать в",
                hint: "",
                why: "Пока не выбрано, берётся первый редактор, что стоит на этом Mac.",
                when: When::Now,
                glyph: Icon::Code,
                control: Control::Segments(EDITOR),
            },
        ],
    }],
};
