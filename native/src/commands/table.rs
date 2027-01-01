//! Таблица команд в порядке строки меню. Команды без готовой функции здесь нет; новая — это одна запись.
use bdvr_desk::act::{Act, Way};
use gpui::{App, Window};

use super::Does::{Act as Ask, App as Whole, Copy, Root as Main, Shared as Task, Type, Undo, Window as Any};
use super::Item::{Do, Line, Projects, Sub};
use super::{Command, Menu, Now, words};
use crate::app::Root;
use crate::parts::Shared;
use crate::popped::Kind;
use crate::settings::Settings;
use crate::state::{Call, Pane, Room, State};
use crate::tasks::By;

const fn new(id: &'static str, name: &'static str, keys: &'static str, does: super::Does) -> Command {
    Command::new(id, name, keys, does)
}

fn settings(from: Option<&Shared>, cx: &mut App) {
    if let Some(shared) = from {
        crate::settings::open(&shared.state, shared.dark, cx);
    }
}

/// Настройки сначала записывают набранное.
fn close(window: &mut Window, cx: &mut App) {
    match window.root::<Settings>().flatten() {
        Some(settings) => settings.update(cx, |settings, cx| settings.close(window, cx)),
        None => window.remove_window(),
    }
}

fn popout(shared: &Shared, kind: Kind, cx: &mut App) {
    shared.state.update(cx, |state, cx| {
        if let Some(id) = state.row().map(|r| r.id.clone()) {
            state.popout(&id, kind, cx);
        }
    });
}

fn copy_command(shared: &Shared, cx: &mut App) {
    shared.state.update(cx, |state, cx| {
        if let Some(session) = state.row().and_then(|r| r.session.clone()) {
            state.copy_session(session, cx);
        }
    });
}

fn call(shared: &Shared, call: Call, cx: &mut App) {
    shared.state.update(cx, |state, cx| state.call(call, cx));
}

/// Звать меня можно просить только идущую очередь.
fn running(now: &Now) -> bool {
    !now.seeing() && now.is(|s| s.view().is_some_and(|v| v.running))
}

fn browsing(now: &Now) -> bool {
    now.room() == Some(Room::Tasks)
}

fn mode(now: &Now, act: fn(Vec<String>) -> Act) -> Option<Act> {
    now.each(Now::open, act)
}

const PAUSE: &str = "Поставить на паузу";
const SIDE: &str = "Скрыть боковую панель";
const INSPECTOR: &str = "Скрыть инспектор";

fn session(now: &Now) -> Option<String> {
    now.row()?.session.clone()
}

fn level(state: &State, call: Call) -> bool {
    state.view().is_some() && state.called() == call
}

fn branch(now: &Now) -> Option<String> {
    let (row, card) = (now.row()?, now.state()?.card()?);
    Some(card.changes.as_ref().filter(|_| card.id == row.id)?.branch.clone())
}

