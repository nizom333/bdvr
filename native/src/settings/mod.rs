//! Окно настроек. Раздел — это данные: какие ключи, чем их меняют и какими словами о них говорят (`order.rs`);
//! строки, поиск, пояснение внизу и запись у всех разделов общие.
mod accounts;
mod cards;
mod checks;
mod clean;
mod code;
mod controls;
mod edit;
mod file;
mod find;
mod foot;
mod frame;
mod hotkeys;
mod index;
mod json;
mod keys;
mod lists;
mod loaded;
mod money;
mod nav;
mod notify;
mod order;
mod project;
mod rail;
mod review;
mod rows;
mod seen;
mod session;
mod start;
mod step;
mod table;
mod term;
mod text;
mod turn;
mod typing;
mod usage;
mod week;
mod window;
pub(crate) mod words;

use gpui::prelude::*;
use gpui::{App, Bounds, Entity, Global, TitlebarOptions, WindowBounds, WindowHandle, WindowOptions, point, px, size};

pub use frame::Settings;

use crate::parts::Icon;
use crate::state::State;

pub use bdvr_desk::settings::List;

/// Раздел настроек. Новый — свой файл рядом с `order.rs` и строка в `SECTIONS`.
#[derive(Debug)]
pub struct Section {
    pub name: &'static str,
    pub about: &'static str,
    pub glyph: Icon,
    pub side: Side,
    pub groups: &'static [Group],
}

/// Где раздел стоит в списке слева.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    /// Шаг пути задачи, который делает программа: чёрная плитка.
    Program,
    /// Шаг, который делает агент: синяя.
    Agent,
    /// Под чертой, вне пути.
    Around,
}

#[derive(Debug)]
pub struct Group {
    /// Пусто — без заголовка.
    pub title: &'static str,
    pub view: View,
    pub rows: &'static [Row],
}

