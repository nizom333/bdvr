//! «Сейчас»: полоса эпика и строки того, что идёт или ждёт человека.
use crate::parts::reach;
use bdvr::forecast::{Ahead, What};
use bdvr::list::Mark;
use bdvr::view::{Now, Row, View, Who};
use gpui::Role;
use gpui::prelude::*;
use gpui::{AnyElement, Div, FontWeight, SharedString, Window, div, px};
use jiff::Timestamp;

use super::words;
use crate::parts::{Icon, Shared, icon, motion, progress, shares, tip};
use crate::theme::{Theme, radius, size};

/// Пока задач не больше, у каждой своя доля полоски; дальше доли слились бы в рябь.
const APART: usize = 24;

/// Цвет отрезка полосы.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    Done,
    You,
    Agent,
    Program,
    /// Агент на паузе.
    Paused,
    Track,
}

fn part(row: &Row) -> Part {
    match row.mark {
        Mark::Done => Part::Done,
        Mark::Yours => Part::You,
        Mark::Works if row.paused.is_some() => Part::Paused,
        Mark::Works if row.program => Part::Program,
        Mark::Works => Part::Agent,
        _ => Part::Track,
    }
}

/// Отрезки полосы и их доли: по отрезку на задачу в порядке очереди, большую очередь — долями по состояниям.
pub fn bar(view: &View) -> Vec<(Part, usize)> {
    let Some(progress) = &view.progress else { return Vec::new() };
    let total: usize = progress.parts.iter().sum();
    if total <= APART && view.queue.len() == total {
        return view.queue.iter().map(|row| (part(row), 1)).collect();
    }
    let tones = [Part::Done, Part::You, Part::You, Part::Agent, Part::Track];
    tones.into_iter().zip(progress.parts).filter(|&(_, n)| n > 0).collect()
}

/// Что идущая задача говорит о себе и какая доля шага прошла. Без прогноза долю не назвать: тогда только
/// сколько шаг уже идёт.
pub fn said(task: &Now, ahead: Option<&Ahead>, paused: bool, now: Timestamp) -> (String, Option<f32>) {
    // Пауза уже сказала, до какого часа; минуты шага на ней не идут.
    if paused {
        return (task.words.clone(), None);
    }
    let running = task.time.since.map_or(0, |since| (now.as_second() - since.as_second()).max(0));
    let spent = (task.time.secs + running) / 60;
    let to = ahead.filter(|_| task.mark == Mark::Works).map(|a| a.to.on(now).as_second());
    let left = to.map_or(0, |to| (to - now.as_second() + 59).div_euclid(60));
    if left <= 0 {
        return (format!("{}, {}", task.words, words::minutes(spent)), None);
    }
    (format!("{}, {}", task.words, words::left(left)), Some(spent as f32 / (spent + left) as f32))
}

/// Шаг прогноза, в котором задача идёт сейчас.
pub(super) fn ahead<'a>(view: &'a View, task: &Now) -> Option<&'a Ahead> {
    let kind = if task.program { Who::Program } else { Who::Agent };
    let mut all = view.forecast.iter().flat_map(|f| f.places.iter().flatten());
    all.find(|a| a.kind == kind && matches!(&a.what, What::Task(id) if *id == task.id))
}

pub(super) fn row<'a>(view: &'a View, id: &str) -> Option<&'a Row> {
    view.queue.iter().chain(view.sections.iter().flat_map(|s| &s.rows)).find(|r| r.id == id)
}

fn color(part: Part, c: &Theme) -> gpui::Hsla {
    match part {
        Part::Done => c.btn,
        Part::You => c.you,
        Part::Agent => c.blue,
        // Занята программа: серее сделанного, чтобы не путать.
        Part::Program => c.side.blend(c.btn.opacity(0.7)),
        Part::Paused => c.blue.opacity(0.45),
        Part::Track => c.ink.opacity(0.14),
    }
}

pub(super) fn head(words: &'static str) -> Div {
    div().flex().flex_none().items_center().h(px(24.)).text_size(px(size::SMALL)).child(words)
}

fn note(words: &'static str, c: &Theme) -> Div {
    div().px(px(8.)).py(px(4.)).text_color(c.dim).child(words)
}

