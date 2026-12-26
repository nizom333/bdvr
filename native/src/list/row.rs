//! Строка списка: задача, режим и четыре шага — пройденные точками на линии, нынешний плиткой.
use bdvr::list::Mark;
use bdvr::view::{Mode, Row, View};
use gpui::prelude::*;
use gpui::{App, Div, FontWeight, Hsla, canvas, div, px};
use jiff::Timestamp;

use super::rails::{Rails, paint};
use super::tile::{current, minutes, plate, tile};
use super::words;
use crate::parts::{Icon, icon};
use crate::theme::{Theme, size};
use crate::words as say;

/// Высота строки и промежуток под ней и между клетками.
pub const HIGH: f32 = 50.;
pub const GAP: f32 = 3.;

/// Ширины колонок; `narrow` — от названий остаются значки.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Widths {
    pub narrow: bool,
    /// Совсем тесно: ни режима, ни кнопки сессии, иначе от названия остаётся буква.
    pub tight: bool,
    pub mode: f32,
    pub step: f32,
    pub merge: f32,
}

impl Widths {
    /// `room` — ширина середины окна.
    pub fn of(room: f32) -> Self {
        let narrow = room < 760.;
        let tight = room < 480.;
        let (mode, step, merge) = if narrow { (32., 56., 52.) } else { (114., 76., 66.) };
        Self { narrow, tight, mode, step, merge }
    }

    pub fn steps(&self) -> f32 {
        3. * self.step + self.merge + 3. * GAP
    }

    /// Левый край и ширина клетки; дробный `column` — плитка в пути.
    pub fn cell(&self, column: f32) -> (f32, f32) {
        let into_merge = (column - 2.).clamp(0., 1.);
        (column * (self.step + GAP), self.step + (self.merge - self.step) * into_merge)
    }
}

pub fn said(row: &Row, now: Timestamp) -> String {
    let merged = row.steps.get(3).and_then(|s| s.to).filter(|_| row.step == Some(4));
    let Some(at) = merged else { return row.words.clone() };
    let took = row.steps.iter().take(4).map(|s| minutes(s.time.secs, s.time.since, now)).sum();
    words::merged(&say::clock(at.as_second()), &words::minutes(took))
}

fn mode_cell(c: &Theme, row: &Row, w: Widths, back: Hsla) -> Div {
    let cell = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(5.))
        .w(px(w.mode))
        .h_full()
        .rounded(px(4.))
        .bg(back)
        .text_color(c.dim)
        .text_size(px(12.))
        .when(!w.narrow, |d| d.pl(px(9.)).pr(px(4.)))
        .when(w.narrow, |d| d.justify_center());
    if row.step == Some(4) || row.mark == Mark::Own {
        return cell;
    }
    // Эпик вливают вы и рискованное читаете: такая «сама» задача всё равно встанет.
    let shown = if row.mode == Mode::Auto && !row.stops.is_empty() { Mode::Stop } else { row.mode };
    let glyph = match shown {
        Mode::Auto => Icon::Auto,
        Mode::Stop => Icon::Stop,
        Mode::Step => Icon::Step,
        Mode::Mine => Icon::Me,
    };
    cell.child(icon(glyph, 13., c.dim))
        .when(!w.narrow, |d| d.child(div().min_w_0().truncate().child(words::mode(shown))))
}

pub struct Line<'a> {
    pub view: &'a View,
    pub row: &'a Row,
    pub now: Timestamp,
    pub widths: Widths,
    pub picked: bool,
    /// Место в списке после поиска, всего строк и номер последней влитой.
    pub at: usize,
    pub of: usize,
    pub done: Option<usize>,
    /// Где сейчас плитка: дробное число, пока она переезжает.
    pub column: Option<f32>,
    /// Очередь её пропустит: подпись цветом «вам».
    pub warn: bool,
}

impl Line<'_> {
    /// Клетки строки; `button` — кнопка сессии.
    pub fn render(self, c: &Theme, button: Option<gpui::AnyElement>, window: &gpui::Window, _: &App) -> Div {
        let Self { view, row, now, widths: w, picked, at, of, done, column, warn } = self;
        let back = if picked { c.tile.blend(c.hl) } else { c.tile };
        let you = warn || row.mark == Mark::Yours || row.paused.is_some();
        let title = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(row.title.clone()))
            .children(row.risky.then(|| icon(Icon::Money, 13., c.dim)));
        let said = div()
            .truncate()
            .text_size(px(size::SMALL))
            .line_height(px(size::SMALL_LINE))
            .text_color(if you { c.youtx } else { c.dim })
            .when(you, |d| d.font_weight(FontWeight::MEDIUM))
            .child(said(row, now));
        let text = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(2.))
            .pr(px(10.))
            .child(title.line_height(px(16.)))
            .child(said);
        let name = div()
            .relative()
            .flex()
            .flex_1()
            .items_center()
            .min_w_0()
            .h_full()
            .rounded(px(4.))
            .when(at == 0, |d| d.rounded_tl(px(12.)))
            .bg(back)
            .when(picked, |d| d.shadow(c.shs()).child(div().absolute().left_0().top_0().bottom_0().w(px(3.)).bg(c.ink)))
            .child(
                div()
                    .flex_none()
                    .w(px(32.))
                    .pl(px(12.))
                    .text_color(c.dim)
                    .whitespace_nowrap()
                    .child(row.number.clone()),
            )
            .child(text)
            .children(button.map(|b| div().flex_none().mr(px(7.)).child(b)));
        let cells = [w.step, w.step, w.step, w.merge]
            .map(|wide| div().flex_none().w(px(wide)).h_full().rounded(px(4.)).bg(c.tile));
        let taken = current(row);
        let merged = row.step == Some(4);
        let rails = Rails {
            passed: row.step.unwrap_or(0),
            taken,
            stops: words::STEPS.map(|(name, _)| !merged && row.stops.contains(&name)),
            first: at == 0,
            last: at + 1 == of,
            spine: done.map_or(-1, |done| done as isize - at as isize),
        };
        let theme = *c;
        let drawn = canvas(|_, _, _| {}, move |area, (), window, _| paint(&theme, w, &rails, area, window))
            .absolute()
            .size_full();
        let steps = div()
            .relative()
            .flex()
            .flex_none()
            .gap(px(GAP))
            .w(px(w.steps()))
            .h_full()
            .children(cells)
            .child(drawn)
            .children(
                tile(view, row, now).zip(column).map(|(tile, column)| plate(c, w, column, tile, &row.id, window)),
            );
        let mode = (!w.tight).then(|| mode_cell(c, row, w, back));
        div().flex().gap(px(GAP)).h(px(HIGH)).mr(px(9.)).child(name).children(mode).child(steps)
    }
}
