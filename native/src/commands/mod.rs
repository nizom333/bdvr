//! Команды окна: каждая описана один раз (`table.rs`) — название, клавиши, когда доступна и что делает.
//! Отсюда их берут строка меню, клавиши всех окон и окно «Сочетания клавиш».
mod menu;
mod now;
mod table;
pub(crate) mod undo;
pub(crate) mod words;

use bdvr_desk::act::Act;
use gpui::{AnyWindowHandle, App, ClipboardItem, Context, Keystroke, Window};

#[cfg(target_os = "macos")]
pub(crate) use menu::rest;
pub(crate) use menu::watch;
pub use menu::{Off, Open, Run, install};
pub use now::Now;
pub use table::MENUS;

use crate::app::Root;
use crate::parts::Shared;
use crate::state::Switch;

/// Меню строки: команды в том порядке, в каком стоят.
pub struct Menu {
    pub name: &'static str,
    pub items: &'static [Item],
}

pub enum Item {
    Do(Command),
    Sub(&'static str, &'static [Command]),
    /// Проекты, между которыми переходят: их список знает только состояние.
    Projects,
    Line,
}

pub struct Command {
    pub id: &'static str,
    /// Название в списке клавиш; в меню оно может следовать состоянию.
    pub name: &'static str,
    /// Как в настройках клавиш GPUI; пусто — без клавиш. `secondary` — это ⌘, на Windows Ctrl.
    pub keys: &'static str,
    does: Does,
    /// Есть только на Mac: на Windows этим занята сама система.
    mac: bool,
    named: Option<fn(&Now) -> String>,
    when: Option<fn(&Now) -> bool>,
    on: Option<fn(&Now) -> bool>,
    place: Option<Show>,
}

/// Открывает место, где у команды есть кнопка.
pub(crate) type Show = fn(&mut Root, &mut Window, &mut Context<Root>);

/// Что делает команда — и чего ей для этого нужно: пока поверх окна лист или меню, доступно только первое.
pub(crate) enum Does {
    /// Отвечает и без окна; отдаёт окно, из которого просят, а нет его — главное.
    App(fn(Option<&Shared>, &mut App)),
    Window(fn(&mut Window, &mut App)),
    /// Главное окно и отдельные окна задач.
    Shared(fn(&Shared, &mut App)),
    Root(fn(&mut Root, &mut Window, &mut Context<Root>)),
    /// Поручение о выбранном; `None` — сейчас его не дать.
    Act(fn(&Now) -> Option<Act>),
    /// В буфер обмена; `None` — копировать нечего.
    Copy(fn(&Now) -> Option<String>),
    /// Правка текста: её делает само поле по своим клавишам.
    Type,
    /// В поле правит текст, вне поля — отменяет (`true` — повторяет) сделанное в окне.
    Undo(bool),
}

impl Command {
    const fn new(id: &'static str, name: &'static str, keys: &'static str, does: Does) -> Self {
        Self { id, name, keys, does, mac: false, named: None, when: None, on: None, place: None }
    }

    const fn mac(mut self) -> Self {
        self.mac = true;
        self
    }

    const fn named(mut self, named: fn(&Now) -> String) -> Self {
        self.named = Some(named);
        self
    }

    const fn when(mut self, when: fn(&Now) -> bool) -> Self {
        self.when = Some(when);
        self
    }

    /// С галочкой, когда выбрано.
    const fn on(mut self, on: fn(&Now) -> bool) -> Self {
        self.on = Some(on);
        self
    }

    /// Сделанное не вернуть: из поиска она не выполняется, а открывает своё место.
    const fn lasting(mut self, place: Show) -> Self {
        self.place = Some(place);
        self
    }

    pub(crate) fn place(&self) -> Option<Show> {
        self.place
    }

    /// Правка текста: её делает само поле.
    pub(crate) fn typed(&self) -> bool {
        matches!(self.does, Does::Type)
    }

    /// Клавиши команды, как их пишут в меню.
    pub(crate) fn shortcut(&self, now: &Now) -> String {
        let mac = cfg!(target_os = "macos");
        self.stroke(now.cx).map(|stroke| crate::keys::words::keys(&stroke, mac)).unwrap_or_default()
    }

    /// Есть ли она в этой системе.
    pub fn here(&self) -> bool {
        !self.mac || cfg!(target_os = "macos")
    }

    /// Как она называется сейчас.
    pub fn title(&self, now: &Now) -> String {
        self.named.map_or_else(|| self.name.to_owned(), |named| named(now))
    }

    /// Доступна ли сейчас.
    pub fn ready(&self, now: &Now) -> bool {
        let there = match self.does {
            Does::App(_) => true,
            Does::Window(_) => now.window,
            Does::Shared(_) => now.shared.is_some() && !now.covered,
            Does::Root(_) => now.root.is_some() && !now.covered,
            Does::Act(act) => !now.covered && !now.seeing() && act(now).is_some(),
            Does::Copy(what) => !now.covered && what(now).is_some(),
            Does::Type => now.window,
            Does::Undo(again) => now.field || (!now.covered && !now.seeing() && now.undone(again).is_some()),
        };
        self.here() && there && self.when.is_none_or(|when| when(now))
    }

