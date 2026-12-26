//! Значки макета: один набор на всё окно, вшиты в программу и красятся своим цветом.
//! Файлы — `assets/icons/`, выгружены из `icons.svg.html`; набор Lucide, лицензия рядом.
use gpui::prelude::*;
use gpui::{App, Bounds, Hsla, Svg, TransformationMatrix, Window, point, px, size, svg};

macro_rules! icons {
    ($($icon:ident => $file:literal,)*) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub enum Icon {
            $($icon,)*
        }

        impl Icon {
            pub const ALL: &[Icon] = &[$(Icon::$icon,)*];

            fn data(self) -> &'static [u8] {
                match self {
                    $(Icon::$icon => include_bytes!(concat!("../../assets/icons/", $file, ".svg")),)*
                }
            }
        }
    };
}

icons! {
    Code => "code",
    Model => "model",
    More => "more",
    Check => "check",
    Accept => "accept",
    Merge => "merge",
    Review => "review",
    Final => "final",
    Land => "land",
    Develop => "develop",
    Pr => "pr",
    Flag => "flag",
    Release => "release",
    Main => "main",
    Back => "back",
    Commit => "commit",
    Wait => "wait",
    Branch => "branch",
    Epic => "epic",
    Dir => "dir",
    Hot => "hot",
    Simple => "simple",
    Medium => "medium",
    Hard => "hard",
    Bug => "bug",
    Money => "money",
    Db => "db",
    Tests => "tests",
    Rule => "rule",
    Path => "path",
    Auto => "auto",
    Stop => "stop",
    Step => "step",
    Me => "me",
    Ask => "ask",
    Scene => "scene",
    Board => "board",
    Line => "line",
    Queue => "queue",
    Tasks => "tasks",
    Digest => "digest",
    Clean => "clean",
    Settings => "settings",
    Proj => "proj",
    Update => "update",
    Hide => "hide",
    Show => "show",
    Power => "power",
    Plus => "plus",
    Quick => "quick",
    Enter => "enter",
    Open => "open",
    Recent => "recent",
    X => "x",
    Save => "save",
    Print => "print",
    Undo => "undo",
    Redo => "redo",
    Cut => "cut",
    Copy => "copy",
    Braces => "braces",
    Paste => "paste",
    All => "all",
    Search => "search",
    Side => "side",
    Chevrons => "chevrons",
    Chevron => "chevron",
    Insp => "insp",
    Zin => "zin",
    Zout => "zout",
    Full => "full",
    Play => "play",
    Pause => "pause",
    Bell => "bell",
    Par => "par",
    Acc => "acc",
    Chain => "chain",
    Time => "time",
    Halt => "halt",
    Win => "win",
    Diff => "diff",
    Mode => "mode",
    First => "first",
    Again => "again",
    Term => "term",
    Ide => "ide",
    Finder => "finder",
    Trash => "trash",
    Minus => "minus",
    Less => "less",
    Help => "help",
    Guide => "guide",
    Keys => "keys",
    News => "news",
    Push => "push",
    Tag => "tag",
    Lock => "lock",
    Send => "send",
    Moon => "moon",
    Clock => "clock",
    Mail => "mail",
    Doc => "doc",
    Image => "image",
    Warn => "warn",
    Ok => "ok",
    Cube => "cube",
    Robot => "robot",
    User => "user",
    Wifi => "wifi",
    Split => "split",
    Up => "up",
    Down => "down",
    Server => "server",
    Gift => "gift",
    List => "list",
    Later => "later",
    Join => "join",
    Group => "group",
    Info => "info",
    Pen => "pen",
    Size => "size",
    Talk => "talk",
    Spec => "spec",
    Repeat => "repeat",
    Link => "link",
    Sun => "sun",
    Week => "week",
    Left => "left",
    Right => "right",
}

pub fn icon(icon: Icon, size: f32, color: Hsla) -> Svg {
    svg().data(icon.data()).flex_none().size(px(size)).text_color(color)
}

/// Значок, лежащий в наклонной плоскости: `x` и `y` — куда на экране уходит одна точка значка по его осям.
pub fn paint_icon(
    window: &mut Window,
    icon: Icon,
    center: (f32, f32),
    x: (f32, f32),
    y: (f32, f32),
    color: Hsla,
    cx: &App,
) {
    // Рамка всегда одна: картинка значка готовится один раз, а размер и наклон задаёт матрица.
    const BOX: f32 = 24.;
    let scale = window.scale_factor();
    let c = (center.0 * scale, center.1 * scale);
    let matrix = TransformationMatrix {
        rotation_scale: [[x.0, y.0], [x.1, y.1]],
        translation: [c.0 - x.0 * c.0 - y.0 * c.1, c.1 - x.1 * c.0 - y.1 * c.1],
    };
    let bounds =
        Bounds { origin: point(px(center.0 - BOX / 2.), px(center.1 - BOX / 2.)), size: size(px(BOX), px(BOX)) };
    // Не нарисовался значок — в следующем кадре нарисуется снова.
    let _ = window.paint_svg(bounds, format!("icon:{icon:?}").into(), Some(icon.data()), matrix, color, cx);
}
