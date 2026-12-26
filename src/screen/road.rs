//! Где задача на своём пути и как шло время очереди: путь в строке задачи и шкала в карточке.

use jiff::Timestamp;
use jiff::tz::TimeZone;
use ratatui::style::Stylize;
use ratatui::text::{Line, Span};

use super::{Group, Shot, clock, cut_words};
use crate::engine::Queue;
use crate::list::Stand;
use crate::spans::{Phase, Sleep};
use crate::theme::{HEAD, OK, WARN, WORK};
use crate::words;

/// Ширина пути `●──◉──○──○`.
pub(super) const WIDE: usize = 10;

/// Шаг задачи из четырёх: код, проверка, приёмка, слияние — 0–3, сделана — 4. `None` — очередь
/// задачу не брала.
pub(super) fn step(shot: &Shot, id: &str) -> Option<u8> {
    let q = shot.queue.as_ref()?;
    if q.done.iter().any(|d| d == id) {
        return Some(4);
    }
    if q.job(id).is_none() && q.parked(id).is_none() {
        return None;
    }
    let step = |m: &crate::spans::Mark| match m.phase {
        Phase::Works => Some(0),
        Phase::Checks => Some(1),
        Phase::Accept => Some(2),
        Phase::Merge => Some(3),
        _ => None,
    };
    let now = shot.marks(id).iter().rev().find_map(step).unwrap_or(0);
    Some(match shot.known().stand(id) {
        // Отчёт сдан, а отметки проверки может ещё не быть.
        Stand::Checking | Stand::Reviewing => now.max(1),
        // Отметки проверки от прерванной очереди: идущую задачу никто не проверяет. Отложенная стоит, где встала.
        _ if !shot.running && q.job(id).is_some() => 0,
        _ => now,
    })
}

pub(super) fn path(shot: &Shot, id: &str) -> Option<Vec<Span<'static>>> {
    let now = step(shot, id)?;
    let done = now == 4;
    let waits = !done && shot.group(id) == Group::Waits;
    let mut out = Vec::new();
    for i in 0..4 {
        if i > 0 {
            out.push("──".dim());
        }
        out.push(if done || i < now {
            "●".fg(OK)
        } else if i > now {
            "○".dim()
        } else if waits {
            "◆".fg(WARN)
        } else {
            "◉".fg(WORK)
        });
    }
    Some(out)
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Kind {
    Code,
    Check,
    You,
    Limit,
}

/// Отрезок одной задачи внутри очереди, без сна.
pub(crate) struct Part {
    pub(crate) from: Timestamp,
    pub(crate) to: Timestamp,
    pub(crate) kind: Kind,
}

/// Что было с задачей с начала очереди.
fn parts(shot: &Shot, q: &Queue, id: &str, now: Timestamp) -> Vec<Part> {
    let mut marks = shot.marks(id);
    if let Some(job) = q.job(id).filter(|_| marks.is_empty()) {
        marks.push(crate::spans::Mark { at: job.since, phase: Phase::Works });
    }
    let closed = q.done.iter().any(|d| d == id).then(|| shot.issue(id).and_then(|x| x.closed_at)).flatten();
    let end = closed.map_or(now, |at| at.min(now));
    let mut out = Vec::new();
    for (i, mark) in marks.iter().enumerate() {
        let kind = match mark.phase {
            Phase::Works | Phase::Silent => Kind::Code,
            Phase::Checks | Phase::Accept | Phase::Merge => Kind::Check,
            Phase::Human => Kind::You,
            Phase::Limit => Kind::Limit,
            Phase::Closed => continue,
        };
        let from = mark.at.max(q.started);
        let to = marks.get(i + 1).map_or(end, |next| next.at.min(end));
        out.extend(awake(&shot.sleeps, from, to).into_iter().map(|(from, to)| Part { from, to, kind }));
    }
    out
}

