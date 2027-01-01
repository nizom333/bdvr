//! Переключатели: тумблер «да — нет» и выбор одного из нескольких.
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, ElementId, FontWeight, Hsla, Role, SharedString, Toggled, Window, div, px};

use super::motion::{E, SWITCH, Tween};
use super::reach;
use super::{Icon, Shared, icon};
use crate::theme::{radius, size};

type Toggle = Box<dyn Fn(bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Switch {
    id: ElementId,
    shared: Shared,
    name: SharedString,
    on: bool,
    small: bool,
    change: Option<Toggle>,
}

impl Switch {
    pub fn new(id: impl Into<ElementId>, shared: &Shared, name: impl Into<SharedString>, on: bool) -> Self {
        Self { id: id.into(), shared: shared.clone(), name: name.into(), on, small: false, change: None }
    }

    /// Как в заголовке раздела.
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    pub fn on_change(mut self, change: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.change = Some(Box::new(change));
        self
    }
}

impl RenderOnce for Switch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = self.shared.theme(window);
        let on = self.on;
        let goal = if on { 1. } else { 0. };
        let slide = window.use_keyed_state((self.id.clone(), "slide"), cx, |_, _| Tween::new(goal, SWITCH, E));
        let (now, still) = (cx.background_executor().now(), self.shared.motion.still(window, cx));
        let tween = slide.update(cx, |slide, _| {
            slide.aim(goal, now, still);
            *slide
        });
        let at = tween.frame(window, cx);
        let ((width, height), round) =
            if self.small { (size::SWITCH_SMALL, size::KNOB_SMALL) } else { (size::SWITCH, size::KNOB) };
        let knob = div()
            .absolute()
            .top(px((height - round) / 2.))
            .left(px(2. + at * (width - round - 4.)))
            .size(px(round))
            .rounded_full()
            .bg(if on { c.btnt } else { gpui::white() })
            .shadow(c.shs());
        reach(div().id(self.id), Role::Switch, self.name, c.blue.opacity(0.7))
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .relative()
            .flex_none()
            .w(px(width))
            .h(px(height))
            .rounded_full()
            .bg(if on { c.btn } else { c.ink.opacity(0.24) })
            .child(knob)
            .when_some(self.change, |d, change| d.on_click(move |_, window, cx| change(!on, window, cx)))
    }
}

type Pick = Rc<dyn Fn(usize, &mut Window, &mut App)>;

#[derive(Default)]
struct Choice {
    words: SharedString,
    glyph: Option<Icon>,
    bars: Option<usize>,
    note: Option<SharedString>,
    name: Option<SharedString>,
    swatch: Option<Hsla>,
}

#[derive(IntoElement)]
pub struct Segmented {
    id: ElementId,
    shared: Shared,
    choices: Vec<Choice>,
    chosen: usize,
    tight: bool,
    roomy: bool,
    pick: Option<Pick>,
}

impl Segmented {
    pub fn new(id: impl Into<ElementId>, shared: &Shared, chosen: usize) -> Self {
        Self {
            id: id.into(),
            shared: shared.clone(),
            choices: Vec::new(),
            chosen,
            tight: false,
            roomy: false,
            pick: None,
        }
    }

    pub fn choice(mut self, words: impl Into<SharedString>, glyph: Option<Icon>) -> Self {
        self.choices.push(Choice { words: words.into(), glyph, ..Choice::default() });
        self
    }

    /// Вариант одним значком: слова слышит только VoiceOver.
    pub fn glyph(mut self, name: impl Into<SharedString>, glyph: Icon) -> Self {
        self.choices.push(Choice { glyph: Some(glyph), name: Some(name.into()), ..Choice::default() });
        self
    }

    /// Узкие поля: когда в ряду тесно.
    pub fn tight(mut self) -> Self {
        self.tight = true;
        self
    }

    /// Как в настройках: и у короткого слова клетка не узкая.
    pub fn roomy(mut self) -> Self {
        self.roomy = true;
        self
    }

    /// Имя последнего варианта для VoiceOver, когда по одному слову не понять, о чём он.
    pub fn called(mut self, name: impl Into<SharedString>) -> Self {
        if let Some(last) = self.choices.last_mut() {
            last.name = Some(name.into());
        }
        self
    }

    /// Цветной квадрат перед словами последнего варианта.
    pub fn swatch(mut self, color: Hsla) -> Self {
        if let Some(last) = self.choices.last_mut() {
            last.swatch = Some(color);
        }
        self
    }

    /// Черты после последнего варианта: сколько раз он позовёт; 0 — прочерк.
    pub fn bars(mut self, bars: usize) -> Self {
        if let Some(last) = self.choices.last_mut() {
            last.bars = Some(bars);
        }
        self
    }

    /// Приглушённое после слов последнего варианта: во сколько это будет.
    pub fn note(mut self, note: impl Into<SharedString>) -> Self {
        if let Some(last) = self.choices.last_mut() {
            last.note = Some(note.into());
        }
        self
    }

    pub fn on_pick(mut self, pick: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.pick = Some(Rc::new(pick));
        self
    }
}

impl RenderOnce for Segmented {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let c = self.shared.theme(window);
        let choices =
            self.choices.into_iter().enumerate().map(|(i, Choice { words, glyph, bars, note, name, swatch })| {
                let on = i == self.chosen;
                let ink = if on { c.ink } else { c.dim };
                let pick = self.pick.clone();
                let said = name.clone().unwrap_or_else(|| words.clone());
                reach(div().id(i), Role::RadioButton, said, c.blue.opacity(0.7))
                    .aria_selected(on)
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(size::BUTTON_SMALL))
                    .px(px(match (self.tight, words.is_empty()) {
                        (_, true) => 5.,
                        (true, false) => 6.,
                        _ => 10.,
                    }))
                    .when(self.roomy, |d| d.min_w(px(36.)).justify_center())
                    .rounded(px(radius::BUTTON_SMALL))
                    .text_color(ink)
                    .font_weight(FontWeight::MEDIUM)
                    .whitespace_nowrap()
                    .when(on, |d| d.bg(c.seg).shadow(c.shs()))
                    .when(!on, |d| d.hover(move |d| d.text_color(c.ink)))
                    .children(swatch.map(|color| div().flex_none().size(px(13.)).rounded(px(3.5)).bg(color)))
                    .children(glyph.map(|g| icon(g, 14., ink)))
                    .when(!words.is_empty(), |d| d.child(words))
                    .children(note.map(|note| div().font_weight(FontWeight::NORMAL).text_color(c.dim).child(note)))
                    .children(bars.map(|bars| {
                        let bar = move || match bars {
                            0 => div().w(px(9.)).h(px(2.)).bg(c.faint),
                            _ => div().w(px(3.)).h(px(11.)).bg(c.you),
                        };
                        div().flex().gap(px(2.)).children((0..bars.max(1)).map(|_| bar().rounded(px(radius::BAR))))
                    }))
                    .when_some(pick, |d, pick| d.on_click(move |_, window, cx| pick(i, window, cx)))
            });
        div()
            .id(self.id)
            .flex()
            .flex_none()
            .gap(px(1.))
            .p(px(2.))
            .rounded(px(radius::GROUP))
            .bg(c.tile2)
            .children(choices)
    }
}
