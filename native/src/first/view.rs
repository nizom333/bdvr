//! Как выглядит окно: образец `First`.
use bdvr::first::{Branches, Folder};
use gpui::prelude::*;
use gpui::{ClipboardItem, Context, Div, FontWeight, Role, SharedString, Stateful, Window, div, px};

use super::{First, words};
use crate::commands;
use crate::parts::{Button, Icon, icon, reach};
use crate::start::words::CARDS;
use crate::state::Call;
use crate::theme::{Theme, radius, size};

const LEVELS: [(Call, Icon); 3] =
    [(Call::Trouble, Icon::Auto), (Call::Important, Icon::Stop), (Call::Always, Icon::Step)];

/// Значок в квадрате, заголовок с пояснением и кнопка справа.
fn row(c: &Theme, glyph: Icon, title: impl Into<SharedString>, under: impl Into<SharedString>) -> Div {
    let tile = div().flex().flex_none().items_center().justify_center().size(px(26.)).rounded(px(7.)).bg(c.tile2);
    let words = div()
        .flex_1()
        .min_w_0()
        .child(div().font_weight(FontWeight::MEDIUM).line_height(px(18.)).child(title.into()))
        .child(div().text_size(px(11.5)).line_height(px(15.)).text_color(c.dim).child(under.into()));
    div().flex().items_center().gap(px(12.)).child(tile.child(icon(glyph, 15., c.ink))).child(words)
}

/// Дорожка задачи с отметками там, где позовут: ни разу, перед концом или в начале и в конце.
fn rail(c: &Theme, level: Call, ink: gpui::Hsla) -> Div {
    let dots = (0..17).map(|i| {
        let called = match level {
            Call::Trouble => false,
            Call::Important => i == 12,
            Call::Always => i == 0 || i == 12,
        };
        match called {
            true => div().w(px(3.)).h(px(12.)).rounded(px(radius::BAR)).bg(c.you),
            false => div().size(px(2.)).rounded(px(1.)).bg(ink.opacity(0.5)),
        }
    });
    div().flex().flex_none().items_center().gap(px(3.)).h(px(12.)).children(dots)
}

impl First {
    fn levels(&self, c: &Theme, cx: &mut Context<Self>) -> Div {
        let cards = LEVELS.into_iter().zip(CARDS).zip(words::LEVELS).enumerate().map(
            |(i, (((level, glyph), (name, _)), told))| {
                let chosen = self.level == level;
                let (back, ink) = if chosen { (c.btn, c.btnt) } else { (c.tile, c.ink) };
                let text = div()
                    .flex_1()
                    .min_w_0()
                    .child(div().font_weight(FontWeight::SEMIBOLD).line_height(px(18.)).child(name))
                    .child(div().line_height(px(18.)).truncate().child(told));
                let first = cx.weak_entity();
                reach(div().id(("level", i)), Role::RadioButton, format!("{name}. {told}"), c.blue.opacity(0.7))
                    .aria_selected(chosen)
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .h(px(48.))
                    .px(px(12.))
                    .rounded(px(4.))
                    .when(i == 0, |d| d.rounded_t(px(10.)))
                    .when(i == 2, |d| d.rounded_b(px(10.)))
                    .bg(back)
                    .text_color(ink)
                    .when(!chosen, |d| d.hover(|d| d.bg(c.tile.blend(c.hl))))
                    .child(icon(glyph, 18., ink))
                    .child(text)
                    .child(rail(c, level, ink))
                    .on_click(move |_, _, cx| {
                        let _ = first.update(cx, |first, cx| first.choose(level, cx));
                    })
            },
        );
        let head = div().font_weight(FontWeight::SEMIBOLD).line_height(px(18.)).mb(px(7.)).child(words::WHEN);
        let later = div().mt(px(9.)).text_size(px(11.5)).line_height(px(15.)).text_color(c.dim).child(words::LATER);
        div().flex().flex_col().child(head).child(div().flex().flex_col().gap(px(3.)).children(cards)).child(later)
    }

