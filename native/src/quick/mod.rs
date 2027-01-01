//! Быстрая задача: строка поверх любой программы. Название, режим, Enter — и задача в открытом проекте.
mod tiles;
mod words;
mod write;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use bdvr::compose::Alike;
use bdvr_desk::act::{Result, Way};
use bdvr_desk::create;
use gpui::prelude::*;
use gpui::{
    App, Bounds, Context, Div, Entity, Focusable as _, FontWeight, Global, KeyDownEvent, Window,
    WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions, div, point, px, size,
};

use crate::commands::{self, Now};
use crate::create::WAYS;
use crate::parts::{Button, Icon, Input, Shared, Typed};
use crate::state::{Room, State};
use crate::theme::{self, Theme, radius};
use crate::{last, popped};

pub const EXTENT: (f32, f32) = (700., 148.);
/// Верх строки на образце: 150 из 680.
const TOP: f32 = 0.22;

/// Предлагает критерии записанной задаче: дом, проект, номер. Зовёт модель, поэтому приходит снаружи.
pub type Fill = Arc<dyn Fn(&Path, &Path, &str) -> Result<Vec<String>> + Send + Sync>;

struct Desk {
    home: PathBuf,
    fill: Fill,
    /// Записанные задачи, что стоят, пока им дописывают критерии.
    owed: Vec<(PathBuf, String)>,
    /// Общее сочетание клавиш занято.
    keyless: bool,
}

impl Global for Desk {}

/// Зовут один раз, до окон.
pub fn install(home: PathBuf, fill: Fill, cx: &mut App) {
    cx.set_global(Desk { home, fill, owed: Vec::new(), keyless: false });
    // Дописать уже некому, а отложенную очередь не взяла бы никогда.
    cx.on_app_quit(|cx| {
        let desk = cx.global_mut::<Desk>();
        for (project, issue) in std::mem::take(&mut desk.owed) {
            if let Err(why) = create::release(&desk.home, &project, &issue) {
                eprintln!("{issue} осталась отложенной: {}", crate::words::refusal(&why));
            }
        }
        async {}
    })
    .detach();
}

/// Общее сочетание не досталось: строка скажет, откуда ещё её открыть.
pub fn keyless(cx: &mut App) {
    if cx.has_global::<Desk>() {
        cx.global_mut::<Desk>().keyless = true;
    }
}

/// Открытая строка.
pub fn window(cx: &App) -> Option<WindowHandle<Quick>> {
    cx.windows().into_iter().find_map(|w| w.downcast())
}

/// Открывает строку, а открытую выводит вперёд.
pub fn call(cx: &mut App) {
    if !cx.has_global::<Desk>() {
        return;
    }
    if let Some(open) = window(cx) {
        // Панель берёт клавиатуру, не выводя вперёд саму программу.
        #[expect(clippy::disallowed_methods)]
        let _ = open.update(cx, |_, window, _| window.activate_window());
        return;
    }
    let extent = size(px(EXTENT.0), px(EXTENT.1));
    let screen = cx.primary_display().map(|d| d.bounds()).unwrap_or_default();
    let left = screen.origin.x + (screen.size.width - extent.width) / 2.;
    let at = point(left, screen.origin.y + screen.size.height * TOP);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(at, extent))),
        titlebar: None,
        // Панель, что не выводит вперёд саму программу: закрылась — клавиатура снова у прежней.
        kind: WindowKind::PopUp,
        window_background: WindowBackgroundAppearance::Transparent,
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    };
    let owner = commands::owner(cx);
    let project = project(owner.as_ref(), cx);
    let dark = owner.and_then(|shared| shared.dark);
    let opened = cx.open_window(options, move |window, cx| cx.new(|cx| Quick::new(project, dark, window, cx)));
    opened.detach_and_log_err(cx);
}

/// Проект, что открыт: в окне, а без окна — последний, что в нём был.
fn project(owner: Option<&Shared>, cx: &App) -> Option<PathBuf> {
    let open = owner.and_then(|shared| shared.state.read(cx).place().map(|p| p.project.clone()));
    #[cfg(target_os = "macos")]
    let open = open.or_else(|| crate::mac::shown(cx));
    let home = &cx.global::<Desk>().home;
    // Домашняя папка — это «ни одного проекта».
    Some(open.unwrap_or_else(|| last::project(home, None))).filter(|project| project != home)
}

pub struct Quick {
    shared: Shared,
    title: Entity<Input>,
    way: Way,
    project: Option<PathBuf>,
    /// Похожая на то название, что в поле сейчас.
    alike: Option<Alike>,
    trouble: Option<String>,
    writing: bool,
}

impl Quick {
    fn new(project: Option<PathBuf>, dark: Option<bool>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let shared = Shared::new(State::new(None, None, None), dark, cx);
        let title = cx.new(|cx| {
            let input = Input::new(&shared, words::NAME, cx).bare().sized(theme::size::QUICK, theme::size::HERO_LINE);
            input.placeholder(words::NAME)
        });
        cx.subscribe_in(&title, window, |quick, _, typed: &Typed, window, cx| match typed {
            Typed::Submit => quick.write(window, cx),
            Typed::Changed => {
                (quick.alike, quick.trouble) = (None, None);
                cx.notify();
            }
        })
        .detach();
        window.focus(&title.focus_handle(cx), cx);
        window.set_window_title(words::TITLE);
        Self { shared, title, way: Way::Rule, project, alike: None, trouble: None, writing: false }
    }