fn epic(view: &View, title: &str, done: usize, total: usize, c: &Theme) -> Div {
    let title = div().flex_1().min_w_0().text_ellipsis().line_clamp(2).child(SharedString::from(title.to_owned()));
    let count = div().flex_none().font_weight(FontWeight::NORMAL).text_color(c.dim).child(words::of(done, total));
    let parts = bar(view).into_iter().map(|(part, n)| (color(part, c), n as f32));
    div()
        .px(px(9.))
        .pt(px(7.))
        .pb(px(10.))
        .child(div().flex().gap(px(8.)).mb(px(5.)).font_weight(FontWeight::SEMIBOLD).child(title).child(count))
        .child(shares(parts))
}

/// Строка панели о задаче: значок на плитке, название и что с ней.
struct Line {
    id: String,
    number: String,
    title: String,
    said: String,
    done: Option<f32>,
    glyph: Icon,
    /// Плитка и значок на ней.
    tile: (gpui::Hsla, gpui::Hsla),
    border: Option<gpui::Hsla>,
    you: bool,
    busy: bool,
    /// Есть живая сессия — строка ведёт и в неё.
    session: bool,
}

fn glyph(task: &Now, paused: bool) -> Icon {
    match task.mark {
        Mark::Yours if task.program => Icon::Warn,
        Mark::Yours => Icon::Ask,
        _ if paused => Icon::Pause,
        Mark::Works if task.program => Icon::Check,
        Mark::Works => Icon::Code,
        Mark::Ready => Icon::Wait,
        Mark::Waits => Icon::Link,
        Mark::Own => Icon::Me,
        Mark::Later => Icon::Later,
        Mark::Done => Icon::Ok,
    }
}

fn line(view: &View, task: &Now, now: Timestamp, c: &Theme) -> Line {
    let found = row(view, &task.id);
    let paused = task.mark == Mark::Works && found.is_some_and(|r| r.paused.is_some());
    let (said, done) = said(task, ahead(view, task), paused, now);
    let tile = match task.mark {
        Mark::Yours => (c.you, c.yout),
        Mark::Works if paused => (c.bluesoft, c.bluetx),
        Mark::Works if task.program => (c.btn, c.btnt),
        Mark::Works => (c.blue, c.bluet),
        _ => (c.pop, c.dim),
    };
    Line {
        id: task.id.clone(),
        number: found.map_or_else(|| task.id.clone(), |r| r.number.clone()),
        title: task.title.clone(),
        said,
        done,
        glyph: glyph(task, paused),
        tile,
        border: paused.then_some(c.blue),
        you: task.mark == Mark::Yours,
        busy: task.mark == Mark::Works && !paused,
        session: task.session.is_some(),
    }
}

/// Влитие эпика тоже ждёт человека и стоит первой строкой.
fn land(view: &View, c: &Theme) -> Option<Line> {
    let land = view.land.as_ref()?;
    Some(Line {
        id: land.id.clone(),
        number: String::new(),
        title: land.title.clone(),
        said: words::LAND.into(),
        done: None,
        glyph: Icon::Land,
        tile: (c.you, c.yout),
        border: None,
        you: true,
        busy: false,
        session: false,
    })
}