/// Чем нарисована часть раздела.
#[derive(Clone, Copy, Debug)]
pub enum View {
    Rows,
    /// Строки по три на сложность, в порядке столбцов таблицы.
    Table(&'static [Tier]),
    /// Замер начала сессии; строк у него нет.
    Start,
    /// Списки из файлов проекта; они не настройки, и строк у них нет.
    Lists(&'static [List]),
    /// `.bdvr/check` и его запуск; строк у них нет.
    Check,
    /// Полоса недели с чертой остановки; строка — черта.
    Week,
    /// Аккаунты карточками; строка — выбор аккаунта очереди.
    Accounts,
    /// Строки, а под ними образец уведомления и проверочное.
    Notify,
    /// Темы образцами и вид экрана; строка — тема.
    Themes,
    /// Клавиши по две в ряд.
    Keys,
    /// Расписания проекта из его доски, под ними строки.
    Schedule,
    Project,
    File,
}

/// Название строки таблицы.
#[derive(Debug)]
pub struct Tier {
    pub level: bdvr::rate::Level,
    pub name: &'static str,
    pub hint: &'static str,
}

#[derive(Debug)]
pub struct Row {
    pub key: &'static str,
    pub title: &'static str,
    pub hint: &'static str,
    /// Пояснение внизу окна.
    pub why: &'static str,
    pub when: When,
    pub glyph: Icon,
    pub control: Control,
}

/// Чем меняют значение. Границы и список слов берутся из самой настройки (`bdvr::settings`).
#[derive(Clone, Copy, Debug)]
pub enum Control {
    Switch,
    /// Все значения рядом: само значение и как его назвать.
    Segments(&'static [(&'static str, &'static str)]),
    /// Выбор из списка; названия — только тем словам, что сами непонятны.
    Select(&'static [(&'static str, &'static str)]),
    /// Тот же выбор, а рядом со значением — пять черт его силы.
    Effort(&'static [(&'static str, &'static str)]),
    /// Значение, название и пояснение: карточки под строкой.
    Cards(&'static [(&'static str, &'static str, &'static str)]),
    /// Число с «−» и «+»: на сколько шаг, с чего начать незаданное и в чём считают.
    Step {
        by: u32,
        from: u32,
        unit: &'static str,
        /// Слово незаданного; с ним «−» доходит и до него.
        unset: &'static str,
    },
    /// Строка текста; слова — подсказка в пустом поле.
    Text(&'static str),
    /// Список слов через запятую: каждое убирают отдельно.
    Words(&'static str),
    /// Один из названных аккаунтов.
    Account,
    /// Клавиша действия: меняется нажатием новой.
    Key,
    /// Раз в сколько эпиков; ноль — никогда.
    Every,
}

/// Когда изменённое начинает действовать.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum When {
    Now,
    /// Со следующего запуска очереди.
    Run,
    /// Идущая очередь возьмёт по `bdvr resume`.
    Resume,
    Clean,
}

/// Разделы, которые уже есть: остальных в окне не видно.
pub static SECTIONS: &[Section] = &[
    order::SECTION,
    session::SECTION,
    code::SECTION,
    checks::SECTION,
    review::SECTION,
    money::SECTION,
    accounts::SECTION,
    notify::SECTION,
    term::SECTION,
    window::SECTION,
    clean::SECTION,
    project::SECTION,
    file::SECTION,
];

#[derive(Default)]
struct Opened {
    /// `Some(None)` — ещё открывается.
    window: Option<Option<WindowHandle<Settings>>>,
    /// Строка, на которую встать, когда окно будет.
    row: Option<&'static str>,
}

impl Global for Opened {}

/// Открывает окно настроек проекта, на который смотрит `from`; открытое выводит вперёд.
pub fn open(from: &Entity<State>, dark: Option<bool>, cx: &mut App) {
    open_with(from, dark, SECTIONS, cx);
}

/// Открывает его на строке этого ключа.
pub(crate) fn open_at(from: &Entity<State>, dark: Option<bool>, key: &'static str, cx: &mut App) {
    cx.default_global::<Opened>().row = Some(key);
    open(from, dark, cx);
}

/// Встаёт на строку, которую просили.
fn land(settings: &mut Settings, cx: &mut gpui::Context<Settings>) {
    let Some(key) = cx.default_global::<Opened>().row.take() else { return };
    let holds = |s: &&Section| s.groups.iter().flat_map(|g| g.rows).any(|r| r.key == key);
    if let Some(at) = settings.sections.iter().position(|s| holds(&s)) {
        settings.keyboard.land.set(true);
        settings.go(at, Some(key), cx);
    }
}

/// То же со своими разделами — для тестов.
pub fn open_with(from: &Entity<State>, dark: Option<bool>, sections: &'static [Section], cx: &mut App) {
    let from = from.clone();
    // Просящее окно в этот миг занято своим нажатием.
    cx.defer(move |cx| show(&from, dark, sections, cx));
}

/// Открытое окно настроек.
pub fn window(cx: &mut App) -> Option<WindowHandle<Settings>> {
    let window = cx.default_global::<Opened>().window.flatten()?;
    cx.windows().contains(&window.into()).then_some(window)
}

fn show(from: &Entity<State>, dark: Option<bool>, sections: &'static [Section], cx: &mut App) {
    // Без проекта нет и дома, чьи файлы читать.
    if from.read(cx).place().is_none() {
        return;
    }
    match cx.default_global::<Opened>().window {
        Some(None) => return,
        Some(Some(window)) => {
            let shown = window.update(cx, |settings, window, cx| {
                settings.follow(from, cx);
                land(settings, cx);
                crate::parts::raise(window, cx);
            });
            if shown.is_ok() {
                return;
            }
        }
        None => {}
    }
    cx.default_global::<Opened>().window = Some(None);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(900.), px(640.)), cx))),
        window_min_size: Some(size(px(760.), px(480.))),
        titlebar: Some(TitlebarOptions {
            title: Some(words::WINDOW.into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(15.), px(16.))),
        }),
        ..Default::default()
    };
    let from = from.clone();
    let opened =
        cx.open_window(options, move |window, cx| cx.new(|cx| Settings::new(&from, dark, sections, window, cx)));
    cx.spawn(async move |cx| {
        let opened = opened.await;
        cx.update(|cx| {
            cx.default_global::<Opened>().window = match opened {
                Ok(window) => {
                    let _ = window.update(cx, |settings, _, cx| land(settings, cx));
                    Some(Some(window))
                }
                Err(e) => {
                    eprintln!("окно настроек не открылось: {e:#}");
                    None
                }
            };
        });
    })
    .detach();
}
