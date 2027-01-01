//! Поле ввода в одну и в несколько строк: курсор, выделение, буфер обмена, отмена и набор с составлением букв.
mod edit;
mod element;
mod ime;
mod keys;

use gpui::prelude::*;
use gpui::{
    App, ClipboardItem, Context, CursorStyle, EventEmitter, FocusHandle, Focusable, KeyDownEvent, MouseButton, Pixels,
    Point, SharedString, Window, div, px,
};

use super::Shared;
use crate::theme::{radius, size, tty};
use edit::History;
use element::{Field, Laid};

/// Что случилось с полем.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Typed {
    Changed,
    /// `Enter` в одной строке, `⌘Enter` в нескольких.
    Submit,
}

pub struct Input {
    shared: Shared,
    focus: FocusHandle,
    text: String,
    placeholder: SharedString,
    name: SharedString,
    /// Меньше и больше строк на виду; нет — поле в одну строку.
    rows: Option<(usize, usize)>,
    /// Выделенное в байтах; курсор — конец, а при `reversed` начало.
    sel: std::ops::Range<usize>,
    reversed: bool,
    /// Что ещё составляется.
    marked: Option<std::ops::Range<usize>>,
    history: History,
    selecting: bool,
    /// Откуда считать шаг вверх и вниз.
    goal: Option<Pixels>,
    laid: Option<Laid>,
    scroll: Point<Pixels>,
    /// Курсор двигали: поле прокручивается за ним.
    follow: bool,
    popped: bool,
    bare: bool,
    console: bool,
    /// Кегль и высота строки: крупное поле названия.
    sized: (f32, f32),
}

impl EventEmitter<Typed> for Input {}

impl Focusable for Input {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Input {
    /// `name` — имя для VoiceOver.
    pub fn new(shared: &Shared, name: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        Self {
            shared: shared.clone(),
            focus: cx.focus_handle().tab_stop(true),
            text: String::new(),
            placeholder: SharedString::default(),
            name: name.into(),
            rows: None,
            sel: 0..0,
            reversed: false,
            marked: None,
            history: History::default(),
            selecting: false,
            goal: None,
            laid: None,
            scroll: Point::default(),
            follow: true,
            popped: false,
            bare: false,
            console: false,
            sized: (size::FONT, size::LINE),
        }
    }

    /// Поле на цветной карточке: фон белый, а не цвета плитки.
    pub fn popped(mut self) -> Self {
        self.popped = true;
        self
    }

    /// Без своей подложки и полей: поле лежит в чужой плитке.
    pub fn bare(mut self) -> Self {
        self.bare = true;
        self
    }

    /// Строка ввода под терминалом: моноширинная и светлая на тёмном в обоих оформлениях.
    pub fn console(mut self) -> Self {
        (self.bare, self.console) = (true, true);
        self.sized = (12.5, 19.);
        self
    }

    pub fn sized(mut self, text: f32, line: f32) -> Self {
        self.sized = (text, line);
        self
    }

    pub(crate) fn set_placeholder(&mut self, words: &'static str, cx: &mut Context<Self>) {
        self.placeholder = words.into();
        cx.notify();
    }

    pub fn placeholder(mut self, words: impl Into<SharedString>) -> Self {
        self.placeholder = words.into();
        self
    }

