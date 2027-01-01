//! Кнопка: обычная, главная, занятая и недоступная. Нажатая сразу чуть меньше.
use gpui::prelude::*;
use gpui::{App, ClickEvent, ElementId, FocusHandle, FontWeight, MouseButton, Role, SharedString, Window, div, px};

use super::motion::{self, O, PRESS, Tween};
use super::{Icon, Shared, icon, reach, tip};
use crate::theme::{radius, size};

type Click = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    shared: Shared,
    words: SharedString,
    name: Option<SharedString>,
    glyph: Option<Icon>,
    trail: Option<Icon>,
    tight: bool,
    primary: bool,
    agent: bool,
    quiet: bool,
    /// Строка во всю ширину с пояснением справа.
    row: Option<SharedString>,
    busy: bool,
    disabled: bool,
    height: f32,
    /// Растянута на всё место в ряду.
    wide: bool,
    /// Своя подложка: кнопка на цветной карточке.
    back: Option<gpui::Hsla>,
    click: Option<Click>,
    focus: Option<FocusHandle>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>, shared: &Shared, words: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            shared: shared.clone(),
            words: words.into(),
            name: None,
            glyph: None,
            trail: None,
            tight: false,
            primary: false,
            agent: false,
            quiet: false,
            row: None,
            busy: false,
            disabled: false,
            height: size::BUTTON,
            wide: false,
            back: None,
            click: None,
            focus: None,
        }
    }

    pub fn icon(mut self, glyph: Icon) -> Self {
        self.glyph = Some(glyph);
        self
    }

    /// Значок после слов: так отмечена кнопка со списком.
    pub fn trail(mut self, glyph: Icon) -> Self {
        self.trail = Some(glyph);
        self
    }

    /// Поля и буквы поменьше: две такие кнопки встают в ряд на узкой панели.
    pub fn tight(mut self) -> Self {
        self.tight = true;
        self
    }

    /// Имя для VoiceOver и подсказка — нужно кнопке из одного значка.
    pub fn name(mut self, name: impl Into<SharedString>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Во всю ширину: значок и слова слева, `hint` — справа.
    pub fn row(mut self, hint: impl Into<SharedString>) -> Self {
        self.row = Some(hint.into());
        self
    }

    pub fn primary(mut self) -> Self {
        self.primary = true;
        self
    }

    /// Поручение модели: синяя.
    pub fn agent(mut self) -> Self {
        self.agent = true;
        self
    }

    /// Без своей подложки: кнопка из одного значка в общей группе.
    pub fn quiet(mut self) -> Self {
        self.quiet = true;
        self.height = 26.;
        self
    }

    /// Поручение идёт: значок крутится, второй раз не нажать.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn wide(mut self) -> Self {
        self.wide = true;
        self
    }

    pub fn back(mut self, color: gpui::Hsla) -> Self {
        self.back = Some(color);
        self
    }

    pub fn small(mut self) -> Self {
        self.height = size::BUTTON_SMALL;
        self
    }

    pub fn large(mut self) -> Self {
        self.height = size::BUTTON_LARGE;
        self
    }

    /// Ручка клавиатуры снаружи: вернуть её к кнопке, которой сейчас нет.
    pub fn track(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }

    pub fn on_click(mut self, click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.click = Some(Box::new(click));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = self.shared.theme(window);
        let press = window.use_keyed_state((self.id.clone(), "press"), cx, |_, _| Tween::new(0., PRESS, O));
        let pressed = press.read(cx).frame(window, cx);
        let live = !self.disabled && !self.busy;
        let (back, over, ink) = match self.primary {
            _ if self.agent => (c.blue, c.blue.blend(c.win.opacity(0.16)), c.bluet),
            true => (c.btn, c.btn.blend(c.win.opacity(0.16)), c.btnt),
            false if self.quiet => (gpui::transparent_black(), c.hl, c.ink),
            false => (c.tile2, c.hovered(c.win, 0.15), c.ink),
        };
        let (back, over) = match self.back {
            Some(own) => (own, c.hovered(own, 0.08)),
            None => (back, over),
        };
        let (corner, side, text) = match self.height {
            h if h < size::BUTTON && !self.quiet => (radius::BUTTON_SMALL, 9., 12.),
            h if h > size::BUTTON => (radius::GROUP, 15., size::FONT),
            _ => (radius::BUTTON, 12., size::FONT),
        };
        let (side, text) = if self.tight { (8., 12.) } else { (side, text) };
        let trail = self.trail.map(|g| div().relative().child(icon(g, 11., ink)));
        let alone = self.words.is_empty();
        let glyph = if self.busy { Some(Icon::Update) } else { self.glyph }.map(|g| {
            let mark = icon(g, if self.row.is_some() { 16. } else { 14. }, ink);
            if self.busy { motion::spin((self.id.clone(), "spin"), mark, window) } else { mark.into_any_element() }
        });
        // Сжимается только фон: соседи и надпись с места не сходят.
        let plate = div()
            .absolute()
            .top(px(pressed * self.height * 0.015))
            .bottom(px(pressed * self.height * 0.015))
            .left(px(pressed * 1.5))
            .right(px(pressed * 1.5))
            .rounded(px(corner))
            .bg(back)
            .when(live, |d| d.group_hover("button", move |d| d.bg(over)));
        let name = self.name.clone().unwrap_or_else(|| self.words.clone());
        let (motion, down, up) = (self.shared.motion.clone(), press.clone(), press);
        let aim = move |press: &gpui::Entity<Tween>, to: f32, window: &mut Window, cx: &mut App| {
            let (now, still) = (cx.background_executor().now(), motion.still(window, cx));
            press.update(cx, |press, cx| {
                press.aim(to, now, still);
                cx.notify();
            });
        };
        let release = aim.clone();
        let button = div()
            .id(self.id)
            .group("button")
            .rounded(px(corner))
            .relative()
            .flex()
            .flex_none()
            .when(self.wide, |d| d.flex_1().min_w_0())
            .items_center()
            .justify_center()
            .gap(px(6.))
            .h(px(self.height))
            .min_w(px(if self.quiet { size::BUTTON } else { self.height }))
            .when(!alone, |d| d.px(px(side)))
            .text_size(px(text))
            .text_color(ink)
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap()
            .block_mouse_except_scroll()
            .when(self.disabled, |d| d.opacity(0.42))
            .child(plate)
            .children(glyph)
            .when(!alone, |d| {
                d.child(
                    div().relative().when(self.row.is_some(), |d| d.flex_1().min_w_0().truncate()).child(self.words),
                )
            })
            .children(trail)
            .when_some(self.row, |d, hint| {
                let hint_box =
                    div().relative().text_size(px(size::SMALL)).font_weight(FontWeight::NORMAL).opacity(0.72);
                d.w_full().px(px(9.)).gap(px(8.)).child(hint_box.child(hint))
            })
            .when(live, |d| {
                d.on_mouse_down(MouseButton::Left, move |_, window, cx| aim(&down, 1., window, cx))
                    .on_mouse_up(MouseButton::Left, {
                        let (release, up) = (release.clone(), up.clone());
                        move |_, window, cx| release(&up, 0., window, cx)
                    })
                    .on_mouse_up_out(MouseButton::Left, move |_, window, cx| release(&up, 0., window, cx))
            })
            .when_some(self.click.filter(|_| live), |d, click| d.on_click(click));
        // Занятая и недоступная не останавливает Tab, но названа.
        let button = match live {
            true => reach(button, Role::Button, name, c.blue.opacity(0.7)),
            false => super::named(button, Role::Button, name),
        };
        let button = match self.focus {
            Some(focus) => button.track_focus(&focus.tab_index(0).tab_stop(live)),
            None => button,
        };
        match self.name {
            Some(name) => tip::hint(button, &self.shared.tip, vec![name]),
            None => button,
        }
    }
}
