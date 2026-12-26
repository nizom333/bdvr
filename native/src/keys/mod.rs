//! Окно «Сочетания клавиш»: всё, у чего есть клавиши, одним списком. Состав даёт таблица команд, своего списка нет.
pub(crate) mod words;

use gpui::prelude::*;
use gpui::{
    App, Bounds, Context, Div, FocusHandle, FontWeight, Global, KeyDownEvent, TitlebarOptions, Window, WindowBounds,
    WindowHandle, WindowOptions, div, point, px, size,
};

use crate::commands::{self, Item, MENUS, Now};
use crate::parts::{Scroll, Shared};
use crate::state::State;
use crate::theme;

const EXTENT: (f32, f32) = (880., 690.);
/// Слева в заголовке кнопки системы; на Windows их там нет.
const LIGHTS: f32 = if cfg!(target_os = "macos") { 79. } else { 20. };
/// Какие меню в каком столбце: три примерно равных по высоте.
const COLUMNS: [std::ops::Range<usize>; 3] = [0..3, 3..5, 5..MENUS_ALL];
const MENUS_ALL: usize = 9;

#[derive(Default)]
struct Opened {
    /// `Some(None)` — ещё открывается.
    window: Option<Option<WindowHandle<Keys>>>,
}

impl Global for Opened {}

/// Раздел окна: меню и его команды с клавишами.
#[derive(Clone, PartialEq, Debug)]
pub struct Section {
    pub name: &'static str,
    pub rows: Vec<(&'static str, String)>,
}

pub struct Keys {
    shared: Shared,
    focus: FocusHandle,
    columns: Vec<Vec<Section>>,
    scroll: Scroll,
}

/// Открывает окно; открытое выводит вперёд.
pub fn open(dark: Option<bool>, cx: &mut App) {
    // Просящее окно в этот миг занято своим нажатием.
    cx.defer(move |cx| show(dark, cx));
}

/// Пункт меню: тема — как у окна, откуда просят.
pub(crate) fn ask(from: Option<&Shared>, cx: &mut App) {
    open(from.and_then(|shared| shared.dark), cx);
}

/// Открытое окно.
pub fn window(cx: &mut App) -> Option<WindowHandle<Keys>> {
    let window = cx.default_global::<Opened>().window.flatten()?;
    cx.windows().contains(&window.into()).then_some(window)
}

fn show(dark: Option<bool>, cx: &mut App) {
    let opened = cx.default_global::<Opened>().window;
    match opened {
        Some(None) => return,
        Some(Some(window)) if window.update(cx, |_, window, cx| crate::parts::raise(window, cx)).is_ok() => return,
        _ => {}
    }
    cx.default_global::<Opened>().window = Some(None);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(EXTENT.0), px(EXTENT.1)), cx))),
        window_min_size: Some(size(px(760.), px(320.))),
        titlebar: Some(TitlebarOptions {
            title: Some(words::WINDOW.into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(15.), px(16.))),
        }),
        ..Default::default()
    };
    let opened = cx.open_window(options, move |window, cx| cx.new(|cx| Keys::new(dark, window, cx)));
    cx.spawn(async move |cx| {
        let opened = opened.await;
        cx.update(|cx| {
            cx.default_global::<Opened>().window = match opened {
                Ok(window) => Some(Some(window)),
                Err(e) => {
                    eprintln!("окно сочетаний не открылось: {e:#}");
                    None
                }
            };
        });
    })
    .detach();
}

/// Столбцы окна: меню по порядку строки, в конце — клавиши, что не команды.
fn columns(cx: &App) -> Vec<Vec<Section>> {
    let mac = cfg!(target_os = "macos");
    let section = |menu: &'static commands::Menu| {
        let all = menu.items.iter().flat_map(|item| match item {
            Item::Do(command) => std::slice::from_ref(command),
            Item::Sub(_, commands) => commands,
            Item::Projects | Item::Line => &[],
        });
        let all = all.filter(|c| c.here()).filter_map(|c| Some((c.name, words::keys(&c.stroke(cx)?, mac))));
        Section { name: menu.name, rows: all.collect() }
    };
    let mut columns: Vec<Vec<Section>> = COLUMNS
        .into_iter()
        .map(|part| MENUS[part].iter().map(section).filter(|s| !s.rows.is_empty()).collect())
        .collect();
    let (name, hand) = words::HAND;
    let rows = hand.iter().map(|(name, keys)| (*name, (*keys).to_owned())).collect();
    if let Some(last) = columns.last_mut() {
        last.push(Section { name, rows });
    }
    columns
}

impl Keys {
    fn new(dark: Option<bool>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let shared = Shared::new(State::new(None, None, None), dark, cx);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        // Кнопки системы и тень у неактивного окна другие.
        cx.observe_window_activation(window, |_, _, cx| cx.notify()).detach();
        Self { shared, focus, columns: columns(cx), scroll: Scroll::default() }
    }

    /// Что в окне перечислено.
    pub fn columns(&self) -> &[Vec<Section>] {
        &self.columns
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

fn section(section: &Section, c: &theme::Theme) -> Div {
    let line = || div().flex().items_center().justify_between().gap(px(12.)).h(px(23.));
    let head = line().h(px(24.)).font_weight(FontWeight::SEMIBOLD).child(section.name);
    div().flex().flex_col().child(head).children(section.rows.iter().map(|(name, keys)| {
        line()
            .child(div().min_w_0().truncate().child(*name))
            .child(div().flex_none().text_color(c.dim).child(keys.clone()))
    }))
}

impl Render for Keys {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        commands::watch(window, cx);
        let c = self.shared.theme(window);
        let columns = self.columns.iter().map(|column| {
            let sections = column.iter().map(|s| section(s, &c));
            div().flex().flex_col().flex_1().min_w_0().gap(px(16.)).children(sections)
        });
        let body = div().flex().gap(px(26.)).px(px(20.)).pt(px(2.)).pb(px(20.)).children(columns);
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(44.))
            .pl(px(LIGHTS))
            .font_weight(FontWeight::SEMIBOLD)
            .children(cfg!(target_os = "macos").then_some(words::WINDOW));
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(c.win)
            .text_color(c.ink)
            .text_size(px(theme::size::FONT))
            .line_height(px(theme::size::LINE))
            .font_family(".SystemUIFont")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, e, window, cx| this.key(e, window, cx)))
            .child(header)
            .child(div().flex_1().min_h_0().child(self.scroll.area("keys", &c, body)))
    }
}