/// Что от отрезка остаётся без сна.
fn awake(sleeps: &[Sleep], from: Timestamp, to: Timestamp) -> Vec<Sleep> {
    let mut sorted = sleeps.to_vec();
    sorted.sort();
    let mut out = Vec::new();
    let mut at = from;
    for (start, end) in sorted {
        if start > at && at < to {
            out.push((at, start.min(to)));
        }
        at = at.max(end);
    }
    if at < to {
        out.push((at, to));
    }
    out
}

/// Подряд идущие код и проверки одной задачи: всё это время место занято ею.
pub(crate) struct Stint {
    pub(crate) id: String,
    /// Которое место она занимала, с нуля.
    pub(crate) place: usize,
    pub(crate) parts: Vec<Part>,
}

/// Прошлое очереди по местам.
pub(crate) struct Lanes {
    pub(crate) stints: Vec<Stint>,
    /// Мест не меньше, чем велено: задач разом бывает и больше, если `parallel` убавили.
    pub(crate) places: usize,
    /// Отрезки, когда ждали человека, с номером задачи.
    yours: Vec<(Part, String)>,
    /// Ждали без человека: лимит, сбой сервера.
    pub(crate) limits: Vec<Sleep>,
}

/// Кто какое место занимал с начала очереди до `now`.
pub(crate) fn lanes(shot: &Shot, q: &Queue, now: Timestamp) -> Lanes {
    let ids = q.jobs.iter().map(|j| &j.issue).chain(q.parked.iter().map(|p| &p.issue)).chain(&q.done);
    let mut stints = Vec::new();
    let (mut yours, mut limits) = (Vec::new(), Vec::new());
    for id in ids {
        let stint = |parts| Stint { id: id.clone(), place: 0, parts };
        let mut going: Vec<Part> = Vec::new();
        for part in parts(shot, q, id, now) {
            let goes_on = going.last().is_some_and(|last| last.to == part.from);
            if !going.is_empty() && (!goes_on || !matches!(part.kind, Kind::Code | Kind::Check)) {
                stints.push(stint(std::mem::take(&mut going)));
            }
            match part.kind {
                Kind::Code | Kind::Check => going.push(part),
                Kind::You => yours.push((part, number(id))),
                Kind::Limit => limits.push((part.from, part.to)),
            }
        }
        if !going.is_empty() {
            stints.push(stint(going));
        }
    }
    stints.sort_by_key(|s| s.parts[0].from);

    let places = shot.how.as_ref().unwrap_or(&shot.settled).parallel.max(1);
    // Занятое до какого времени.
    let mut busy = vec![q.started; places.into()];
    for stint in &mut stints {
        let from = stint.parts[0].from;
        stint.place = busy.iter().position(|&until| until <= from).unwrap_or_else(|| {
            busy.push(q.started);
            busy.len() - 1
        });
        busy[stint.place] = stint.parts.last().map_or(from, |p| p.to);
    }
    Lanes { stints, places: busy.len(), yours, limits }
}

#[derive(Clone, Copy, PartialEq)]
enum Cell {
    Empty,
    /// Знак отрезка и номер захода.
    Code(usize),
    Check(usize),
    You,
    Said(char),
}

/// Клетки строки: правее последней, то есть «сейчас», ничего не бывает.
struct Scale {
    from: Timestamp,
    secs: i64,
    wide: usize,
}

impl Scale {
    fn column(&self, at: Timestamp) -> usize {
        let past = at.duration_since(self.from).as_secs().clamp(0, self.secs);
        usize::try_from(past * self.wide as i64 / self.secs).unwrap_or_default()
    }

    /// Клетки отрезка: хотя бы одна, и не раньше `after`, чтобы короткий не пропал под следующим.
    fn cells(&self, from: Timestamp, to: Timestamp, after: usize) -> std::ops::Range<usize> {
        let a = self.column(from).max(after).min(self.wide - 1);
        a..self.column(to).max(a + 1).min(self.wide)
    }
}