    pub fn way(&self) -> Way {
        self.way
    }

    /// Что сказано под плитками.
    pub fn said(&self) -> String {
        match (&self.trouble, &self.alike) {
            (Some(why), _) => why.clone(),
            (None, Some(alike)) => words::alike(&alike.id, &alike.title, alike.done),
            (None, None) if self.project.is_none() => words::NO_PROJECT.to_owned(),
            (None, None) => words::HINT.to_owned(),
        }
    }

    pub fn title(&self) -> &Entity<Input> {
        &self.title
    }

    fn named(&self, cx: &App) -> String {
        self.title.read(cx).text().trim().to_owned()
    }

    fn turn(&mut self, back: bool, cx: &mut Context<Self>) {
        let all = WAYS.len();
        let at = WAYS.iter().position(|(way, _)| *way == self.way).unwrap_or_default();
        self.way = WAYS[(at + if back { all - 1 } else { 1 }) % all].0;
        cx.notify();
    }

    /// «Открыть её» у похожей задачи.
    pub fn open_alike(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(alike), Some(project)) = (self.alike.take(), self.project.clone()) else { return };
        window.remove_window();
        cx.defer(move |cx| {
            let pick = move |state: &mut State| {
                state.see(None);
                state.go_to(Room::Queue);
                state.pick(alike.id);
            };
            popped::front(Some(project), pick, cx);
        });
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.shared.motion.keyed(cx);
        let modifiers = event.keystroke.modifiers;
        let bare = !(modifiers.control || modifiers.alt || modifiers.platform);
        match event.keystroke.key.as_str() {
            "escape" => window.remove_window(),
            "tab" if bare => self.turn(modifiers.shift, cx),
            _ => {
                if let Some(command) = commands::pressed(&event.keystroke, &Now::plain(window, cx)) {
                    commands::start(command, window, cx);
                }
                return;
            }
        }
        cx.stop_propagation();
    }

    fn head(&self, c: Theme, cx: &mut Context<Self>) -> Div {
        let mark = div().relative().flex_none().size(px(28.)).rounded(px(radius::BUTTON));
        let mark =
            mark.bg(c.btn).child(div().absolute().top(px(9.)).left(px(9.)).size(px(11.)).rounded(px(3.5)).bg(c.you));
        let words = if self.alike.is_some() { words::OTHER } else { words::WRITE };
        let write = Button::new("write", &self.shared, words)
            .icon(Icon::Enter)
            .primary()
            .busy(self.writing)
            .disabled(self.project.is_none() || self.named(cx).is_empty())
            .on_click(cx.listener(|quick, _, window, cx| quick.write(window, cx)));
        let title = div().flex_1().min_w_0().font_weight(FontWeight::MEDIUM).child(self.title.clone());
        div().flex().items_center().gap(px(12.)).h(px(28.)).child(mark).child(title).child(write)
    }

    fn foot(&self, c: Theme, cx: &mut Context<Self>) -> Div {
        let left = div().flex_1().min_w_0().truncate();
        let left = left.when(self.alike.is_some() || self.trouble.is_some(), |d| d.text_color(c.youtx));
        let open = self.alike.is_some().then(|| {
            Button::new("open", &self.shared, words::OPEN_ALIKE)
                .small()
                .on_click(cx.listener(|quick, _, window, cx| quick.open_alike(window, cx)))
        });
        let name = self.project.as_ref().and_then(|p| Some(words::project(p.file_name()?.to_str()?)));
        let keyless = cx.global::<Desk>().keyless;
        let right = name.filter(|_| open.is_none()).map(|name| if keyless { words::keyless(&name) } else { name });
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .h(px(theme::size::SMALL_LINE))
            .text_size(px(theme::size::SMALL))
            .line_height(px(theme::size::SMALL_LINE))
            .text_color(c.dim)
            .child(left.child(self.said()))
            .children(right.map(|right| div().flex_none().child(right)))
            .children(open)
    }
}

impl Render for Quick {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        commands::watch(window, cx);
        let c = self.shared.theme(window);
        div()
            .id("quick")
            .aria_label(words::TITLE)
            .size_full()
            .flex()
            .flex_col()
            .px(px(16.))
            .pt(px(14.))
            .rounded(px(radius::QUICK))
            .bg(c.pop)
            .text_color(c.ink)
            .text_size(px(theme::size::FONT))
            .line_height(px(theme::size::LINE))
            .font_family(".SystemUIFont")
            .on_key_down(cx.listener(Self::key))
            .child(self.head(c, cx))
            .child(self.tiles(c, cx).mt(px(14.)))
            .child(self.foot(c, cx).mt(px(10.)))
    }
}