    /// Несколько строк: растёт от `least` до `most`, дальше прокручивается.
    pub fn lines(mut self, least: usize, most: usize) -> Self {
        self.rows = Some((least, most.max(least)));
        self
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn selected(&self) -> &str {
        &self.text[self.sel.clone()]
    }

    /// Набирает вместо всего, что было: прежнее возвращает отмена.
    pub(crate) fn type_over(&mut self, text: &str, window: &Window, cx: &mut Context<Self>) {
        self.history.moved();
        let text = self.clean(text);
        self.replace(0..self.text.len(), &text, window, cx);
    }

    /// Заменяет всё: отменять после этого нечего.
    pub fn set_text(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.text = self.clean(&text.into());
        self.sel = self.text.len()..self.text.len();
        (self.reversed, self.marked, self.history, self.follow) = (false, None, History::default(), true);
        cx.notify();
    }

    /// Переносы приходят разные, а в одной строке им места нет.
    fn clean(&self, text: &str) -> String {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        if self.rows.is_some() { text } else { text.replace('\n', " ") }
    }

    fn cursor(&self) -> usize {
        if self.reversed { self.sel.start } else { self.sel.end }
    }

    /// Ставит курсор; `extend` — тянет за ним выделение.
    fn go(&mut self, to: usize, extend: bool, window: &Window, cx: &mut Context<Self>) {
        let anchor = if self.reversed { self.sel.end } else { self.sel.start };
        let anchor = if extend { anchor } else { to };
        (self.sel, self.reversed) = (anchor.min(to)..anchor.max(to), to < anchor);
        (self.marked, self.goal, self.follow) = (None, None, true);
        self.history.moved();
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    /// Ставит `new` вместо `range` и запоминает, как было.
    fn replace(&mut self, range: std::ops::Range<usize>, new: &str, window: &Window, cx: &mut Context<Self>) {
        let composed = self.marked.take().is_some();
        if range.is_empty() && new.is_empty() {
            return;
        }
        // Составленные буквы уже запомнены в начале набора.
        if !composed {
            self.history.before(&self.text, &self.sel, &range, new);
        }
        self.text.replace_range(range.clone(), new);
        let end = range.start + new.len();
        (self.sel, self.reversed, self.goal, self.follow) = (end..end, false, None, true);
        self.changed(window, cx);
    }

    fn changed(&mut self, window: &Window, cx: &mut Context<Self>) {
        window.notify_text_input_changed(&self.focus);
        cx.emit(Typed::Changed);
        cx.notify();
    }

    fn insert(&mut self, new: &str, window: &Window, cx: &mut Context<Self>) {
        let new = self.clean(new);
        self.replace(self.marked.clone().unwrap_or(self.sel.clone()), &new, window, cx);
    }

    fn erase(&mut self, to: usize, window: &Window, cx: &mut Context<Self>) {
        let range = if self.sel.is_empty() {
            let at = self.cursor();
            at.min(to)..at.max(to)
        } else {
            self.sel.clone()
        };
        self.replace(range, "", window, cx);
    }

    fn copy(&self, cx: &mut Context<Self>) {
        if !self.sel.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(self.selected().to_owned()));
        }
    }

    fn back_or_again(&mut self, again: bool, window: &Window, cx: &mut Context<Self>) {
        if self.history.step(again, &mut self.text, &mut self.sel) {
            (self.reversed, self.marked, self.goal, self.follow) = (false, None, None, true);
            self.changed(window, cx);
        }
    }
}

impl Render for Input {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.shared.theme(window);
        let focused = self.focus.is_focused(window);
        let back = if self.popped { c.pop } else { c.tile };
        let (ink, faint) = match self.console {
            true => (gpui::rgb(tty::TEXT).into(), gpui::rgb(tty::DIM).into()),
            false => (c.ink, c.faint),
        };
        super::reach::follow(div().id(("input", cx.entity_id())))
            .role(gpui::Role::TextInput)
            .aria_label(self.name.clone())
            .debug_selector({
                let name = self.name.clone();
                move || name.to_string()
            })
            .track_focus(&self.focus)
            .key_context(super::FIELD)
            .w_full()
            .min_w_0()
            .when(!self.bare, |d| {
                d.px(px(11.))
                    .py(px(5.))
                    .rounded(px(radius::CARD))
                    .border_1()
                    .border_color(if focused { c.blue } else { back })
                    .bg(back)
            })
            .text_color(ink)
            .text_size(px(self.sized.0))
            .line_height(px(self.sized.1))
            .when(self.console, |d| d.font_family("Menlo"))
            .cursor(CursorStyle::IBeam)
            .block_mouse_except_scroll()
            .on_key_down(cx.listener(|input, e: &KeyDownEvent, window, cx| input.key(&e.keystroke, window, cx)))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::release))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::release))
            .on_scroll(cx.listener(Self::wheel))
            .child(Field { input: cx.entity(), placeholder: faint, caret: c.blue })
    }
}