/// Столбец подписей слева и отметка «сейчас» справа: « │ 14:21».
const NAMES: usize = 9;
const NOW: usize = 7;
/// Уже этого по шкале ничего не прочесть.
const LEAST: usize = 10;

fn number(id: &str) -> String {
    id.rsplit('-').next().unwrap_or(id).to_owned()
}

/// Строки шкалы: по строке на место, строка «Вы» и ось времени.
pub(super) fn scale(shot: &Shot, q: &Queue, width: usize) -> Vec<Line<'static>> {
    let secs = shot.now.duration_since(q.started).as_secs();
    let wide = width.saturating_sub(NAMES + NOW);
    if secs <= 0 || wide < LEAST {
        return Vec::new();
    }
    let scale = Scale { from: q.started, secs, wide };

    let Lanes { stints, places, mut yours, limits } = lanes(shot, q, shot.now);
    // Клетки каждого места и первая свободная.
    let mut lanes: Vec<(Vec<Cell>, usize)> = vec![(vec![Cell::Empty; wide], 0); places];
    for (n, stint) in stints.iter().enumerate() {
        let (cells, cursor) = &mut lanes[stint.place];
        for part in &stint.parts {
            let range = scale.cells(part.from, part.to, *cursor);
            *cursor = range.end;
            let cell = if part.kind == Kind::Code { Cell::Code(n) } else { Cell::Check(n) };
            cells[range].fill(cell);
        }
    }

    // Пустые места во время остановки, лимита и сна — с подписью.
    let mut gaps: Vec<(&str, Sleep)> = Vec::new();
    gaps.extend(shot.pauses.iter().map(|&p| (words::PAUSE_GAP, p)));
    let stands = if shot.running {
        shot.stood.filter(|_| q.pause.is_some()).map(|at| (words::PAUSE_GAP, (at, shot.now)))
    } else {
        shot.stood.or(shot.seen).map(|at| (words::STOOD_GAP, (at, shot.now)))
    };
    gaps.extend(stands);
    gaps.extend(limits.into_iter().map(|l| (words::LIMIT_GAP, l)));
    gaps.extend(shot.sleeps.iter().map(|&s| (words::SLEEP_GAP, s)));
    for (said, (from, to)) in gaps {
        if to <= q.started || from >= shot.now {
            continue;
        }
        let range = scale.cells(from, to, 0);
        for (cells, ..) in &mut lanes {
            label(&mut cells[range.clone()], said);
        }
    }

    let mut out = Vec::new();
    for (i, (cells, ..)) in lanes.iter().enumerate() {
        let mut text: Vec<Span> = cells.iter().map(|&c| span(c)).collect();
        for (n, stint) in stints.iter().enumerate() {
            sign(&mut text, cells, Cell::Code(n), &number(&stint.id));
        }
        out.push(row(&words::lane(i + 1), text));
    }

    let mut cells = vec![Cell::Empty; wide];
    yours.sort_by_key(|(part, _)| part.from);
    let mut signs = Vec::new();
    for (part, number) in &yours {
        let range = scale.cells(part.from, part.to, 0);
        cells[range.clone()].fill(Cell::You);
        signs.push((range, number));
    }
    let mut text: Vec<Span> = cells.iter().map(|&c| span(c)).collect();
    for (range, number) in signs {
        write(&mut text[range], number);
    }
    out.push(row(words::YOU, text));
    out.push(axis(shot.now, &scale));
    out
}

fn span(cell: Cell) -> Span<'static> {
    match cell {
        Cell::Empty => " ".into(),
        Cell::Code(_) => "▇".fg(WORK),
        Cell::Check(_) => "░".fg(WORK),
        Cell::You => "▇".fg(WARN),
        Cell::Said(c) => c.to_string().dim(),
    }
}

