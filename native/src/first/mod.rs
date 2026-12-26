//! Окно «Первый запуск»: что нашлось в папке, чего не хватает и начало очереди.
//! Само в проект ничего не пишет: пишут только нажатые кнопки.
mod view;
pub(crate) mod words;

use std::path::PathBuf;

use bdvr::first::{Folder, look};
use gpui::prelude::*;
use gpui::{
    App, Bounds, Context, Entity, FocusHandle, Global, KeyDownEvent, PathPromptOptions, TitlebarOptions, Window,
    WindowBounds, WindowHandle, WindowOptions, point, px, size,
};

use crate::app::Root;
use crate::commands::{self, Now};
use crate::parts::{Scroll, Shared};
use crate::state::{Call, State, Switch};

const EXTENT: (f32, f32) = (640., 560.);

#[derive(Default)]
struct Opened {
    /// `Some(None)` — ещё открывается.
    window: Option<Option<WindowHandle<First>>>,
}

impl Global for Opened {}

pub struct First {
    shared: Shared,
    /// Состояние главного окна: проект, очередь и поручения — его.
    from: Entity<State>,
    focus: FocusHandle,
    scroll: Scroll,
    project: Option<PathBuf>,
    /// `None` — ещё смотрим.
    folder: Option<Folder>,
    level: Call,
    sending: bool,
    refused: Option<String>,
    /// Какую подсказку уже скопировали.
    copied: Option<usize>,
}

/// Открывает окно или поднимает открытое.
pub fn open(from: &Entity<State>, dark: Option<bool>, cx: &mut App) {
    let from = from.clone();
    // Просящее окно в этот миг занято своим нажатием.
    cx.defer(move |cx| show(&from, dark, None, cx));
}

/// Пункт меню «Справка».
pub(crate) fn ask(shared: &Shared, cx: &mut App) {
    open(&shared.state, shared.dark, cx);
}

/// То же с уже известным ответом о папке — для снимков и тестов.
pub fn open_with(from: &Entity<State>, dark: Option<bool>, folder: Folder, cx: &mut App) {
    let from = from.clone();
    cx.defer(move |cx| show(&from, dark, Some(folder), cx));
}

/// При запуске и смене проекта: окно само открывается, только когда проект не готов.
pub fn greet(from: &Entity<State>, dark: Option<bool>, cx: &mut App) {
    let Some(place) = from.read(cx).place().cloned() else { return };
    let from = from.clone();
    cx.spawn(async move |cx| {
        let folder = cx.background_spawn(async move { look(&place.home, &place.project) }).await;
        if !folder.ready() {
            cx.update(|cx| show(&from, dark, Some(folder), cx));
        }
    })
    .detach();
}

/// Открытое окно.
pub fn window(cx: &mut App) -> Option<WindowHandle<First>> {
    let window = cx.default_global::<Opened>().window.flatten()?;
    cx.windows().contains(&window.into()).then_some(window)
}

fn show(from: &Entity<State>, dark: Option<bool>, folder: Option<Folder>, cx: &mut App) {
    match cx.default_global::<Opened>().window {
        Some(None) => return,
        Some(Some(window)) => {
            let shown = window.update(cx, |first, window, cx| {
                crate::parts::raise(window, cx);
                first.check(cx);
            });
            if shown.is_ok() {
                return;
            }
        }
        None => {}
    }
    cx.default_global::<Opened>().window = Some(None);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(EXTENT.0), px(EXTENT.1)), cx))),
        window_min_size: Some(size(px(EXTENT.0), px(320.))),
        titlebar: Some(TitlebarOptions {
            title: Some(words::WINDOW.into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(15.), px(16.))),
        }),
        ..Default::default()
    };
    let from = from.clone();
    let opened = cx.open_window(options, move |window, cx| cx.new(|cx| First::new(&from, dark, folder, window, cx)));
    cx.spawn(async move |cx| {
        let opened = opened.await;
        cx.update(|cx| {
            cx.default_global::<Opened>().window = match opened {
                Ok(window) => Some(Some(window)),
                Err(e) => {
                    eprintln!("окно первого запуска не открылось: {e:#}");
                    None
                }
            };
        });
    })
    .detach();
}

