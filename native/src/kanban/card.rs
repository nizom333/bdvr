//! Карточка задачи: что с ней, номер, метки, срок и кнопка сессии.
use bdvr::forecast::{Ahead, What};
use bdvr::list::Mark;
use bdvr::view::{Row, View};
use gpui::prelude::*;
use gpui::{App, BoxShadow, Div, FontWeight, Hsla, SharedString, div, point, px};
use jiff::Timestamp;

use super::words;
use crate::parts::{Button, Icon, Shared, icon};
use crate::theme::{Theme, size};
use crate::words as say;

/// Значок состояния и его цвет.
fn sign(row: &Row, c: &Theme) -> (Icon, Hsla) {
    let ink = if row.mark == Mark::Yours { c.yout } else { c.ink };
    if row.mine.is_some() {
        return (Icon::Me, ink);
    }
    let glyph = match row.mark {
        Mark::Yours => Icon::Ask,
        Mark::Works if row.program => Icon::Check,
        Mark::Works => return (Icon::Code, c.blue),
        Mark::Ready => Icon::Wait,
        Mark::Waits => Icon::Link,
        Mark::Own => Icon::Me,
        Mark::Later => Icon::Later,
        Mark::Done => Icon::Ok,
    };
    (glyph, ink)
}

pub(crate) fn marks(row: &Row) -> Vec<Icon> {
    use bdvr::rate::Level;
    let level = row.complexity.map(|l| match l {
        Level::Simple => Icon::Simple,
        Level::Medium => Icon::Medium,
        Level::Hard => Icon::Hard,
    });
    let mode = match () {
        () if row.mark == Mark::Own => Icon::Me,
        () if row.stop || !row.stops.is_empty() => Icon::Stop,
        () => Icon::Auto,
    };
    let flags = [row.bug.then_some(Icon::Bug), row.risky.then_some(Icon::Money), level, Some(mode)];
    flags.into_iter().flatten().collect()
}

fn ahead<'a>(view: &'a View, id: &str) -> Option<&'a Ahead> {
    let mut all = view.forecast.iter().flat_map(|f| f.places.iter().flatten());
    all.find(|a| matches!(&a.what, What::Task(t) if t == id))
}

/// Сколько секунд осталось идущей, целыми минутами вверх.
fn left(view: &View, row: &Row, now: Timestamp) -> Option<(i64, bool)> {
    let ahead = ahead(view, &row.id).filter(|_| row.mark == Mark::Works)?;
    let secs = ahead.to.on(now).as_second() - now.as_second();
    Some(((secs + 59).div_euclid(60).max(1) * 60, ahead.rough))
}

/// Что карточка говорит о сроке: ждущая человека — с какого часа, идущая — сколько ещё.
pub fn time(view: &View, row: &Row, now: Timestamp) -> Option<String> {
    if row.mark == Mark::Yours {
        let asked = view.asked.iter().find(|a| a.task.as_ref() == Some(&row.id) && a.to.is_none())?;
        return Some(words::since(&say::clock(asked.from.as_second())));
    }
    left(view, row, now).map(|(secs, rough)| words::left(secs, rough))
}

/// Пройденная доля шага.
fn share(view: &View, row: &Row, now: Timestamp) -> Option<f32> {
    let step = row.steps.get(usize::from(row.step?))?;
    let (left, _) = left(view, row, now)?;
    let done = step.time.secs + step.time.since.map_or(0, |since| (now.as_second() - since.as_second()).max(0));
    Some(done as f32 / (done + left).max(1) as f32)
}

/// Черта у края: перед каким-то шагом задачу остановят.
fn tick(c: &Theme) -> Div {
    div().absolute().top(px(8.)).right(px(-1.)).w(px(4.)).h(px(22.)).rounded(px(2.)).bg(c.you)
}

pub(super) struct Card<'a> {
    pub view: &'a View,
    pub row: &'a Row,
    pub now: Timestamp,
    pub picked: bool,
    pub held: bool,
}

impl Card<'_> {
    pub fn render(self, shared: &Shared, c: &Theme, copy: impl Fn(String, &mut App) + 'static) -> gpui::Stateful<Div> {
        let Self { view, row, now, picked, held } = self;
        let you = row.mark == Mark::Yours;
        let (back, line) = match () {
            () if you => (c.you, c.you),
            () if row.mine.is_some() => (c.yousoft, c.you),
            () => (c.pop, c.line),
        };
        let ink = if you { c.yout } else { c.ink };
        let dim = if you { c.yout } else { c.dim };
        let (glyph, tint) = sign(row, c);
        let head = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(6.))
            .gap_y(px(2.))
            .min_h(px(15.))
            .child(icon(glyph, 14., tint))
            .child(div().line_height(px(15.)).font_weight(FontWeight::BOLD).child(row.number.clone()))
            .child(div().flex().gap(px(4.)).ml_auto().children(marks(row).into_iter().map(|m| icon(m, 13., dim))));
        // У ждущей запуска — только номер и название.
        let waiting = row.step.is_none() && !you;
        let session = row.session.clone();
        let small = || div().text_size(px(size::SMALL)).line_height(px(size::SMALL_LINE)).text_color(dim);
        let said = (!waiting).then(|| small().when(session.is_some(), |d| d.pr(px(28.))).child(row.words.clone()));
        let time = time(view, row, now).filter(|_| !waiting).map(|time| {
            small().flex().items_center().gap(px(4.)).min_h(px(16.)).child(icon(Icon::Clock, 11., dim)).child(time)
        });
        let body = div()
            .flex()
            .flex_col()
            .gap(px(3.))
            .px(px(9.))
            .py(px(8.))
            .child(head)
            .child(div().font_weight(FontWeight::MEDIUM).line_height(px(17.)).child(row.title.clone()))
            .children(said)
            .children(time);
        let bar = share(view, row, now).map(|share| {
            let fill = if row.program { c.btn } else { c.blue };
            let done = div().h_full().w(gpui::relative(share.clamp(0., 1.))).bg(fill);
            div().mx(px(5.)).h(px(3.)).bg(c.ink.opacity(0.09)).child(done)
        });
        let button = session.map(|session| {
            let button = Button::new(SharedString::from(format!("session-{}", row.id)), shared, "")
                .icon(Icon::Term)
                .name(words::COPY_SESSION)
                .small()
                .on_click(move |_, _, cx| copy(session.clone(), cx));
            div().absolute().right(px(6.)).bottom(px(9.)).child(button)
        });
        // Выбранная обведена вдвое толще.
        let ring = |color: Hsla| BoxShadow {
            color,
            offset: point(px(0.), px(0.)),
            blur_radius: px(0.),
            spread_radius: px(1.),
            inset: false,
        };
        let mut shadows = if held { c.sh() } else { c.shs() };
        if picked {
            shadows.insert(0, ring(c.ink));
        }
        div()
            .id(SharedString::from(format!("card-{}", row.id)))
            .aria_label(SharedString::from(words::spoken(&row.number, &row.title, &row.words)))
            .relative()
            .flex_none()
            .rounded(px(9.))
            .border_1()
            .border_color(if picked { c.ink } else { line })
            .bg(back)
            .text_color(ink)
            .shadow(shadows)
            .child(body)
            .children(bar)
            .children(button)
            .when(!row.stops.is_empty() && !you, |d| d.child(tick(c)))
    }
}
