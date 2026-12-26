//! Меню и список выбора: свои, поверх окна. С клавиатуры — стрелки, `Enter`, первая буква.
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{
    App, Bounds, ClickEvent, Context, ElementId, FocusHandle, KeyDownEvent, Keystroke, Pixels, ScrollHandle,
    SharedString, Window, canvas, div, px,
};

use super::popup::Place;
use super::{Button, Icon, Shared, icon};
use crate::theme::{radius, size};

/// Набранное дольше не помнится (`Popup.vue`).
const TYPING: Duration = Duration::from_millis(700);

type Pick = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// Строка меню.
#[derive(Clone, Default)]
pub struct Item {
    words: SharedString,
    glyph: Option<Icon>,
    hint: Option<SharedString>,
    disabled: bool,
    line: bool,
    chosen: bool,
}

impl Item {
    pub fn new(words: impl Into<SharedString>) -> Self {
        Self { words: words.into(), ..Self::default() }
    }

    pub fn icon(mut self, glyph: Icon) -> Self {
        self.glyph = Some(glyph);
        self
    }

    /// Сочетание клавиш или пояснение справа.
    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// Серая и не нажимается.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Черта над строкой.
    pub fn line(mut self) -> Self {
        self.line = true;
        self
    }

    /// Отмечена галкой.
    pub fn chosen(mut self, chosen: bool) -> Self {
        self.chosen = chosen;
        self
    }
}

pub struct Menu {
    shared: Shared,
    place: Place,
    items: Vec<Item>,
    active: Option<usize>,
    typed: String,
    typed_at: Option<Instant>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    pick: Pick,
    /// Выбрали: пока меню гаснет, второй раз не нажать.
    done: bool,
}

/// Открывает меню; `pick` получает номер строки. Список выбора — то же меню с отмеченной строкой.
pub fn menu(
    shared: &Shared,
    place: Place,
    items: Vec<Item>,
    pick: impl Fn(usize, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let menu = cx.new(|cx| Menu {
        shared: shared.clone(),
        place,
        active: items.iter().position(|i| i.chosen && !i.disabled),
        items,
        typed: String::new(),
        typed_at: None,
        focus: cx.focus_handle(),
        scroll: ScrollHandle::new(),
        pick: Rc::new(pick),
        done: false,
    });
    let focus = menu.read(cx).focus.clone();
    shared.tip.update(cx, |tip, cx| tip.dismiss(cx));
    shared.popups.update(cx, |popups, cx| popups.open(place, menu, Some(focus), window, cx));
}

impl Menu {
    /// Первая доступная строка из `order`.
    fn show(&mut self, mut order: impl Iterator<Item = usize>, cx: &mut Context<Self>) {
        if let Some(at) = order.find(|&i| !self.items[i].disabled) {
            self.active = Some(at);
            // Черты между строками тоже занимают место в списке.
            let lines = self.items[..=at].iter().filter(|i| i.line).count();
            self.scroll.scroll_to_item(at + lines);
            cx.notify();
        }
    }

    fn take(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.done || self.items.get(at).is_none_or(|i| i.disabled) {
            return;
        }
        self.done = true;
        self.shared.popups.update(cx, |popups, cx| popups.close(window, cx));
        // Сначала закрыть: выбранное может само открыть окно или забрать клавиши.
        let pick = Rc::clone(&self.pick);
        window.defer(cx, move |window, cx| pick(at, window, cx));
    }

    /// Одна и та же буква подряд перебирает строки на неё, разные — уточняют название.
    fn letter(&mut self, letter: &str, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        if self.typed_at.is_none_or(|at| now.saturating_duration_since(at) >= TYPING) {
            self.typed.clear();
        }
        self.typed_at = Some(now);
        self.typed.push_str(&letter.to_lowercase());
        let first = self.typed.chars().next();
        let same = self.typed.chars().all(|c| Some(c) == first);
        let sought: String = if same { first.into_iter().collect() } else { self.typed.clone() };
        let many = self.items.len();
        let from = match self.active {
            Some(at) if same => at + 1,
            Some(at) => at,
            None => 0,
        };
        let found: Vec<usize> = (0..many)
            .map(|i| (from + i) % many)
            .filter(|&i| self.items[i].words.to_lowercase().starts_with(&sought))
            .collect();
        self.show(found.into_iter(), cx);
    }

    fn key(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) {
        if key.modifiers.platform || key.modifiers.control {
            return;
        }
        // Пока меню открыто, клавиши только его.
        cx.stop_propagation();
        self.shared.motion.keyed(cx);
        let many = self.items.len();
        match key.key.as_str() {
            "down" => self.show(self.active.map_or(0, |a| a + 1)..many, cx),
            "up" => self.show((0..self.active.unwrap_or(many)).rev(), cx),
            "home" => self.show(0..many, cx),
            "end" => self.show((0..many).rev(), cx),
            "enter" => {
                if let Some(at) = self.active {
                    self.take(at, window, cx);
                }
            }
            "space" if self.typed.is_empty() => {
                if let Some(at) = self.active {
                    self.take(at, window, cx);
                }
            }
            "escape" | "tab" => self.shared.popups.update(cx, |popups, cx| popups.close(window, cx)),
            "space" => self.letter(" ", cx),
            name => match key.key_char.as_deref() {
                Some(typed) => self.letter(typed, cx),
                None if name.chars().count() == 1 => self.letter(name, cx),
                None => {}
            },
        }
    }
}

impl Render for Menu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.shared.theme(window);
        let marks = self.items.iter().any(|i| i.chosen || i.glyph.is_some());
        let wide = match self.place {
            Place::Under(anchor) => anchor.size.width,
            _ => px(0.),
        };
        let mut list = div()
            .id("menu")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|menu, e: &KeyDownEvent, window, cx| menu.key(&e.keystroke, window, cx)))
            .flex()
            .flex_col()
            .min_w(wide.max(px(160.)))
            .max_w(px(360.))
            .max_h(self.place.room(window.viewport_size()))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .p(px(5.))
            .text_size(px(size::FONT))
            .line_height(px(size::LINE));
        for (i, item) in self.items.iter().enumerate() {
            if item.line {
                list = list.child(div().flex_none().h(px(1.)).mx(px(9.)).my(px(2.)).bg(c.line));
            }
            let ink = if item.disabled { c.faint } else { c.ink };
            let mark = if item.chosen { Some(Icon::Ok) } else { item.glyph };
            let row = div()
                .id(("item", i))
                .aria_label(item.words.clone())
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .min_h(px(23.))
                .px(px(8.))
                .py(px(2.))
                .rounded(px(radius::BADGE))
                .text_color(ink)
                .when(self.active == Some(i), |d| d.bg(c.hl2))
                .when(marks, |d| d.child(div().flex_none().w(px(14.)).children(mark.map(|g| icon(g, 14., ink)))))
                .child(div().flex_1().min_w_0().truncate().child(item.words.clone()))
                .children(item.hint.clone().map(|hint| div().flex_none().pl_4().text_color(c.faint).child(hint)))
                .on_mouse_move(cx.listener(move |menu, _, _, cx| {
                    if !menu.items[i].disabled && menu.active != Some(i) {
                        menu.active = Some(i);
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |menu, _, window, cx| menu.take(i, window, cx)));
            list = list.child(row);
        }
        list
    }
}