    /// Чего не хватает: что, что с этим сделать и кнопка.
    fn missing(&self, folder: &Folder, c: &Theme, cx: &mut Context<Self>) -> Div {
        let rows = folder.missing.iter().enumerate().map(|(i, finding)| {
            let how = finding.how.clone();
            let words_ = if self.copied == Some(i) { words::COPIED } else { words::COPY };
            let first = cx.weak_entity();
            let copy = Button::new(("copy", i), &self.shared, words_).small().on_click(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(how.clone()));
                let _ = first.update(cx, |first, cx| {
                    first.copied = Some(i);
                    cx.notify();
                });
            });
            row(c, Icon::Warn, finding.what.clone(), finding.how.clone()).child(copy)
        });
        let first = cx.weak_entity();
        let again = Button::new("again", &self.shared, words::AGAIN).icon(Icon::Update).small();
        let again = again.on_click(move |_, _, cx| {
            let _ = first.update(cx, |first, cx| first.check(cx));
        });
        div().flex().flex_col().gap(px(10.)).children(rows).child(div().flex().child(again))
    }

    fn head(&self, folder: &Folder, c: &Theme, cx: &mut Context<Self>) -> Div {
        let state = self.from.read(cx);
        let tasks = state.view().map(|v| v.sections.iter().map(|s| s.rows.len()).sum());
        let path = state.place().map(|p| match p.project.strip_prefix(&p.home) {
            Ok(rest) => format!("~/{}", rest.display()),
            Err(_) => p.project.display().to_string(),
        });
        let first = cx.weak_entity();
        let other = Button::new("other", &self.shared, words::OTHER).small().on_click(move |_, _, cx| {
            let _ = first.update(cx, |first, cx| first.browse(cx));
        });
        row(c, Icon::Proj, path.unwrap_or_default(), words::found(folder, tasks)).child(other)
    }

    fn foot(&self, c: &Theme, cx: &mut Context<Self>) -> Div {
        let first = cx.weak_entity();
        let guide = Button::new("guide", &self.shared, words::GUIDE).icon(Icon::Path).large();
        let guide = guide.on_click(move |_, window, cx| {
            let _ = first.update(cx, |first, cx| first.over_main("guide", window, cx));
        });
        let first = cx.weak_entity();
        let start = Button::new("start", &self.shared, words::START).icon(Icon::Play).primary().large();
        let start = start.busy(self.sending).disabled(!self.startable(cx)).on_click(move |_, window, cx| {
            let _ = first.update(cx, |first, cx| first.start(window, cx));
        });
        // Почему «Начать» не нажать, когда сам проект готов: в очереди пусто.
        let empty = self.folder.as_ref().is_some_and(Folder::ready) && self.from.read(cx).nearest().is_none();
        let why = match (&self.refused, empty) {
            (Some(why), _) => Some((why.clone(), c.you)),
            (None, true) => Some((words::EMPTY.to_owned(), c.dim)),
            (None, false) => None,
        };
        let new = (empty && commands::find("new").is_some()).then(|| {
            let first = cx.weak_entity();
            let name = commands::find("new").map_or("", |command| command.name);
            Button::new("first-new", &self.shared, name).icon(Icon::Plus).small().on_click(move |_, window, cx| {
                let _ = first.update(cx, |first, cx| first.over_main("new", window, cx));
            })
        });
        let why = why.map(|(why, color)| {
            div().flex().items_center().gap(px(10.)).text_color(color).child(div().child(why)).children(new)
        });
        let buttons = div().flex().justify_end().gap(px(8.)).child(guide).child(start);
        div().flex().flex_col().gap(px(10.)).children(why).child(buttons)
    }

    fn branches(&self, b: Option<&Branches>, c: &Theme) -> Div {
        match b {
            Some(b) => row(c, Icon::Branch, words::branches(b), words::told(b)),
            None => row(c, Icon::Branch, words::NO_GIT, ""),
        }
    }

    fn body(&self, c: &Theme, cx: &mut Context<Self>) -> Div {
        let column = div().flex().flex_col().px(px(26.)).pt(px(48.)).pb(px(22.)).gap(px(17.));
        let Some(folder) = &self.folder else { return column.child(div().text_color(c.dim).child(words::LOOKING)) };
        let title = div().text_size(px(23.)).line_height(px(28.)).font_weight(FontWeight::SEMIBOLD);
        column
            .child(title.child(words::title(folder)))
            .child(self.head(folder, c, cx))
            .when(!folder.missing.is_empty(), |d| d.child(self.missing(folder, c, cx)))
            .child(self.levels(c, cx).mt(px(5.)))
            .when(folder.there, |d| d.child(self.branches(folder.branches.as_ref(), c)))
            .child(div().flex_1())
            .child(self.foot(c, cx))
    }
}

impl Render for First {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        commands::watch(window, cx);
        let c = self.shared.theme(window);
        let body = self.body(&c, cx).min_h(window.viewport_size().height);
        let title = div().font_weight(FontWeight::SEMIBOLD).child(words::WINDOW);
        // Под заголовком окна прокрученное не просвечивает.
        let top =
            div().absolute().top_0().left_0().right(px(12.)).h(px(40.)).pt(px(14.)).pl(px(79.)).bg(c.win).child(title);
        let page: Stateful<Div> = div().id("first").relative().size_full().aria_label(words::WINDOW);
        page.bg(c.win)
            .text_color(c.ink)
            .text_size(px(size::FONT))
            .font_family(".SystemUIFont")
            .line_height(px(size::LINE))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .child(self.scroll.area("first-scroll", &c, body))
            .child(top)
    }
}
