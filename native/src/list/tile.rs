//! Плитка нынешнего шага: кто над задачей стоит, каким словом и сколько.
use bdvr::list::Mark;
use bdvr::view::{Mode, Row, StepName, View};
use gpui::prelude::*;
use gpui::{Animation, AnimationExt, Div, FontWeight, SharedString, Window, div, px};
use jiff::Timestamp;

use super::row::Widths;
use super::words;
use crate::parts::{Icon, icon, motion, step_icon};
use crate::theme::Theme;
use crate::words as say;

pub(super) fn minutes(secs: i64, since: Option<Timestamp>, now: Timestamp) -> i64 {
    (secs + since.map_or(0, |since| (now.as_second() - since.as_second()).max(0))) / 60
}

/// Номер шага с плиткой; `None` — никто над задачей не стоит.
pub fn current(row: &Row) -> Option<u8> {
    let held = matches!(row.mark, Mark::Yours | Mark::Works) || row.paused.is_some();
    (held && row.step != Some(4)).then(|| row.step.unwrap_or(0).min(3))
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tone {
    You,
    Agent,
    Program,
    Paused,
}

#[derive(PartialEq, Debug)]
pub struct Tile {
    pub tone: Tone,
    pub word: &'static str,
    pub under: String,
    pub glyph: Option<Icon>,
}

pub fn tile(view: &View, row: &Row, now: Timestamp) -> Option<Tile> {
    let step = current(row)?;
    let clock = |at: Timestamp| say::clock(at.as_second());
    let time =
        view.now.iter().find(|n| n.id == row.id).map(|n| words::minutes(minutes(n.time.secs, n.time.since, now)));
    let tile = |tone, word, under, glyph| Some(Tile { tone, word, under, glyph });
    if let Some(till) = row.paused {
        return tile(Tone::Paused, words::PAUSE, words::until(&clock(till)), Some(Icon::Pause));
    }
    let glyph = step_icon(words::STEPS[usize::from(step)].0);
    let word = words::WORKS[usize::from(step)];
    if row.mark != Mark::Yours {
        let tone = if row.program || step > 0 { Tone::Program } else { Tone::Agent };
        return tile(tone, word, time.unwrap_or_default(), Some(glyph));
    }
    let asked = view.asked.iter().rev().find(|a| a.task.as_ref() == Some(&row.id) && a.to.is_none());
    let under = asked.map(|a| clock(a.from)).or(time).unwrap_or_default();
    let plan = row.mode == Mode::Step && step == 0 && !row.asks && row.stops.contains(&StepName::Code);
    let (word, glyph) = match () {
        () if step == 3 => (words::LAND, None),
        () if row.held.is_some() => (words::HELD, None),
        () if plan => (words::PLAN, Some(Icon::Pause)),
        () if row.asks => (words::ASK, Some(Icon::Ask)),
        () => (words::STUCK, Some(Icon::Warn)),
    };
    tile(Tone::You, word, under, glyph)
}

/// Что под названием: у влитой — когда и сколько заняла.
pub(super) fn plate(c: &Theme, w: Widths, column: f32, tile: Tile, id: &str, window: &Window) -> Div {
    let (left, wide) = w.cell(column);
    let (back, ink) = match tile.tone {
        Tone::You => (c.you, c.yout),
        Tone::Agent => (c.blue, c.bluet),
        Tone::Program => (c.btn, c.btnt),
        Tone::Paused => (c.win.blend(c.blue.opacity(0.13)), c.blue),
    };
    // Полоска ходит, пока кто-то работает; в неактивном окне стоит.
    let run = matches!(tile.tone, Tone::Agent | Tone::Program).then(|| {
        let bar = div().absolute().left(px(9.)).bottom(px(5.)).w(px(12.)).h(px(2.)).rounded(px(1.)).bg(ink);
        if !window.is_window_active() {
            return bar.opacity(0.7).into_any_element();
        }
        let reach = wide - 9. - 12. - 9.;
        let go = Animation::new(motion::BUSY).repeat();
        let id = SharedString::from(format!("run-{id}"));
        bar.opacity(0.7)
            .with_animation(id, go, move |bar, t| bar.left(px(9. + reach * (1. - (2. * t - 1.).abs()))))
            .into_any_element()
    });
    let glyph = tile.glyph.filter(|_| !w.narrow);
    div()
        .absolute()
        .top_0()
        .left(px(left))
        .w(px(wide))
        .h_full()
        .flex()
        .flex_col()
        .pt(px(8.))
        .pl(px(if w.narrow { 5. } else { 9. }))
        .pr(px(4.))
        .overflow_hidden()
        .rounded(px(4.))
        .bg(back)
        .when(tile.tone == Tone::Paused, |d| d.border_1().border_color(c.blue))
        .text_color(ink)
        .text_size(px(12.))
        .line_height(px(15.))
        .whitespace_nowrap()
        .child(div().font_weight(FontWeight::MEDIUM).child(tile.word))
        .child(tile.under)
        .children(glyph.map(|g| div().absolute().top(px(7.)).right(px(6.)).child(icon(g, 13., ink.opacity(0.9)))))
        .children(run)
}
