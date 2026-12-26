//! Значки макета: один набор на всё окно, вшиты в программу и красятся своим цветом.
//! Файлы — `assets/icons/`, выгружены из `icons.svg.html`; набор Lucide, лицензия рядом.
use gpui::prelude::*;
use gpui::{Hsla, Svg, px, svg};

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
    Open => "open",
    Recent => "recent",
    X => "x",
    Save => "save",
    Print => "print",
    Undo => "undo",
    Redo => "redo",
    Cut => "cut",
    Copy => "copy",
    Paste => "paste",
    All => "all",
    Search => "search",
    Side => "side",
    Chevrons => "chevrons",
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
}

pub fn icon(icon: Icon, size: f32, color: Hsla) -> Svg {
    svg().data(icon.data()).flex_none().size(px(size)).text_color(color)
}