impl First {
    fn new(
        from: &Entity<State>,
        dark: Option<bool>,
        folder: Option<Folder>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let shared = Shared::new(State::new(None, None, None), dark, cx);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        cx.observe_window_activation(window, |_, _, cx| cx.notify()).detach();
        // Выбрали другой проект или пришёл снимок: задач и цели могло прибавиться.
        cx.observe(from, |first, from, cx| {
            if first.project != from.read(cx).place().map(|p| p.project.clone()) {
                first.check(cx);
            }
            cx.notify();
        })
        .detach();
        let project = from.read(cx).place().map(|p| p.project.clone());
        let looked = folder.is_some();
        let mut first = Self {
            shared,
            from: from.clone(),
            focus,
            scroll: Scroll::default(),
            project,
            folder,
            level: Call::Important,
            sending: false,
            refused: None,
            copied: None,
        };
        if !looked {
            first.check(cx);
        }
        first
    }

    /// Смотрит в папку заново, не задерживая кадр.
    fn check(&mut self, cx: &mut Context<Self>) {
        let place = self.from.read(cx).place().cloned();
        self.project = place.as_ref().map(|p| p.project.clone());
        (self.folder, self.refused, self.copied) = (None, None, None);
        cx.notify();
        let Some(place) = place else { return };
        cx.spawn(async move |first, cx| {
            let project = place.project.clone();
            let folder = cx.background_spawn(async move { look(&place.home, &place.project) }).await;
            // Окно закрыто или проект уже другой — ответ не нужен.
            let _ = first.update(cx, |first, cx| {
                if first.project.as_ref() == Some(&project) {
                    first.folder = Some(folder);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn choose(&mut self, level: Call, cx: &mut Context<Self>) {
        self.level = level;
        cx.notify();
    }

    /// Начать можно: проект готов и в очереди есть что вести.
    pub fn startable(&self, cx: &App) -> bool {
        self.folder.as_ref().is_some_and(Folder::ready) && self.from.read(cx).nearest().is_some() && !self.sending
    }

    pub fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.startable(cx) {
            return;
        }
        (self.sending, self.refused) = (true, None);
        let (first, handle) = (cx.weak_entity(), window.window_handle());
        let level = self.level;
        self.sending = self.from.update(cx, |from, cx| {
            from.begin_nearest(level, cx, move |refusal, cx| match refusal {
                None => {
                    let _ = handle.update(cx, |_, window, _| window.remove_window());
                }
                Some(why) => {
                    let _ = first.update(cx, |first, cx| {
                        (first.sending, first.refused) = (false, Some(why));
                        cx.notify();
                    });
                }
            })
        });
        cx.notify();
    }

    /// Спрашивает другую папку у системы; главное окно переходит к ней.
    fn browse(&mut self, cx: &mut Context<Self>) {
        let asked = PathPromptOptions { files: false, directories: true, multiple: false, prompt: None };
        let answer = cx.prompt_for_paths(asked);
        let from = self.from.clone();
        cx.spawn(async move |_, cx| {
            let Ok(Ok(Some(paths))) = answer.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            from.update(cx, |_, cx| cx.emit(Switch(path)));
        })
        .detach();
    }

    /// Закрывает окно и выполняет команду в главном.
    fn over_main(&mut self, command: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let main = cx.windows().into_iter().find_map(|w| w.downcast::<Root>());
        let (Some(main), Some(command)) = (main, commands::find(command)) else { return };
        window.remove_window();
        cx.defer(move |cx| {
            let _ = main.update(cx, |_, window, cx| {
                crate::parts::raise(window, cx);
                commands::start(command, window, cx);
            });
        });
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            window.remove_window();
            return cx.stop_propagation();
        }
        if let Some(command) = commands::pressed(&event.keystroke, &Now::plain(window, cx)) {
            commands::start(command, window, cx);
        }
    }
}
