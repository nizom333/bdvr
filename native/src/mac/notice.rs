//! Окно, которое говорит о чём-то один раз: программа осталась в строке меню, уведомления выключены,
//! сочетание клавиш занято.
use std::path::PathBuf;

use gpui::prelude::*;
use gpui::{
    App, Bounds, Context, FocusHandle, FontWeight, KeyDownEvent, TitlebarOptions, Window, WindowBounds, WindowHandle,
    WindowOptions, div, point, px, size,
};

use super::words;
use crate::commands::{self, Now};
use crate::parts::{Button, Shared};
use crate::state::State;
use crate::theme;

const EXTENT: (f32, f32) = (420., 256.);

/// Что сказать. Сказанное помнит пустой файл `mark` в папке настроек.
#[derive(PartialEq, Debug)]
pub struct Said {
    mark: &'static str,
    title: &'static str,
    about: &'static str,
    more: &'static str,
    /// Кнопка и адрес, который она открывает.
    open: Option<(&'static str, &'static str)>,
}

/// Главное окно закрыли впервые, а очередь идёт.
pub static CLOSED: Said = Said {
    mark: "native-tray",
    title: words::CLOSED,
    about: words::CLOSED_ABOUT,
    more: words::CLOSED_QUIT,
    open: None,
};

/// Разрешения на уведомления нет: включает его только человек.
pub static MUTED: Said = Said {
    mark: "native-muted",
    title: words::MUTED,
    about: words::MUTED_ABOUT,
    more: words::MUTED_MORE,
    open: Some((words::MUTED_OPEN, "x-apple.systempreferences:com.apple.Notifications-Settings.extension")),
};

/// Сочетание быстрой задачи занято.
pub static KEYLESS: Said = Said {
    mark: "native-keyless",
    title: words::KEYLESS,
    about: words::KEYLESS_ABOUT,
    more: words::KEYLESS_MORE,
    open: None,
};

pub struct Notice {
    said: &'static Said,
    shared: Shared,
    focus: FocusHandle,
}

/// Окно, где это сейчас сказано.
pub fn window(said: &'static Said, cx: &App) -> Option<WindowHandle<Notice>> {
    let own = |w: &WindowHandle<Notice>| w.read(cx).is_ok_and(|notice| notice.said == said);
    cx.windows().into_iter().filter_map(|w| w.downcast()).find(own)
}

/// Сказанное помнится между запусками.
pub(super) fn once(said: &'static Said, home: PathBuf, cx: &mut App) {
    let first = cx.background_spawn(async move {
        let file = home.join(".config/bdvr").join(said.mark);
        // Не записалось — скажем ещё раз: это лучше, чем потерянная программа.
        let new = !file.exists();
        let _ = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(file, ""));
        new
    });
    cx.spawn(async move |cx| {
        if first.await {
            cx.update(|cx| open(said, cx));
        }
    })
    .detach();
}

fn open(said: &'static Said, cx: &mut App) {
    let extent = size(px(EXTENT.0), px(EXTENT.1));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, extent, cx))),
        is_resizable: false,
        is_minimizable: false,
        titlebar: Some(TitlebarOptions {
            title: Some(said.title.into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(15.), px(16.))),
        }),
        ..Default::default()
    };
    let opened = cx.open_window(options, move |window, cx| {
        cx.new(|cx| {
            let focus = cx.focus_handle();
            window.focus(&focus, cx);
            Notice { said, shared: Shared::new(State::new(None, None, None), None, cx), focus }
        })
    });
    opened.detach_and_log_err(cx);
}

impl Notice {
    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(event.keystroke.key.as_str(), "escape" | "enter") {
            window.remove_window();
            return cx.stop_propagation();
        }
        if let Some(command) = commands::pressed(&event.keystroke, &Now::plain(window, cx)) {
            commands::start(command, window, cx);
        }
    }
}

impl Render for Notice {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        commands::watch(window, cx);
        let c = self.shared.theme(window);
        let title = div().text_size(px(17.)).line_height(px(22.)).font_weight(FontWeight::SEMIBOLD);
        let clear = Button::new("clear", &self.shared, words::CLEAR).primary().large();
        let clear = clear.on_click(|_, window, _| window.remove_window());
        let open = self.said.open.map(|(name, address)| {
            Button::new("open", &self.shared, name).large().on_click(move |_, window, cx| {
                cx.open_url(address);
                window.remove_window();
            })
        });
        div()
            .id("notice")
            .aria_label(self.said.title)
            .size_full()
            .flex()
            .flex_col()
            .gap(px(10.))
            .px(px(22.))
            .pt(px(46.))
            .pb(px(18.))
            .bg(c.win)
            .text_color(c.ink)
            .text_size(px(theme::size::FONT))
            .line_height(px(theme::size::LINE))
            .font_family(".SystemUIFont")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .child(title.child(self.said.title))
            .child(self.said.about)
            .child(div().text_color(c.dim).child(self.said.more))
            .child(div().flex_1())
            .child(div().flex().justify_end().gap(px(8.)).children(open).child(clear))
    }
}
