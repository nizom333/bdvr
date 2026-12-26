//! Один раз, когда главное окно закрыли впервые: программа осталась в строке меню, и очередь идёт.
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

const EXTENT: (f32, f32) = (420., 226.);

pub struct Farewell {
    shared: Shared,
    focus: FocusHandle,
}

/// Открытое окно.
pub fn window(cx: &App) -> Option<WindowHandle<Farewell>> {
    cx.windows().into_iter().find_map(|w| w.downcast())
}

/// Сказанное помнится между запусками.
pub(super) fn once(home: PathBuf, cx: &mut App) {
    let said = cx.background_spawn(async move {
        let file = home.join(".config/bdvr/native-tray");
        // Не записалось — скажем ещё раз: это лучше, чем потерянная программа.
        let new = !file.exists();
        let _ = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(file, ""));
        new
    });
    cx.spawn(async move |cx| {
        if said.await {
            cx.update(open);
        }
    })
    .detach();
}

fn open(cx: &mut App) {
    let extent = size(px(EXTENT.0), px(EXTENT.1));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, extent, cx))),
        is_resizable: false,
        is_minimizable: false,
        titlebar: Some(TitlebarOptions {
            title: Some(words::CLOSED.into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(15.), px(16.))),
        }),
        ..Default::default()
    };
    let opened = cx.open_window(options, |window, cx| {
        cx.new(|cx| {
            let focus = cx.focus_handle();
            window.focus(&focus, cx);
            Farewell { shared: Shared::new(State::new(None, None, None), None, cx), focus }
        })
    });
    opened.detach_and_log_err(cx);
}

impl Farewell {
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

impl Render for Farewell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        commands::watch(window, cx);
        let c = self.shared.theme(window);
        let title = div().text_size(px(17.)).line_height(px(22.)).font_weight(FontWeight::SEMIBOLD);
        let clear = Button::new("clear", &self.shared, words::CLEAR).primary().large();
        let clear = clear.on_click(|_, window, _| window.remove_window());
        div()
            .id("farewell")
            .aria_label(words::CLOSED)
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
            .child(title.child(words::CLOSED))
            .child(words::CLOSED_ABOUT)
            .child(div().text_color(c.dim).child(words::CLOSED_QUIT))
            .child(div().flex_1())
            .child(div().flex().justify_end().child(clear))
    }
}
