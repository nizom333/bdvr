//! Задача и её сессия отдельными окнами. У окна своё состояние — выбрана всегда одна задача, — а проект читается
//! один раз на все окна: `feed::Sources`.
mod session;
mod task;
mod window;
mod words;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use bdvr::view::{Card, View};
use gpui::prelude::*;
use gpui::{
    AnyWindowHandle, App, Bounds, Entity, Global, Task, TitlebarOptions, WindowBounds, WindowHandle, WindowOptions,
    point, px, size,
};
use jiff::Timestamp;

use crate::app::Root;
use crate::feed;
use crate::parts::Shared;
use crate::session::Source;
use crate::state::{Place, State, Switch};

pub use task::TaskView;
pub use window::Popped;

/// Что показывает отдельное окно.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    Task,
    Session,
}

/// Человек просит отдельное окно задачи.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Popout(pub String, pub Kind);

/// Как открыть главное окно заново, когда его закрыли.
pub type Reopen = Rc<dyn Fn(&Path, &mut App) -> Task<anyhow::Result<WindowHandle<Root>>>>;

/// Проект, задача и что показано: второе такое же окно не заводится.
type Key = (PathBuf, String, Kind);

#[derive(Default)]
struct Windows {
    /// `None` — читать проект некому: окно живёт тем, что взяло у открывшего.
    sources: Option<Arc<feed::Sources>>,
    reopen: Option<Reopen>,
    /// Главное окно ещё открывается: вторая просьба не заводит второго.
    opening: bool,
    /// `None` — окно ещё открывается.
    open: HashMap<Key, Option<WindowHandle<Popped>>>,
}

impl Global for Windows {}

/// Отдельные окна читают те же проекты, что главное, и умеют открыть его заново.
pub fn share(sources: Arc<feed::Sources>, reopen: Reopen, cx: &mut App) {
    let windows = cx.default_global::<Windows>();
    (windows.sources, windows.reopen) = (Some(sources), Some(reopen));
}

/// Поднимает главное окно на проекте `project`, закрытое открывает заново; `after` — что в нём показать.
pub(crate) fn front(project: Option<PathBuf>, after: impl FnOnce(&mut State) + 'static, cx: &mut App) {
    cx.defer(move |cx| {
        if let Some(main) = cx.windows().into_iter().find_map(|w| w.downcast::<Root>()) {
            return show(main, project, after, cx);
        }
        let windows = cx.default_global::<Windows>();
        let (Some(reopen), Some(project), false) = (windows.reopen.clone(), project, windows.opening) else { return };
        windows.opening = true;
        let opened = reopen(&project, cx);
        cx.spawn(async move |cx| {
            let opened = opened.await;
            cx.update(|cx| {
                cx.default_global::<Windows>().opening = false;
                match opened {
                    Ok(main) => show(main, None, after, cx),
                    Err(e) => eprintln!("окно не открылось: {e:#}"),
                }
            });
        })
        .detach();
    });
}

/// Главное окно с другим проектом сначала переходит в него.
fn show(main: WindowHandle<Root>, project: Option<PathBuf>, after: impl FnOnce(&mut State) + 'static, cx: &mut App) {
    let Ok(state) = main.update(cx, |root, window, cx| {
        crate::parts::raise(window, cx);
        root.shared().state.clone()
    }) else {
        return;
    };
    let shown = state.read(cx).place().map(|p| p.project.clone());
    if let Some(project) = project.filter(|p| shown.as_ref() != Some(p)) {
        state.update(cx, |_, cx| cx.emit(Switch(project)));
    }
    // После смены проекта: она забывает выбранное.
    cx.defer(move |cx| {
        state.update(cx, |state, cx| {
            after(state);
            cx.notify();
        });
    });
}

/// Открывает окна, о которых просят части этого окна.
pub(crate) fn listen(shared: &Shared, cx: &mut App) {
    let dark = shared.dark;
    cx.subscribe(&shared.state, move |from, Popout(id, kind): &Popout, cx| {
        let (id, kind) = (id.clone(), *kind);
        // Просящее окно в этот миг занято своим нажатием.
        cx.defer(move |cx| open(&from, id, kind, dark, cx));
    })
    .detach();
}

/// Что новое окно берёт у того, откуда его открыли: до первого своего снимка оно не пустое.
struct Seed {
    id: String,
    kind: Kind,
    dark: Option<bool>,
    place: Option<Place>,
    clock: Option<Timestamp>,
    view: Option<View>,
    card: Option<Card>,
    terminals: Option<Arc<dyn Source>>,
}

fn open(from: &Entity<State>, id: String, kind: Kind, dark: Option<bool>, cx: &mut App) {
    let state = from.read(cx);
    let seed = Seed {
        id,
        kind,
        dark,
        place: state.place().cloned(),
        clock: state.clock(),
        view: state.real().cloned(),
        card: None,
        terminals: state.terminals_given(),
    };
    let seed = Seed { card: state.known(&seed.id).cloned(), ..seed };
    let key: Key = (seed.place.as_ref().map(|p| p.project.clone()).unwrap_or_default(), seed.id.clone(), kind);
    match cx.default_global::<Windows>().open.get(&key).copied() {
        Some(None) => return,
        // Уже открытое выходит вперёд; закрытое на это не отзывается.
        Some(Some(window)) if window.update(cx, |_, window, cx| crate::parts::raise(window, cx)).is_ok() => return,
        _ => {}
    }
    cx.default_global::<Windows>().open.insert(key.clone(), None);
    let tall = match kind {
        Kind::Task => 620.,
        Kind::Session => 560.,
    };
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(820.), px(tall)), cx))),
        window_min_size: Some(size(px(560.), px(360.))),
        titlebar: Some(TitlebarOptions {
            title: Some("bdvr".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(15.), px(16.))),
        }),
        ..Default::default()
    };
    let opened = cx.open_window(options, move |window, cx| cx.new(|cx| Popped::new(seed, window, cx)));
    cx.spawn(async move |cx| {
        let opened = opened.await;
        cx.update(|cx| {
            let windows = cx.default_global::<Windows>();
            match opened {
                Ok(window) => {
                    windows.open.insert(key, Some(window));
                }
                Err(e) => {
                    windows.open.remove(&key);
                    eprintln!("окно не открылось: {e:#}");
                }
            }
        });
    })
    .detach();
}

/// Отдельные окна, что открыты сейчас, — для тестов и снимков.
pub fn windows(cx: &App) -> Vec<WindowHandle<Popped>> {
    cx.windows().into_iter().filter_map(|w: AnyWindowHandle| w.downcast::<Popped>()).collect()
}
