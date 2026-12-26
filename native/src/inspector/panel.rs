//! Ширина инспектора и скрыт ли он: своё у каждого компьютера, рядом с памятью левой панели.
use std::path::PathBuf;

use gpui::prelude::*;
use gpui::{Context, Div, div, px};

use super::{Inspector, words};
use crate::theme::{Theme, radius, size};

pub const WIDTH: f32 = crate::theme::size::INSPECTOR;
pub const MIN: f32 = 280.;
pub const MAX: f32 = 520.;
/// Поле вокруг.
pub const MARGIN: f32 = 8.;
/// Уже этого окна инспектор стоит рядом, только если середине остаётся `MIDDLE`.
pub const WIDE: f32 = 1185.;
const MIDDLE: f32 = 560.;

pub struct Panel {
    width: f32,
    hidden: bool,
    file: Option<PathBuf>,
}

impl Panel {
    pub fn load(file: Option<PathBuf>) -> Self {
        let kept = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        let mut words = kept.split_whitespace();
        let width = words.next().and_then(|w| w.parse::<f32>().ok()).filter(|w| w.is_finite());
        let hidden = words.next() == Some("1");
        Self { width: width.map_or(WIDTH, |w| w.clamp(MIN, MAX)), hidden, file }
    }

    pub fn save(&self) {
        let Some(file) = &self.file else { return };
        if let Err(e) = std::fs::write(file, format!("{} {}", self.width, u8::from(self.hidden))) {
            eprintln!("ширина инспектора не запомнена: {e}");
        }
    }

    pub fn hidden(&self) -> bool {
        self.hidden
    }

    /// Ширина самой панели.
    pub fn width(&self) -> f32 {
        self.width
    }

    /// Помещается ли он рядом в окне шириной `wide`, где слева занято `left`.
    pub fn fits(&self, wide: f32, left: f32) -> bool {
        wide >= WIDE || wide - left - self.width - MARGIN >= MIDDLE
    }

    /// Сколько места справа занять.
    pub fn room(&self, wide: f32, left: f32) -> f32 {
        if self.hidden || !self.fits(wide, left) { 0. } else { self.width + MARGIN }
    }

    pub fn set_hidden(&mut self, hidden: bool) {
        self.hidden = hidden;
        self.save();
    }

    pub fn drag(&mut self, to: f32) {
        self.width = to.clamp(MIN, MAX);
    }

    pub fn reset(&mut self) {
        self.width = WIDTH;
        self.save();
    }
}

impl Inspector {
    /// Панель с прокруткой и краем вокруг того, что в ней показано.
    pub(super) fn framed(&mut self, id: String, c: Theme, slide: f32, body: Div, cx: &mut Context<Self>) -> Div {
        let scroll = self.scrolls.entry(id).or_default();
        let panel = div()
            .id("inspector-panel")
            .aria_label(words::NAME)
            .relative()
            .size_full()
            .overflow_hidden()
            .rounded(px(radius::PANEL))
            .bg(c.side)
            .line_height(px(size::LINE))
            .child(scroll.area("inspector", &c, body))
            .child(self.edge(cx));
        div().size_full().pr(px(MARGIN)).py(px(MARGIN)).when(slide > 0., |d| d.relative().left(px(slide))).child(panel)
    }
}
