//! «Найти или выполнить» (⌘K): поле и найденное поверх окна. Что чему соответствует — `items.rs`, порядок — `rank.rs`.
mod items;
mod open;
pub mod rank;
mod words;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Entity, FontWeight, Global, KeyDownEvent, ScrollHandle, WeakEntity, Window, div, px,
};

use self::items::{Found, Index, Item};
use crate::app::Root;
use crate::parts::{Icon, Input, Place, Shared, Typed, icon, named};
use crate::theme::{radius, size};

/// Команда таблицы, что открывает это окно.
pub(crate) const COMMAND: &str = "anything";

const WIDE: f32 = 620.;
const HEAD: f32 = 48.;
const ROW: f32 = 32.;

/// Что поиск помнит, пока открыта программа.
#[derive(Default)]
struct Memory {
    /// Выбранное здесь, свежее первым.
    recent: Vec<String>,
    open: Option<WeakEntity<Find>>,
}

impl Global for Memory {}

/// Строки открытого поиска, как на экране: группа — «# Задачи», выбранная — с «>». `None` — поиска нет.
pub fn shown(cx: &App) -> Option<Vec<String>> {
    let find = cx.try_global::<Memory>()?.open.as_ref()?.upgrade()?;
    let find = find.read(cx);
    if find.done || !find.shared.popups.read(cx).is_open() {
        return None;
    }
    let mut lines = Vec::new();
    let mut at = 0;
    for group in &find.found {
        if !group.name.is_empty() {
            lines.push(format!("# {}", group.name));
        }
        for item in &group.items {
            let mark = if at == find.active { "> " } else { "  " };
            lines.push(format!("{mark}{} · {}", item.title, item.hint));
            at += 1;
        }
    }
    Some(lines)
}

struct Find {
    shared: Shared,
    root: WeakEntity<Root>,
    field: Entity<Input>,
    index: Index,
    recent: Vec<String>,
    found: Vec<Found>,
    /// Номер выбранной строки среди всех.
    active: usize,
    scroll: ScrollHandle,
    /// Выбрали: пока окно гаснет, второй раз не нажать.
    done: bool,
}