    pub fn checked(&self, now: &Now) -> bool {
        self.on.is_some_and(|on| on(now))
    }

    pub(crate) fn stroke(&self, cx: &App) -> Option<Keystroke> {
        let parsed = Keystroke::parse_with_os(self.keys, cx.platform_info().os);
        (!self.keys.is_empty()).then(|| parsed.expect("клавиши таблицы записаны верно"))
    }
}

/// Все команды таблицы подряд, вместе с вложенными.
pub fn all() -> impl Iterator<Item = &'static Command> {
    MENUS.iter().flat_map(|menu| menu.items).flat_map(|item| match item {
        Item::Do(command) => std::slice::from_ref(command),
        Item::Sub(_, commands) => commands,
        Item::Projects | Item::Line => &[],
    })
}

pub fn find(id: &str) -> Option<&'static Command> {
    all().find(|command| command.id == id)
}

/// Доступная сейчас команда на этих клавишах. Правку текста берёт поле: сюда её клавиши доходят только мимо него.
pub(crate) fn pressed(key: &Keystroke, now: &Now) -> Option<&'static Command> {
    let same = |want: Keystroke| {
        let (a, b) = (want.modifiers, key.modifiers);
        want.key == key.key && (a.control, a.alt, a.shift, a.platform) == (b.control, b.alt, b.shift, b.platform)
    };
    let typed = |c: &Command| matches!(c.does, Does::Type) || (now.field && matches!(c.does, Does::Undo(_)));
    all().find(|c| c.here() && !typed(c) && c.stroke(now.cx).is_some_and(same)).filter(|c| c.ready(now))
}

/// Делает нажатое. Окно в этот миг занято нажатием, поэтому сразу после него; меню того же нажатия уже не увидит.
pub(crate) fn start(command: &'static Command, window: &Window, cx: &mut App) {
    cx.stop_propagation();
    let window = window.window_handle();
    cx.defer(move |cx| run(command, Some(window), cx));
}

/// Делает команду в окне `at`, если она там ещё доступна.
pub(crate) fn run(command: &'static Command, at: Option<AnyWindowHandle>, cx: &mut App) {
    let done = at.map(|at| at.update(cx, |view, window, cx| within(command, &view, window, cx)));
    // Окна нет — остаётся то, чему оно не нужно.
    if !matches!(done, Some(Ok(())))
        && let Does::App(does) = command.does
        && command.ready(&Now::nowhere(cx))
    {
        does(owner(cx).as_ref(), cx);
    }
}

/// Чей проект и какая тема у окна, где своих нет: главного, а без него — отдельного.
pub(crate) fn owner(cx: &App) -> Option<Shared> {
    let windows = cx.windows();
    let main = windows.iter().filter_map(|w| Some(w.downcast::<Root>()?.read(cx).ok()?.shared().clone())).next();
    main.or_else(|| crate::popped::windows(cx).iter().find_map(|w| Some(w.read(cx).ok()?.shared().clone())))
}

fn within(command: &'static Command, view: &gpui::AnyView, window: &mut Window, cx: &mut App) {
    let now = Now::of(view, window, cx);
    if !command.ready(&now) {
        return;
    }
    let (field, shared, place) = (now.field, now.shared.cloned(), now.place.cloned());
    match command.does {
        Does::App(does) => does(shared.or_else(|| owner(cx)).as_ref(), cx),
        Does::Window(does) => does(window, cx),
        Does::Shared(does) => shared.iter().for_each(|shared| does(shared, cx)),
        Does::Root(does) => {
            if let Ok(root) = view.clone().downcast::<Root>() {
                root.update(cx, |root, cx| does(root, window, cx));
            }
        }
        Does::Act(act) => {
            if let (Some(act), Some(shared)) = (act(&now), shared) {
                shared.state.update(cx, |state, cx| state.ask(act, cx));
            }
        }
        Does::Copy(what) => {
            if let Some(what) = what(&now) {
                cx.write_to_clipboard(ClipboardItem::new_string(what));
            }
        }
        Does::Undo(again) if !field => {
            place.into_iter().for_each(|place| undo::step(place, again, window.window_handle(), cx));
        }
        Does::Type | Does::Undo(_) => {
            if let Some(key) = command.stroke(cx) {
                window.dispatch_keystroke(key, cx);
            }
        }
    }
}

/// Другой проект из меню — в главном окне.
fn switch(to: &Open, at: Option<AnyWindowHandle>, cx: &mut App) {
    let Some(at) = at else { return };
    let _ = at.update(cx, |view, window, cx| {
        let now = Now::of(&view, window, cx);
        let other = now.place.is_none_or(|p| p.project != to.0);
        if let Some(shared) = now.shared.filter(|_| now.root.is_some() && !now.covered && other).cloned() {
            shared.state.update(cx, |_, cx| cx.emit(Switch(to.0.clone())));
        }
    });
}
