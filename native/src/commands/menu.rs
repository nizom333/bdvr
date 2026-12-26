//! Строка меню программы из таблицы команд. Системе она отдаётся, только когда в ней что-то стало иначе:
//! GPUI на Mac помнит каждое поставленное меню до конца работы.
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{Action, AnyWindowHandle, App, Global, KeyBinding, KeyBindingContextPredicate, MenuItem, Window};

use super::{Command, Item, MENUS, Now, all, find, run, switch, words};

/// Команда меню по её имени в таблице.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = bdvr, no_json)]
pub struct Run(pub &'static str);

/// Недоступная сейчас. Система Mac сама решает, серая ли строка: есть ли кому её отдать, — а этой некому.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = bdvr, no_json)]
pub struct Off(pub &'static str);

/// Перейти в другой проект.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = bdvr, no_json)]
pub struct Open(pub PathBuf);

#[derive(Clone, PartialEq)]
enum Shown {
    Do { id: &'static str, name: String, ready: bool, on: bool },
    Project { path: PathBuf, name: String, ready: bool, on: bool },
    Sub(&'static str, Vec<Shown>),
    Line,
}

#[derive(Default)]
struct Bar {
    shown: Vec<(&'static str, Vec<Shown>)>,
    /// Последнее нарисованное: активное система называет не всегда.
    last: Option<AnyWindowHandle>,
}

impl Global for Bar {}

/// Ставит строку меню и её клавиши. Зовут один раз, до первого окна.
pub fn install(cx: &mut App) {
    // Нажатия берут сами окна (`pressed`): привязка только показывает клавиши в меню, такого места в окнах нет.
    let nowhere = Rc::new(KeyBindingContextPredicate::Identifier("MenuOnly".into()));
    let mut keys = Vec::new();
    for command in all().filter(|c| c.here() && !c.keys.is_empty()) {
        for action in [Box::new(Run(command.id)) as Box<dyn Action>, Box::new(Off(command.id))] {
            let bound = KeyBinding::load(command.keys, action, Some(nowhere.clone()), false, None, cx);
            keys.push(bound.expect("клавиши таблицы записаны верно"));
        }
    }
    cx.bind_keys(keys);
    // Окно, из которого выбрали в меню, в этот миг занято выбором.
    cx.on_action(|Run(id): &Run, cx| {
        let Some(command) = find(id) else { return };
        cx.defer(move |cx| run(command, acting(cx), cx));
    });
    cx.on_action(|open: &Open, cx| {
        let open = open.clone();
        cx.defer(move |cx| switch(&open, acting(cx), cx));
    });
    let shown = shown(&Now::nowhere(cx));
    cx.set_menus(shown.iter().map(built));
    cx.set_global(Bar { shown, last: None });
}

fn acting(cx: &App) -> Option<AnyWindowHandle> {
    cx.active_window().or_else(|| cx.global::<Bar>().last)
}

/// Каждое окно зовёт это из своего кадра: стало иначе в окне — станет и в меню.
pub(crate) fn watch(window: &Window, cx: &mut App) {
    if !cx.has_global::<Bar>() {
        return;
    }
    let window = window.window_handle();
    cx.defer(move |cx| {
        // Меню — о том окне, с которым работают.
        if cx.active_window().is_some_and(|active| active != window) {
            return;
        }
        let Ok(shown) = window.update(cx, |view, window, cx| shown(&Now::of(&view, window, cx))) else { return };
        let bar = cx.global_mut::<Bar>();
        bar.last = Some(window);
        if bar.shown != shown {
            bar.shown.clone_from(&shown);
            cx.set_menus(shown.iter().map(built));
        }
    });
}

/// Последнее окно закрыто, а программа живёт: в меню остаётся то, чему окно не нужно.
#[cfg(target_os = "macos")]
pub(crate) fn rest(cx: &mut App) {
    if !cx.has_global::<Bar>() || !cx.windows().is_empty() {
        return;
    }
    let shown = shown(&Now::nowhere(cx));
    cx.set_menus(shown.iter().map(built));
    cx.set_global(Bar { shown, last: None });
}

fn shown(now: &Now) -> Vec<(&'static str, Vec<Shown>)> {
    let command = |c: &Command| Shown::Do { id: c.id, name: c.title(now), ready: c.ready(now), on: c.checked(now) };
    let item = |item: &Item| match item {
        Item::Do(c) => c.here().then(|| command(c)),
        Item::Sub(name, commands) => Some(Shown::Sub(name, commands.iter().map(command).collect())),
        Item::Projects => {
            let projects = projects(now);
            (!projects.is_empty()).then_some(Shown::Sub(words::RECENT, projects))
        }
        Item::Line => Some(Shown::Line),
    };
    MENUS.iter().map(|menu| (menu.name, menu.items.iter().filter_map(item).collect())).collect()
}

fn projects(now: &Now) -> Vec<Shown> {
    let Some(state) = now.state().filter(|_| now.root.is_some()) else { return Vec::new() };
    let names = crate::side::names(state.projects());
    let all = state.projects().iter().zip(names);
    all.map(|(project, name)| {
        let on = now.place.is_some_and(|p| p.project == project.path);
        Shown::Project { path: project.path.clone(), name, ready: !now.covered, on }
    })
    .collect()
}

fn built((name, items): &(&'static str, Vec<Shown>)) -> gpui::Menu {
    let item = |name: &String, action: Box<dyn Action>, checked: bool, ready: bool| MenuItem::Action {
        name: name.clone().into(),
        action,
        os_action: None,
        checked,
        disabled: !ready,
    };
    gpui::Menu::new(*name).items(items.iter().map(|shown| match shown {
        Shown::Line => MenuItem::separator(),
        Shown::Sub(name, items) => MenuItem::submenu(built(&(name, items.clone()))),
        Shown::Do { id, name, ready: true, on } => item(name, Box::new(Run(id)), *on, true),
        Shown::Do { id, name, on, .. } => item(name, Box::new(Off(id)), *on, false),
        Shown::Project { path, name, ready: true, on } => item(name, Box::new(Open(path.clone())), *on, true),
        Shown::Project { name, on, .. } => item(name, Box::new(Off(words::RECENT)), *on, false),
    }))
}
