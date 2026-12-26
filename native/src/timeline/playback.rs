//! Время, пущенное по шкале: каким был снимок в прошлом и каким станет по прогнозу.
use bdvr::forecast::{Need, Stop, What};
use bdvr::list::Mark;
use bdvr::spans::Stage;
use bdvr::view::{Asked, Clock, Now, Row, State as Stepped, Step, StepName, View, Who};
use jiff::{SignedDuration, Timestamp};

use super::words;

/// Как в макете: минута прогноза за четверть секунды, а дальний прогноз — не дольше двухсот шагов.
pub const TICK: std::time::Duration = std::time::Duration::from_millis(260);
const STEPS: i64 = 200;

/// На сколько секунд сдвигает один `TICK`.
pub fn pace(from: i64, far: i64) -> i64 {
    ((far - from) / STEPS).max(60)
}

/// Отрезок задачи на месте или у человека.
struct Span {
    from: Timestamp,
    to: Timestamp,
}

impl Span {
    fn covers(&self, at: Timestamp) -> bool {
        self.from <= at && at < self.to
    }
}

/// Что строка показывает в тот момент.
struct Next {
    mark: Mark,
    words: String,
    step: Option<u8>,
    program: bool,
    /// С какого времени идёт нынешний шаг и сколько он занял раньше.
    spent: Option<i64>,
}

fn said(mark: Mark, words: &str, step: Option<u8>) -> Next {
    Next { mark, words: words.into(), step, program: false, spent: None }
}

/// Строка в прошлом: по отрезкам мест и по тому, когда ждали человека.
fn before(row: &Row, view: &View, now: Timestamp, at: Timestamp) -> Option<Next> {
    let mine = |task: &Option<String>| task.as_deref() == Some(row.id.as_str());
    let work: Vec<(Who, Span)> = view
        .places
        .iter()
        .flatten()
        .filter(|s| mine(&s.task))
        .map(|s| (s.kind, Span { from: s.from, to: s.to.unwrap_or(now) }))
        .collect();
    let asked: Vec<Span> =
        view.asked.iter().filter(|a| mine(&a.task)).map(|a| Span { from: a.from, to: a.to.unwrap_or(now) }).collect();
    let spans = || work.iter().map(|w| &w.1).chain(&asked);
    spans().next()?;
    let checked = work.iter().any(|(who, s)| *who == Who::Program && s.from <= at);
    let step = u8::from(checked);
    if asked.iter().any(|s| s.covers(at)) {
        return Some(said(Mark::Yours, words::SAY_YOURS, Some(step)));
    }
    if let Some((who, span)) = work.iter().find(|(w, s)| s.covers(at) && matches!(w, Who::Agent | Who::Program)) {
        let program = *who == Who::Program;
        let words = if program { words::SAY_CHECK } else { words::SAY_CODE };
        let spent = Some(at.duration_since(span.from).as_secs());
        return Some(Next { program, spent, ..said(Mark::Works, words, Some(u8::from(program))) });
    }
    if spans().all(|s| s.from > at) {
        return Some(said(Mark::Ready, words::SAY_READY, None));
    }
    if spans().all(|s| s.to <= at) && row.mark == Mark::Done {
        return Some(said(Mark::Done, words::SAY_DONE, Some(4)));
    }
    Some(said(Mark::Ready, words::SAY_READY, Some(step)))
}

/// Строка впереди: по прогнозу.
fn ahead(row: &Row, view: &View, now: Timestamp, at: Timestamp) -> Option<Next> {
    let forecast = view.forecast.as_ref()?;
    let is = |what: &What| matches!(what, What::Task(id) if *id == row.id);
    let span = |from: Timestamp, to: Timestamp| (to > from).then_some(Span { from, to });
    let work: Vec<(Who, Span)> = forecast
        .places
        .iter()
        .flatten()
        .filter(|a| is(&a.what))
        .filter_map(|a| Some((a.kind, span(a.from.on(now), a.to.on(now))?)))
        .collect();
    let needs: Vec<(Stop, Span)> = forecast
        .person
        .iter()
        .filter(|n| is(&n.what))
        .filter_map(|n| Some((n.stop, span(n.from.on(now), n.to.on(now))?)))
        .collect();
    if work.is_empty() && needs.is_empty() {
        return None;
    }
    let need = needs.iter().find(|n| n.1.covers(at));
    let going = work.iter().find(|w| w.1.covers(at));
    let over = work.iter().map(|w| &w.1).chain(needs.iter().map(|n| &n.1)).all(|s| s.to <= at)
        && (!work.is_empty() || needs.iter().any(|n| n.0 == Stop::Own));
    let step = Some(row.step.unwrap_or(0));
    match (need, going) {
        (Some((stop, _)), _) if *stop != Stop::Own => Some(said(Mark::Yours, words::SAY_YOURS, step)),
        (Some(_), _) => Some(said(Mark::Own, &row.words, row.step)),
        (None, Some((who, span))) => {
            let program = *who == Who::Program;
            let words = if program { words::SAY_CHECK } else { words::SAY_CODE };
            let spent = Some(at.duration_since(span.from.max(now)).as_secs());
            Some(Next { program, spent, ..said(Mark::Works, words, Some(u8::from(program))) })
        }
        _ if over => Some(said(Mark::Done, words::SAY_DONE, Some(4))),
        _ if matches!(row.mark, Mark::Yours | Mark::Works) => Some(said(Mark::Ready, words::SAY_READY, row.step)),
        _ => None,
    }
}