pub static MENUS: &[Menu] = &[
    Menu {
        name: "bdvr",
        items: &[
            Do(new("settings", "Настройки…", "secondary-,", Whole(settings))
                .when(|n| n.shared.is_some() || super::owner(n.cx).is_some())),
            Line,
            Do(new("hide", "Скрыть bdvr", "cmd-h", Whole(|_, cx| cx.hide())).mac()),
            Do(new("hide-others", "Скрыть остальные", "alt-cmd-h", Whole(|_, cx| cx.hide_other_apps())).mac()),
            Do(new("show-all", "Показать все", "", Whole(|_, cx| cx.unhide_other_apps())).mac()),
            Line,
            Do(new("quit", "Завершить bdvr", "secondary-q", Whole(|_, cx| cx.quit()))),
        ],
    },
    Menu {
        name: "Файл",
        items: &[
            Do(new("new", "Новая задача…", "secondary-n", Main(Root::write))),
            Do(new("bug", "Срочный баг…", "secondary-shift-n", Main(Root::write_bug))),
            Do(new("quick", "Быстрая задача…", "ctrl-alt-space", Whole(|_, cx| crate::quick::call(cx)))),
            Line,
            Projects,
            Line,
            Do(new("close", "Закрыть окно", "secondary-w", Any(close)).when(|n| !n.covered)),
        ],
    },
    Menu {
        name: "Правка",
        items: &[
            Do(new("undo", words::UNDO, "secondary-z", Undo(false))
                .named(|n| n.undone(false).filter(|_| !n.field).map_or(words::UNDO.into(), |w| words::undo(&w)))),
            Do(new("redo", words::REDO, "secondary-shift-z", Undo(true))
                .named(|n| n.undone(true).filter(|_| !n.field).map_or(words::REDO.into(), |w| words::redo(&w)))),
            Line,
            Do(new("cut", "Вырезать", "secondary-x", Type).when(|n| n.field)),
            Do(new("copy", "Скопировать", "secondary-c", Type).when(|n| n.text())),
            Do(new(
                "copy-number",
                "Скопировать номер задачи",
                "secondary-shift-c",
                Copy(|n| Some(n.row()?.id.clone())),
            )),
            Do(new("copy-command", "Скопировать команду сессии", "secondary-alt-c", Task(copy_command))
                .when(|n| session(n).is_some())),
            Do(new("paste", "Вставить", "secondary-v", Type).when(|n| n.text())),
            Do(new("all", "Выбрать все", "secondary-a", Type)
                .when(|n| n.field || (!n.covered && n.room() == Some(Room::Tasks)))),
            Line,
            Do(new(crate::find::COMMAND, "Найти или выполнить…", "secondary-k", Main(Root::find_anything))),
            Do(new("find", "Найти…", "secondary-f", Main(Root::find))),
        ],
    },
    Menu {
        name: "Вид",
        items: &[
            Do(new("queue", "Очередь", "", Main(|r, _, cx| r.change(cx, |s| s.go_to(Room::Queue))))
                .on(|n| n.room() == Some(Room::Queue))),
            Do(new("tasks", "Задачи", "", Main(|r, _, cx| r.change(cx, |s| s.go_to(Room::Tasks))))
                .on(|n| n.room() == Some(Room::Tasks))),
            Do(new("digest", "Итоги", "", Main(|r, _, cx| r.change(cx, |s| s.go_to(Room::Digest))))
                .on(|n| n.room() == Some(Room::Digest))),
            Do(new("clean", "Уборка", "", Main(|r, _, cx| r.change(cx, |s| s.go_to(Room::Clean))))
                .on(|n| n.room() == Some(Room::Clean))),
            Do(new("automation", "Автоматика", "", Main(|r, _, cx| r.change(cx, |s| s.go_to(Room::Auto))))
                .on(|n| n.room() == Some(Room::Auto))),
            Line,
            Sub(
                "Показать очередь",
                &[
                    new("scheme", "Схема", "secondary-1", Main(|r, _, cx| r.change(cx, |s| s.open(Pane::Scheme))))
                        .on(|n| n.pane(Pane::Scheme)),
                    new("kanban", "Канбан", "secondary-2", Main(|r, _, cx| r.change(cx, |s| s.open(Pane::Kanban))))
                        .on(|n| n.pane(Pane::Kanban)),
                    new("list", "Список", "secondary-3", Main(|r, _, cx| r.change(cx, |s| s.open(Pane::List))))
                        .on(|n| n.pane(Pane::List)),
                ],
            ),
            Sub(
                "Разложить задачи",
                &[
                    new("by-state", "По состоянию", "", Main(|r, _, cx| r.arrange(By::State, cx)))
                        .when(browsing)
                        .on(|n| n.by(By::State)),
                    new("by-epic", "По эпикам", "", Main(|r, _, cx| r.arrange(By::Epic, cx)))
                        .when(browsing)
                        .on(|n| n.by(By::Epic)),
                    new("by-group", "По группам", "", Main(|r, _, cx| r.arrange(By::Group, cx)))
                        .when(browsing)
                        .on(|n| n.by(By::Group)),
                ],
            ),
            Line,
            Do(new("back", "Назад", "secondary-[", Main(|r, _, cx| r.change(cx, State::back)))
                .when(|n| n.is(State::can_back))),
            Do(new("forward", "Вперёд", "secondary-]", Main(|r, _, cx| r.change(cx, State::forward)))
                .when(|n| n.is(State::can_forward))),
            Line,
            Do(new("side", SIDE, "ctrl-secondary-s", Main(Root::toggle_side)).named(|n| {
                if n.root_is(Root::compact) { "Показать боковую панель" } else { SIDE }.into()
            })),
            Do(new("inspector", INSPECTOR, "secondary-alt-i", Main(Root::toggle_inspector))
                .when(|n| n.is(State::inspectable))
                .named(|n| {
                    if n.root_is(|r, _| r.inspected()) { INSPECTOR } else { "Показать инспектор" }.into()
                })),
            Line,
            Do(new("full", "На весь экран", "ctrl-cmd-f", Any(|w, _| w.toggle_fullscreen())).mac()),
        ],
    },
    Menu {
        name: "Очередь",
        items: &[
            Do(new("tour", "Показать путь", "", Task(crate::tour::start)).when(|n| n.is(State::can_tour))),
            Do(new("start", "Начать очередь…", "secondary-r", Main(|r, _, cx| r.change(cx, |s| s.go_to(Room::Start))))
                .when(|n| n.is(|s| s.nearest().is_some()))),
            Do(new("pause", PAUSE, "secondary-.", Task(|s, cx| s.state.update(cx, |s, cx| s.pause(!s.paused(), cx))))
                .when(|n| !n.seeing() && n.is(State::pausable))
                .named(|n| if n.is(State::paused) { "Продолжить" } else { PAUSE }.into())),
            Line,
            Sub(
                "Звать меня",
                &[
                    new("trouble", "Только в беде", "", Task(|s, cx| call(s, Call::Trouble, cx)))
                        .when(running)
                        .on(|n| n.is(|s| level(s, Call::Trouble))),
                    new("important", "На важном", "", Task(|s, cx| call(s, Call::Important, cx)))
                        .when(running)
                        .on(|n| n.is(|s| level(s, Call::Important))),
                    new("always", "На каждом шаге", "", Task(|s, cx| call(s, Call::Always, cx)))
                        .when(running)
                        .on(|n| n.is(|s| level(s, Call::Always))),
                ],
            ),
            Do(new("chain", "Самой начинать следующий эпик", "", Main(Root::toggle_chain))
                .when(|n| !n.seeing() && n.is(|s| s.view().is_some_and(|v| !v.next.is_empty())))
                .on(|n| n.root_is(Root::chained))),
        ],
    },
    Menu {
        name: "Задача",
        items: &[
            Do(new("window", "Открыть в отдельном окне", "secondary-enter", Task(|s, cx| popout(s, Kind::Task, cx)))
                .when(|n| n.queued() && n.kind != Some(Kind::Task))),
            Do(new("changes", "Посмотреть изменения", "secondary-y", Main(Root::read))
                .when(|n| n.root_is(Root::readable))),
            Line,
            Sub(
                "Режим",
                &[
                    new("rule", "По правилу", "", Ask(|n| mode(n, |issues| Act::Mode { issues, mode: Way::Rule })))
                        .on(|n| n.way(Way::Rule)),
                    new("auto", "Сама", "", Ask(|n| mode(n, |issues| Act::Mode { issues, mode: Way::Auto })))
                        .on(|n| n.way(Way::Auto)),
                    new("stop", "С остановкой", "", Ask(|n| mode(n, |issues| Act::Mode { issues, mode: Way::Stop })))
                        .on(|n| n.way(Way::Stop)),
                    new("step", "По шагам", "", Ask(|n| mode(n, |issues| Act::Mode { issues, mode: Way::Step })))
                        .on(|n| n.way(Way::Step)),
                    new("mine", "Делаю сам", "", Ask(|n| mode(n, |issues| Act::Mode { issues, mode: Way::Mine })))
                        .on(|n| n.way(Way::Mine)),
                ],
            ),
            Line,
            Do(new(
                "first",
                "Взять следующей",
                "secondary-alt-up",
                Ask(|n| n.each(Now::open, |issues| Act::First { issues })),
            )
            .lasting(Root::show_first)),
            Do(new(
                "retry",
                "Начать заново",
                "",
                Ask(|n| n.row().and_then(|r| Some(Act::Retry { issue: r.id.clone(), since: r.retry? }))),
            )
            .lasting(Root::show_retry)),
            Line,
            Do(new("session", "Открыть сессию агента", "secondary-t", Main(Root::toggle_session))
                .when(|n| n.root_is(Root::sessioned))
                .named(|n| {
                    let here = n.room() == Some(Room::Session);
                    if here {
                        "Закрыть сессию агента"
                    } else {
                        "Открыть сессию агента"
                    }
                    .into()
                })),
            Do(new(
                "session-window",
                "Сессия в отдельном окне",
                "secondary-shift-t",
                Task(|s, cx| popout(s, Kind::Session, cx)),
            )
            .when(|n| n.queued() && session(n).is_some() && n.kind != Some(Kind::Session))),
            Do(new("session-full", "Сессия на весь экран", "secondary-shift-enter", Main(Root::widen_session))
                .when(|n| n.room() == Some(Room::Session))
                .on(|n| n.root_is(|r, cx| r.session().read(cx).full()))),
            Line,
            Do(new(
                "defer",
                "Убрать из очереди",
                "secondary-backspace",
                Ask(|n| n.each(|r| r.defer, |issues| Act::Defer { issues })),
            )
            .named(|n| if n.queued() { "Убрать из очереди" } else { "Отложить" }.into())),
        ],
    },
    Menu { name: "Git", items: &[Do(new("branch", "Скопировать имя ветки", "", Copy(branch)))] },
    Menu {
        name: "Окно",
        items: &[
            Do(new("minimize", "Свернуть", "secondary-m", Any(|w, _| w.minimize_window()))),
            Do(new("zoom", "Изменить масштаб", "", Any(|w, _| w.zoom_window()))),
        ],
    },
    Menu {
        name: "Справка",
        items: &[
            Do(new("guide", "Где что находится", "", Main(Root::guide_me))),
            Do(new("welcome", "Показать первый запуск", "", Task(crate::first::ask))),
            Do(new("keys", "Сочетания клавиш", "secondary-/", Whole(crate::keys::ask))),
        ],
    },
];