/// Кнопка со списком выбора: показывает выбранное, по нажатию открывает варианты под собой.
#[derive(IntoElement)]
pub struct Choice {
    id: ElementId,
    shared: Shared,
    words: Vec<SharedString>,
    chosen: usize,
    pick: Pick,
}

impl Choice {
    pub fn new(
        id: impl Into<ElementId>,
        shared: &Shared,
        words: impl IntoIterator<Item = impl Into<SharedString>>,
        chosen: usize,
        pick: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        let words = words.into_iter().map(Into::into).collect();
        Self { id: id.into(), shared: shared.clone(), words, chosen, pick: Rc::new(pick) }
    }
}

impl RenderOnce for Choice {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let at = window.use_keyed_state((self.id.clone(), "at"), cx, |_, _| Rc::new(Cell::new(Bounds::default())));
        let at: Rc<Cell<Bounds<Pixels>>> = Rc::clone(at.read(cx));
        let seen = Rc::clone(&at);
        let current = self.words.get(self.chosen).cloned().unwrap_or_default();
        let (shared, words, chosen, pick) = (self.shared.clone(), self.words, self.chosen, self.pick);
        let open = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            let items = words.iter().enumerate().map(|(i, w)| Item::new(w.clone()).chosen(i == chosen)).collect();
            let pick = Rc::clone(&pick);
            menu(&shared, Place::Under(at.get()), items, move |i, window, cx| pick(i, window, cx), window, cx);
        };
        let watch = canvas(move |bounds, _, _| seen.set(bounds), |_, _, _, _| {});
        div()
            .relative()
            .flex_none()
            .child(watch.absolute().top_0().left_0().size_full())
            .child(Button::new(self.id, &self.shared, current).trail(Icon::Chevrons).small().on_click(open))
    }
}