fn row(name: &str, cells: Vec<Span<'static>>) -> Line<'static> {
    let pad = NAMES.saturating_sub(name.chars().count() + 1);
    let mut spans = vec![" ".into(), format!("{name}{}", " ".repeat(pad)).dim()];
    spans.extend(cells);
    Line::from(spans)
}

/// Подпись посередине самой длинной пустоты; не помещается — пустота остаётся без неё.
fn label(cells: &mut [Cell], said: &str) {
    let long = said.chars().count();
    let (mut best, mut at, mut run) = (0, 0, 0);
    for (i, cell) in cells.iter().enumerate() {
        run = if *cell == Cell::Empty { run + 1 } else { 0 };
        if run > best {
            (best, at) = (run, i + 1 - run);
        }
    }
    if best < long {
        return;
    }
    let from = at + (best - long) / 2;
    for (cell, c) in cells[from..].iter_mut().zip(said.chars()) {
        *cell = Cell::Said(c);
    }
}

/// Номер задачи посреди отрезка: вместо его знаков, цвет остаётся.
fn write(cells: &mut [Span<'static>], number: &str) {
    let long = number.chars().count();
    if cells.len() < long {
        return;
    }
    let from = (cells.len() - long) / 2;
    for (cell, c) in cells[from..].iter_mut().zip(number.chars()) {
        cell.content = c.to_string().into();
        cell.style = cell.style.bold();
    }
}

/// Номер — на самом длинном куске кода захода.
fn sign(text: &mut [Span<'static>], cells: &[Cell], wanted: Cell, number: &str) {
    let mut best = 0..0;
    let mut from = 0;
    for i in 0..=cells.len() {
        if cells.get(i) != Some(&wanted) {
            if i - from > best.len() {
                best = from..i;
            }
            from = i + 1;
        }
    }
    write(&mut text[best], number);
}

/// Круглые времена не чаще чем через десять клеток и «сейчас».
fn axis(now: Timestamp, scale: &Scale) -> Line<'static> {
    const STEPS: [i64; 13] = [1, 2, 5, 10, 15, 30, 60, 120, 180, 360, 720, 1440, 10080];
    let apart = |step: &i64| step * 60 * scale.wide as i64 / scale.secs >= 10;
    let step = STEPS.into_iter().find(apart).unwrap_or(10080) * 60;
    // Круглое — по часам человека, а не по UTC.
    let shift = i64::from(TimeZone::system().to_offset(scale.from).seconds());
    let mut at = (scale.from.as_second() + shift).div_euclid(step) * step - shift;
    let mut text = String::new();
    while at < now.as_second() {
        if at >= scale.from.as_second() {
            let time = Timestamp::from_second(at).unwrap_or(scale.from);
            let column = scale.column(time);
            let free = column.saturating_sub(text.chars().count());
            if column + 5 <= scale.wide && (text.is_empty() || free >= 2) {
                text.push_str(&" ".repeat(free));
                text.push_str(&clock(time));
            }
        }
        at += step;
    }
    let pad = scale.wide.saturating_sub(text.chars().count());
    let said = format!("{}{text}{}│ {}", " ".repeat(NAMES), " ".repeat(pad), clock(now));
    Line::from(said).dim()
}

/// События этой очереди, новое сверху, каждое с номером задачи.
pub(super) fn latest(shot: &Shot, q: &Queue, width: usize) -> Vec<Line<'static>> {
    let mut events: Vec<_> = shot.events.iter().filter(|e| e.at >= q.started).collect();
    events.sort_by_key(|e| e.at);
    let mut out = Vec::new();
    for e in events.into_iter().rev() {
        let number = e.issue.as_deref().map(number).unwrap_or_default();
        let first = e.text.lines().next().unwrap_or_default();
        let asks = first.strip_prefix(words::ASKS).is_some_and(|r| r.starts_with(':'));
        let first = if asks { words::ASKS } else { first };
        let head = format!("{:7}{number:<6}", clock(e.at));
        let said = cut_words(first, width.saturating_sub(head.chars().count()));
        out.push(Line::from(vec![head.dim(), said.into()]));
    }
    if !out.is_empty() {
        out.insert(0, Line::from(words::LATEST_EVENTS.fg(HEAD).bold()));
    }
    out
}
