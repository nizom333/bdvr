//! Раздел «Окно»: тема, где открывать сессию и чем — файлы.
use super::{Control, Group, Row, Section, Side, View, When};
use crate::parts::Icon;

const THEME: &[(&str, &str)] = &[("system", "как в Mac"), ("light", "светлая"), ("dark", "тёмная")];
const SESSION: &[(&str, &str)] = &[("inside", "справа от списка"), ("window", "в отдельном окне")];
// Остальные редакторы задаются в файле: все девять в ряд не помещаются.
const EDITOR: &[(&str, &str)] = &[("phpstorm", "PhpStorm"), ("vscode", "VS Code"), ("zed", "Zed")];

#[cfg(target_os = "macos")]
const ABOUT: &str = "Это окно и значок в строке меню. Очередь работает и без них.";
#[cfg(not(target_os = "macos"))]
const ABOUT: &str = "Это окно. Очередь работает и без него.";

pub const SECTION: Section = Section {
    name: "Окно",
    about: ABOUT,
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
            #[cfg(target_os = "macos")]
            Row {
                key: "window.icon",
                title: "Значок в строке меню",
                hint: "Оранжевый, когда вас ждут, и с числом",
                why: "С ним bdvr остаётся и после закрытия окна, а ответить можно прямо из его меню.",
                when: When::Now,
                glyph: Icon::Bell,
                control: Control::Switch,
            },
            #[cfg(target_os = "macos")]
            Row {
                key: "window.login",
                title: "Открывать при входе в Mac",
                hint: "Работает у программы bdvr.app",
                why: "Очередь идёт и без окна: это только чтобы значок и окно были на месте сразу.",
                when: When::Now,
                glyph: Icon::Win,
                control: Control::Switch,
            },
        ],
    }],
};
