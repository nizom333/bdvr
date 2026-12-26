//! Подсказка, одна на окно. Появляется через 300 мс, у соседнего места — сразу; за край окна не выходит.
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{
    Anchor, App, Context, Entity, FontWeight, Pixels, Point, SharedString, Stateful, Task, Window, anchored, deferred,
    div, point, px,
};

use crate::theme::{radius, size};

pub const DELAY: Duration = Duration::from_millis(300);
/// Столько после ухода соседнее место показывает свою сразу.
const WARM: Duration = Duration::from_millis(300);

/// О чём подсказка: место, точка окна над ним и строки, первая — заголовок.
#[derive(Clone, PartialEq)]
struct Said {
    key: SharedString,
    at: Point<Pixels>,
    lines: Vec<SharedString>,
}

pub struct Tip {
    shown: Option<Said>,
    waiting: Option<(Said, Task<()>)>,
    left: Option<Instant>,
    dark: Option<bool>,
}

impl Tip {
    pub(super) fn new(dark: Option<bool>) -> Self {
        Self { shown: None, waiting: None, left: None, dark }
    }

    /// Что сейчас на экране.
    pub fn shown(&self) -> Option<&[SharedString]> {
        self.shown.as_ref().map(|s| s.lines.as_slice())
    }

    /// Указатель на месте `key`: повторный вызов только переносит подсказку и меняет слова.
    pub fn over(
        &mut self,
        key: impl Into<SharedString>,
        at: Point<Pixels>,
        lines: impl IntoIterator<Item = impl Into<SharedString>>,
        cx: &mut Context<Self>,
    ) {
        let said = Said { key: key.into(), at, lines: lines.into_iter().map(Into::into).collect() };
        let now = cx.background_executor().now();
        if self.shown.as_ref().is_some_and(|s| *s == said) {
            return;
        }
        let warm = self.shown.is_some() || self.left.is_some_and(|t| now.saturating_duration_since(t) < WARM);
        if warm {
            (self.shown, self.waiting) = (Some(said), None);
            cx.notify();
        } else if let Some((waiting, _)) = self.waiting.as_mut().filter(|(w, _)| w.key == said.key) {
            *waiting = said;
        } else {
            let timer = cx.background_executor().timer(DELAY);
            let show = cx.spawn(async move |tip, cx| {
                timer.await;
                // Окно закрылось — показывать негде.
                let _ = tip.update(cx, |tip, cx| {
                    tip.shown = tip.waiting.take().map(|w| w.0);
                    cx.notify();
                });
            });
            self.waiting = Some((said, show));
        }
    }

    /// Указатель ушёл с места `key`.
    pub fn leave(&mut self, key: &str, cx: &mut Context<Self>) {
        if self.waiting.as_ref().is_some_and(|w| w.0.key == key) {
            self.waiting = None;
        }
        if self.shown.as_ref().is_some_and(|s| s.key == key) {
            self.shown = None;
            self.left = Some(cx.background_executor().now());
            cx.notify();
        }
    }

    /// Убирает подсказку совсем: начали тащить или крутить.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        self.waiting = None;
        self.left = None;
        if self.shown.take().is_some() {
            cx.notify();
        }
    }
}

/// Подсказка у элемента: появляется у указателя.
pub fn hint(element: Stateful<gpui::Div>, tip: &Entity<Tip>, lines: Vec<SharedString>) -> Stateful<gpui::Div> {
    let tip = tip.clone();
    let key: SharedString = lines.join("\n").into();
    element.on_hover(move |over: &bool, window: &mut Window, cx: &mut App| {
        let at = window.mouse_position();
        tip.update(cx, |tip, cx| match over {
            true => tip.over(key.clone(), at, lines.clone(), cx),
            false => tip.leave(&key, cx),
        });
    })
}

impl Render for Tip {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let c = super::theme(self.dark, window);
        let Some(said) = &self.shown else { return div() };
        let bubble = div()
            .flex()
            .flex_col()
            .max_w(px(360.))
            .px(px(10.))
            .py(px(6.))
            .rounded(px(radius::BUTTON))
            .bg(c.btn)
            .text_color(c.btnt)
            .text_size(px(12.))
            .line_height(px(17.))
            .font_family(".SystemUIFont")
            .shadow(c.sh())
            .children(said.lines.iter().enumerate().map(|(i, line)| {
                div()
                    .when(i == 0, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .text_size(px(size::FONT - 1.))
                    .child(line.clone())
            }));
        let at = anchored()
            .position(point(said.at.x, said.at.y - px(12.)))
            .anchor(Anchor::BottomCenter)
            .snap_to_window_with_margin(px(6.))
            .child(bubble);
        // Выше всплывающего: подсказка бывает и у того, что в нём.
        div().child(deferred(at).with_priority(1000))
    }
}
