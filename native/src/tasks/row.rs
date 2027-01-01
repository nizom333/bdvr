//! Строка таблицы и её столбцы.
use bdvr::list::Mark;
use bdvr::rate::Level;
use bdvr::view::{Mode, Row, StepName};
use gpui::prelude::*;
use gpui::{AnyElement, Div, FontWeight, Hsla, SharedString, Window, div, px};

use crate::list::words::mode;
use crate::parts::{Icon, icon};
use crate::theme::{Theme, radius};

/// Высота строки задачи.
pub(super) const ROW: f32 = 28.;

/// Уже этого пути и слову режима не по месту: значок режима остаётся. Как в старом окне.
const NARROW: f32 = 1100.;

pub(super) fn narrow(window: &Window) -> bool {
    f32::from(window.viewport_size().width) <= NARROW
}

/// Столбцы: значок, номер, задача, что сейчас, путь, режим, сложность. Одни у строки и названий над ней.
pub(super) fn cells(window: &Window, cells: [AnyElement; 7]) -> Div {
    let narrow = self::narrow(window);
    let [sign, number, title, said, path, shown, signs] = cells;
    let fixed = |width: f32, child: AnyElement| div().flex_none().w(px(width)).overflow_hidden().child(child);
    let wide = |grow: f32, child: AnyElement| {
        div().flex_grow(grow).flex_shrink(1.).flex_basis(px(0.)).min_w_0().truncate().child(child)
    };
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(12.))
        .child(fixed(16., sign))
        .child(fixed(48., number))
        .child(wide(1.15, title))
        .child(wide(1., said))
        .when(!narrow, |d| d.child(fixed(84., path)))
        .child(fixed(if narrow { 14. } else { 116. }, shown).whitespace_nowrap())
        .child(fixed(if narrow { 48. } else { 68. }, signs))
}

/// Значок состояния и его цвет.
pub(super) fn sign(mark: Mark, c: Theme) -> (Icon, Hsla) {
    match mark {
        Mark::Yours => (Icon::Ask, c.youtx),
        Mark::Works => (Icon::Code, c.blue),
        Mark::Ready => (Icon::Wait, c.dim),
        Mark::Waits => (Icon::Link, c.dim),
        Mark::Own => (Icon::Me, c.dim),
        Mark::Later => (Icon::Later, c.dim),
        Mark::Done => (Icon::Ok, c.dim),
    }
}

/// Значок задачи: состояние, а у своей и проверяемой программой — свой.
pub(super) fn glyph(row: &Row, c: Theme) -> (Icon, Hsla) {
    match () {
        // «Делаю сам»: задача у человека, но очередь его не торопит.
        () if row.mine.is_some() => (Icon::Me, c.ink),
        () if row.mark == Mark::Works && row.program => (Icon::Tests, c.ink),
        () => sign(row.mark, c),
    }
}

pub(super) fn mode_icon(of: Mode) -> Icon {
    match of {
        Mode::Auto => Icon::Auto,
        Mode::Stop => Icon::Stop,
        Mode::Step => Icon::Step,
        Mode::Mine => Icon::Me,
    }
}

/// Путь задачи по веткам: сколько пройдено, где она сейчас и где остановится.
fn path(row: &Row, ink: Hsla, ahead: Hsla, c: Theme) -> Div {
    let at = match row.mark {
        Mark::Own => Some(0.),
        Mark::Done => None,
        _ => row.step.map(|step| f32::from(step.min(3)) * 22.),
    };
    // Черта стоит у самого начала шага, перед которым задача ждёт.
    let stops = [(StepName::Check, 18.), (StepName::Accept, 40.), (StepName::Merge, 62.)];
    let stops = stops.into_iter().filter(|(name, _)| row.stops.contains(name) || row.stop && *name == StepName::Merge);
    let marker = match row.mark {
        Mark::Yours | Mark::Own => c.you,
        _ if row.program => ink,
        _ => c.blue,
    };
    let line = |left: f32, width: f32, color: Hsla| {
        div().absolute().left(px(left)).top(px(5.)).w(px(width)).h(px(1.)).bg(color)
    };
    div()
        .relative()
        .w(px(84.))
        .h(px(11.))
        .children((0..11).map(|dash| line(dash as f32 * 8., 4., ahead)))
        .children(at.filter(|at| *at > 0.).map(|at| line(0., at, ink)))
        .children(stops.map(|(_, left)| div().absolute().left(px(left)).top_0().w(px(2.)).h(px(11.)).bg(c.you)))
        .children(at.map(|at| {
            div().absolute().left(px(at)).top(px(2.)).w(px(19.)).h(px(7.)).rounded(px(radius::BAR)).bg(marker)
        }))
}

/// `up` и `down` — выбраны ли соседи: вместе они выглядят одним куском.
pub(super) fn row(row: &Row, chosen: bool, up: bool, down: bool, c: Theme, window: &Window) -> Div {
    let (glyph, tone) = glyph(row, c);
    let ink = if chosen { c.btnt } else { c.ink };
    let dim = if chosen { c.btnt.opacity(0.85) } else { c.dim };
    let you = row.mark == Mark::Yours;
    let said = match () {
        () if chosen => c.btnt,
        () if you => c.youtx,
        () => c.dim,
    };
    let level = row.complexity.map(|level| match level {
        Level::Simple => Icon::Simple,
        Level::Medium => Icon::Medium,
        Level::Hard => Icon::Hard,
    });
    let signs = [row.bug.then_some(Icon::Bug), row.risky.then_some(Icon::Money), level];
    let text =
        |words: &str, color: Hsla| div().truncate().text_color(color).child(SharedString::from(words.to_owned()));
    let cells = cells(
        window,
        [
            icon(glyph, 14., if chosen { dim } else { tone }).into_any_element(),
            text(&row.number, dim).into_any_element(),
            text(&row.title, ink).font_weight(FontWeight::MEDIUM).into_any_element(),
            text(&row.words, said).when(you, |d| d.font_weight(FontWeight::MEDIUM)).into_any_element(),
            path(row, ink, if chosen { dim } else { c.faint }, c).into_any_element(),
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(icon(mode_icon(row.mode), 13., ink))
                .child(text(mode(row.mode), ink))
                .into_any_element(),
            div()
                .flex()
                .gap(px(5.))
                .children(signs.into_iter().flatten().map(|glyph| icon(glyph, 14., dim)))
                .into_any_element(),
        ],
    );
    let corner = px(radius::BADGE);
    cells
        .h(px(ROW))
        .mx(px(14.))
        .when(!up, |d| d.rounded_tl(corner).rounded_tr(corner))
        .when(!down, |d| d.rounded_bl(corner).rounded_br(corner))
        .when(chosen, |d| d.bg(c.btn))
        .when(!chosen, |d| d.hover(move |d| d.bg(c.wash)))
}