fn row_at(row: &Row, view: &View, now: Timestamp, at: Timestamp) -> Row {
    let next = if at < now { before(row, view, now, at) } else { ahead(row, view, now, at) };
    let Some(next) = next else { return row.clone() };
    let mut out = row.clone();
    for (i, step) in out.steps.iter_mut().enumerate().take(4) {
        let i = i as u8;
        step.state = match next.step {
            // Ещё не начата.
            None => Stepped::Ahead,
            Some(now) if i < now => Stepped::Done,
            Some(now) if i > now => Stepped::Ahead,
            Some(_) => match next.mark {
                Mark::Yours => Stepped::You,
                Mark::Works => Stepped::Now,
                _ => Stepped::Ahead,
            },
        };
        if let Some(passed) = next.spent.filter(|_| next.step == Some(i)) {
            // Впереди к пройденному прибавляется прогноз; в прошлом счёт идёт с начала отрезка.
            let had = if at >= now && row.step == Some(i) {
                step.time.secs + step.time.since.map_or(0, |s| now.duration_since(s).as_secs())
            } else {
                0
            };
            step.time = Clock { secs: had + passed, since: None };
        }
    }
    (out.mark, out.words, out.step, out.program) = (next.mark, next.words, next.step, next.program);
    out.asks = next.mark == Mark::Yours;
    out.paused = out.paused.filter(|p| *p > at);
    out.retry = None;
    out
}

/// Этап эпика целиком в тот момент: ревью, прогон и слияние одни на всю очередь.
fn stage_at(step: &mut Step, view: &View, now: Timestamp, at: Timestamp) {
    let Some(forecast) = view.forecast.as_ref().filter(|_| at >= now) else { return };
    let stage = match step.name {
        StepName::Review => Stage::Review,
        StepName::Run => Stage::Run,
        StepName::Base => Stage::Merge,
        _ => return,
    };
    let is = |what: &What| *what == What::Stage(stage);
    let need: Option<&Need> = forecast.person.iter().find(|n| is(&n.what));
    let all: Vec<Span> = forecast
        .places
        .iter()
        .flatten()
        .filter(|a| is(&a.what))
        .map(|a| Span { from: a.from.on(now), to: a.to.on(now) })
        .chain(need.map(|n| Span { from: n.from.on(now), to: n.to.on(now) }))
        .collect();
    if all.is_empty() {
        return;
    }
    if need.is_some_and(|n| Span { from: n.from.on(now), to: n.to.on(now) }.covers(at)) {
        step.state = Stepped::You;
    } else if all.iter().any(|s| s.covers(at)) {
        step.state = Stepped::Now;
    } else if all.iter().all(|s| s.to <= at) {
        step.state = Stepped::Done;
    }
}

/// Снимок, каким он был или станет в `at`; `now` — настоящее, от которого считается прогноз.
pub fn foreseen(view: &View, now: Timestamp, at: Timestamp) -> View {
    let mut out = view.clone();
    for row in &mut out.queue {
        *row = row_at(row, view, now, at);
        for step in row.steps.iter_mut().skip(4) {
            stage_at(step, view, now, at);
        }
    }
    out.now = out
        .queue
        .iter()
        .filter(|r| matches!(r.mark, Mark::Works | Mark::Yours))
        .filter_map(|r| {
            let time = r.steps.get(usize::from(r.step?))?.time;
            let (id, title, words) = (r.id.clone(), r.title.clone(), r.words.clone());
            Some(Now { id, title, mark: r.mark, words, program: r.program, time, session: r.session.clone() })
        })
        .collect();
    if let Some(progress) = &mut out.progress {
        let count = |mark| out.queue.iter().filter(|r| r.mark == mark).count();
        let (done, yours, works) = (count(Mark::Done), count(Mark::Yours), count(Mark::Works));
        let failed = progress.parts[1];
        progress.parts = [done, failed, yours, works, out.queue.len().saturating_sub(done + failed + yours + works)];
    }
    let gone = |from: Timestamp, to: Option<Timestamp>| from <= at && to.is_none_or(|to| at < to);
    out.asked = match &view.forecast {
        Some(f) if at >= now => f
            .person
            .iter()
            .filter(|n| n.from.on(now) <= at && at < n.to.on(now))
            .filter_map(|n| match &n.what {
                What::Task(id) => Some(Asked { task: Some(id.clone()), from: n.from.on(now), to: None }),
                What::Stage(_) => None,
            })
            .collect(),
        _ => view.asked.iter().filter(|a| gone(a.from, a.to)).map(|a| Asked { to: None, ..a.clone() }).collect(),
    };
    if let Some(forecast) = &mut out.forecast {
        for place in &mut forecast.places {
            place.retain(|a| a.to.on(now) > at);
            for a in place {
                // Прошедшая часть идущего отрезка уже позади.
                let from = a.from.on(now).max(at.min(a.to.on(now) - SignedDuration::from_secs(1)));
                (a.from.at, a.from.after) = (from, 0);
                (a.to.at, a.to.after) = (a.to.on(now), 0);
            }
        }
    }
    out
}