impl Find {
    fn new(shared: Shared, root: WeakEntity<Root>, index: Index, recent: Vec<String>, cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| Input::new(&shared, words::NAME, cx).placeholder(words::NAME).bare().sized(15., 20.));
        cx.subscribe(&field, |find: &mut Self, _, typed: &Typed, cx| match typed {
            Typed::Changed => find.search(cx),
            Typed::Submit => find.submit(cx),
        })
        .detach();
        let found = index.found("", &recent);
        let scroll = ScrollHandle::new();
        Self { shared, root, field, index, recent, found, active: 0, scroll, done: false }
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        self.found = self.index.found(self.field.read(cx).text(), &self.recent);
        self.active = 0;
        self.scroll.set_offset(Default::default());
        cx.notify();
    }

    fn rows(&self) -> impl Iterator<Item = &Item> {
        self.found.iter().flat_map(|g| &g.items)
    }

    fn walk(&mut self, by: isize, cx: &mut Context<Self>) {
        let last = self.rows().count().saturating_sub(1);
        self.active = self.active.saturating_add_signed(by).min(last);
        // Среди детей списка есть и названия групп.
        let (mut child, mut left) = (0, self.active);
        for group in &self.found {
            child += usize::from(!group.name.is_empty());
            if left < group.items.len() {
                break;
            }
            (child, left) = (child + group.items.len(), left - group.items.len());
        }
        // Вверх до первой строки группы показывают и её название: дальше вверх идти не к чему.
        let head = by < 0 && left == 0 && child > 0;
        self.scroll.scroll_to_item(child + left - usize::from(head));
        cx.notify();
    }

    /// `Enter` приходит от поля, а окна у подписки нет: делает его ближайший кадр.
    fn submit(&mut self, cx: &mut Context<Self>) {
        let (find, at) = (cx.entity(), self.active);
        cx.defer(move |cx| {
            let Some(window) = cx.active_window().or_else(|| cx.windows().first().copied()) else { return };
            // Окна уже нет — выбирать не в чем.
            let _ = window.update(cx, |_, window, cx| find.update(cx, |find, cx| find.take(at, window, cx)));
        });
    }

    fn take(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.rows().nth(at).map(|i| i.target.clone()).filter(|_| !self.done) else { return };
        self.done = true;
        remember(target.key(), cx);
        self.shared.popups.update(cx, |popups, cx| popups.close(window, cx));
        // Сначала закрыть: курсор вернётся, где был, а выбранное может забрать его себе.
        let root = self.root.clone();
        window.defer(cx, move |window, cx| {
            let _ = root.update(cx, |root, cx| root.go(target, window, cx));
        });
    }

    fn row(&self, at: usize, item: &Item, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let c = self.shared.theme(window);
        let on = at == self.active;
        let (ink, dim, mark) = match on {
            true => (c.btnt, c.btnt, c.btnt.opacity(0.8)),
            false => (c.ink, c.dim, c.ink),
        };
        named(div().id(("found", at)), gpui::Role::ListBoxOption, item.title.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .h(px(ROW))
            .px(px(12.))
            .rounded(px(radius::BUTTON))
            .cursor_pointer()
            .text_color(ink)
            .when(on, |d| d.bg(c.btn))
            .on_mouse_move(cx.listener(move |find, _, _, cx| {
                if find.active != at {
                    find.active = at;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |find, _, window, cx| find.take(at, window, cx)))
            .child(icon(item.glyph, 16., mark))
            .child(div().flex_1().min_w_0().truncate().child(item.title.clone()))
            .child(div().flex_none().max_w(px(240.)).truncate().text_color(dim).child(item.hint.clone()))
            .into_any_element()
    }
}

fn remember(key: String, cx: &mut App) {
    if !key.is_empty() {
        let recent = &mut cx.default_global::<Memory>().recent;
        recent.retain(|k| *k != key);
        recent.insert(0, key);
        recent.truncate(20);
    }
}

impl Render for Find {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.shared.theme(window);
        let mut list: Vec<AnyElement> = Vec::new();
        let mut at = 0;
        for group in &self.found {
            if !group.name.is_empty() {
                let head = div()
                    .flex_none()
                    .px(px(12.))
                    .pt(px(7.))
                    .pb(px(1.))
                    .text_size(px(size::SMALL))
                    .line_height(px(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c.dim);
                list.push(head.child(group.name).into_any_element());
            }
            for item in &group.items {
                list.push(self.row(at, item, window, cx));
                at += 1;
            }
        }
        // Снизу остаётся столько же, сколько сверху до окна.
        let most = f32::from(window.viewport_size().height) - 2. * Place::TOP - HEAD;
        let rows = div()
            .id("found")
            .flex()
            .flex_col()
            .max_h(px(most))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .p(px(7.))
            .pt(px(8.))
            .pb(px(8.))
            .children(list);
        let field = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(11.))
            .h(px(HEAD))
            .px(px(16.))
            .when(at > 0, |d| d.border_b_1().border_color(c.line))
            .child(icon(Icon::Search, 17., c.dim))
            .child(div().flex_1().min_w_0().child(self.field.clone()));
        div()
            .flex()
            .flex_col()
            .w(px(WIDE))
            .text_size(px(size::FONT))
            .line_height(px(size::LINE))
            .capture_key_down(cx.listener(|find, e: &KeyDownEvent, _, cx| {
                let by = match e.keystroke.key.as_str() {
                    "up" => -1,
                    "down" => 1,
                    _ => return,
                };
                // Стрелки в одной строке ходят по найденному, а не по тексту.
                find.walk(by, cx);
                cx.stop_propagation();
            }))
            .child(field)
            .when(at > 0, |d| d.child(rows))
    }
}
