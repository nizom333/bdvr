//! Плитка шага пути: значок и название; где задача сейчас — крупнее и в цвете того, кто занят.
use bdvr::view::{State, StepName};
use gpui::prelude::*;
use gpui::{ElementId, FontWeight, Hsla, SharedString, Window, div, px};

use super::{Icon, icon, motion};
use crate::theme::{Theme, radius, size};

/// Один значок везде значит один и тот же шаг (`shots/Motion.png`).
pub fn step_icon(step: StepName) -> Icon {
    match step {
        StepName::Code => Icon::Code,
        StepName::Check => Icon::Check,
        StepName::Accept => Icon::Accept,
        StepName::Merge => Icon::Merge,
        StepName::Review => Icon::Review,
        StepName::Run => Icon::Final,
        StepName::Base => Icon::Develop,
        StepName::Release => Icon::Release,
        StepName::Live => Icon::Main,
    }
}

#[derive(IntoElement)]
pub struct StepTile {
    /// Ждёт лимита: вместо заливки — обводка.
    held: bool,
    /// Подпись под плиткой не нужна: места нет.
    bare: bool,
    id: ElementId,
    step: StepName,
    state: State,
    words: SharedString,
    /// Занят программой, а не агентом.
    program: bool,
    busy: bool,
    theme: Theme,
}

impl StepTile {
    pub fn new(
        id: impl Into<ElementId>,
        theme: Theme,
        step: StepName,
        state: State,
        words: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            step,
            state,
            words: words.into(),
            program: false,
            busy: false,
            held: false,
            bare: false,
            theme,
        }
    }

    pub fn program(mut self, program: bool) -> Self {
        self.program = program;
        self
    }

    pub fn held(mut self, held: bool) -> Self {
        self.held = held;
        self
    }

    pub fn bare(mut self, bare: bool) -> Self {
        self.bare = bare;
        self
    }

    /// Вокруг значка расходится кольцо.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }
}

impl RenderOnce for StepTile {
    fn render(self, window: &mut Window, _: &mut gpui::App) -> impl IntoElement {
        let c = self.theme;
        let (back, ink): (Hsla, Hsla) = match self.state {
            State::Now if self.held => (c.pop, c.blue),
            State::Now if self.program => (c.btn, c.btnt),
            State::Now => (c.blue, c.bluet),
            State::You => (c.you, c.yout),
            State::Done => (c.btn, c.btnt),
            State::Ahead => (c.pop, c.dim),
        };
        let here = matches!(self.state, State::Now | State::You);
        let side = if here { size::STEP_NOW } else { size::STEP };
        let ring = self.busy.then(|| {
            let ring = div().absolute().rounded(px(radius::BUTTON)).border_2().border_color(back);
            motion::ring((self.id.clone(), "ring"), ring, 5., window)
        });
        let tile = div()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .size(px(side))
            .rounded(px(radius::BUTTON_SMALL))
            .bg(back)
            .when(self.held, |d| d.border_2().border_color(c.blue))
            .shadow(c.shs())
            .child(icon(step_icon(self.step), if here { 16. } else { 14. }, ink))
            .children(ring);
        div()
            .flex()
            .flex_col()
            .items_center()
            .min_w_0()
            .gap(px(2.))
            .child(div().flex().items_center().h(px(29.)).child(tile))
            .child(
                div()
                    .max_w_full()
                    .truncate()
                    .text_size(px(size::SMALL))
                    .line_height(px(size::SMALL_LINE))
                    .text_color(if here { c.ink } else { c.dim })
                    .when(here, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .when(self.bare, |d| d.invisible())
                    .child(self.words),
            )
    }
}