fn item(at: usize, line: Line, compact: bool, shared: &Shared, window: &mut Window, cx: &gpui::App) -> AnyElement {
    let c = shared.theme(window);
    let chosen = shared.state.read(cx).picked() == Some(line.id.as_str());
    let (back, ink) = line.tile;
    let ring = line.busy.then(|| {
        let ring = div().absolute().inset_0().rounded(px(radius::BUTTON_SMALL)).border_2().border_color(back);
        motion::ring(("ring", at), ring, 4., window)
    });
    // В сжатой панели задачу узнают по номеру, а не по значку.
    let mark = if compact && !line.number.is_empty() {
        div().font_weight(FontWeight::BOLD).text_size(px(12.)).text_color(ink).child(line.number.clone())
    } else {
        div().child(icon(line.glyph, 14., ink))
    };
    let tile = div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(26.))
        .rounded(px(radius::BUTTON_SMALL))
        .bg(back)
        .when_some(line.border, |d, border| d.border_1().border_color(border))
        .child(mark)
        .children(ring);
    let name = format!("{} {}, {}", line.number, line.title, line.said);
    let title = div()
        .flex()
        .gap(px(4.))
        .font_weight(FontWeight::MEDIUM)
        .child(div().flex_none().font_weight(FontWeight::BOLD).child(line.number.clone()))
        .child(div().min_w_0().truncate().child(SharedString::from(line.title.clone())));
    let said = div()
        .truncate()
        .text_size(px(size::SMALL))
        .line_height(px(size::SMALL_LINE))
        .text_color(if line.you { c.youtx } else { c.dim })
        .when(line.you, |d| d.font_weight(FontWeight::MEDIUM))
        .child(line.said.clone());
    let fill = if line.tile.0 == c.btn { c.btn } else { c.blue };
    let bar = line.done.map(|done| progress(done, fill, c.ink.opacity(0.14)).h(px(2.)));
    let id = line.id;
    let state = shared.state.clone();
    let session = (!compact && line.session).then(|| {
        let (to, id) = (shared.state.clone(), id.clone());
        reach(div().id(("now-session", at)), Role::Button, words::SESSION, c.blue.opacity(0.7))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(26.))
            .mr(px(-3.5))
            .rounded(px(radius::BUTTON_SMALL))
            .hover(move |d| d.bg(c.hl))
            .child(icon(Icon::Term, 15., c.dim))
            .on_click(move |_, _, cx| {
                // Щелчок по строке под кнопкой только выбрал бы задачу.
                cx.stop_propagation();
                to.update(cx, |state, cx| {
                    state.show_session(id.clone(), cx);
                    cx.notify();
                })
            })
    });
    // Не кнопка: внутри строки своя кнопка «Открыть сессию».
    let row = reach(div().id(("now", at)), Role::ListItem, name.clone(), c.blue.opacity(0.7))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(10.))
        .rounded(px(radius::GROUP))
        .when(chosen, |d| d.bg(c.hl2))
        .when(!chosen, |d| d.hover(move |d| d.bg(c.hl)))
        .when(compact, |d| d.justify_center().min_h(px(36.)))
        .when(!compact, |d| d.min_h(px(45.)).px(px(9.)).py(px(4.)))
        .child(tile)
        .when(!compact, |d| d.child(div().flex_1().min_w_0().child(title).child(said).children(bar)))
        .children(session)
        .on_click(move |_, _, cx| {
            state.update(cx, |state, cx| {
                state.pick(id.clone());
                cx.notify();
            })
        });
    match compact {
        true => tip::hint(row, &shared.tip, vec![name.into()]).into_any_element(),
        false => row.into_any_element(),
    }
}

pub(super) fn section(shared: &Shared, compact: bool, window: &mut Window, cx: &gpui::App) -> Div {
    let c = shared.theme(window);
    let state = shared.state.read(cx);
    let now = state.now();
    let section = div().flex().flex_col().gap(px(1.));
    let section = match compact {
        true => section.mt(px(8.)).pt(px(8.)).border_t_1().border_color(c.line),
        false => section.child(head(words::NOW).px(px(8.)).font_weight(FontWeight::SEMIBOLD).text_color(c.dim)),
    };
    let Some(view) = state.view() else { return section.when(!compact, |d| d.child(note(words::READING, &c))) };
    let Some(progress) = &view.progress else {
        let why = if view.reading { words::READING } else { words::NO_QUEUE };
        return section.when(!compact, |d| d.child(note(why, &c)));
    };
    let total: usize = progress.parts.iter().sum();
    let title = progress.title.as_deref().unwrap_or(words::WHOLE_QUEUE);
    let lines: Vec<Line> = land(view, &c).into_iter().chain(view.now.iter().map(|t| line(view, t, now, &c))).collect();
    let idle = lines.is_empty();
    let head = (!compact).then(|| epic(view, title, progress.parts[0], total, &c));
    let rows: Vec<_> = lines.into_iter().enumerate().map(|(i, l)| item(i, l, compact, shared, window, cx)).collect();
    section.children(head).children(rows).when(idle && !compact, |d| d.child(note(words::IDLE, &c)))
}
