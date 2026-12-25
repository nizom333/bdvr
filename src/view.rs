//! Снимок очереди для окна: готовые к показу строки. Отметки, слова и порядок — те же, что у
//! `bdvr list`; своих расчётов о задачах здесь нет.

use jiff::{SignedDuration, Timestamp};
use serde::Serialize;

use crate::forest::Target;
use crate::list::{self, Known, Mark};
use crate::pace::Span;
use crate::screen::{Shot, headline};
use crate::spans;
use crate::watch::plain;

/// Сколько последних событий в снимке.
const EVENTS: usize = 20;

/// Всё, что окно показывает об одном проекте.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct View {
    pub project: String,
    /// Очередь есть, и её кто-то ведёт.
    pub running: bool,
    /// Задачи ещё ни разу не прочитаны: пустота ниже пока ничего не значит.
    pub reading: bool,
    /// `None` — очереди нет или задачи не прочитаны.
    pub progress: Option<Progress>,
    /// Задачи очереди, что идут или ждут человека.
    pub now: Vec<Now>,
    /// Незакрытые задачи в порядке `bdvr next`.
    pub tasks: Vec<Row>,
    pub five_hours: Option<Limit>,
    pub week: Option<Limit>,
    /// Последние события, старые сверху.
    pub events: Vec<Event>,
    /// Что не прочиталось и почему.
    pub troubles: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Progress {
    /// Название эпика или имя группы; `None` — очередь по всему проекту.
    pub title: Option<String>,
    /// Сколько задач очереди: готово, не прошло, ждёт человека, идёт, впереди.
    pub parts: [usize; 5],
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Now {
    pub id: String,
    pub title: String,
    pub mark: Mark,
    pub words: String,
    /// Задачу ведёт уже не агент: идут проверки или слияние.
    pub program: bool,
    /// Сколько задача в нынешнем шаге; сон компьютера не в счёт.
    pub minutes: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub priority: i64,
    pub mark: Mark,
    pub words: String,
    pub waits_for: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Limit {
    /// Сколько процентов потрачено.
    pub used: u32,
    pub resets: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Event {
    pub at: Timestamp,
    pub issue: Option<String>,
    pub text: String,
}

/// Переносы и управляющие знаки чужого текста не должны ломать строку.
fn line(text: &str) -> String {
    plain(&text.replace(['\n', '\t'], " "))
}

impl View {
    pub fn of(shot: &Shot, now: Timestamp) -> Self {
        // Всё, что зависит от времени, считается от начала минуты: снимок меняется не чаще раза в неё.
        let now = Timestamp::from_second(now.as_second().div_euclid(60) * 60).unwrap_or(now);
        let running = shot.running && shot.queue.is_some();
        let known = Known { now, ..shot.known() };
        let lines = shot.forest.as_ref().map(|forest| list::flat(forest, &known)).unwrap_or_default();
        // Время очереди, что никто не ведёт, стоит там, где её вели в последний раз.
        let end = if running { now } else { shot.seen.unwrap_or(now) };
        let since = |id: &str| {
            let queue = shot.queue.as_ref()?;
            let started = queue.job(id).map(|j| j.since).or_else(|| queue.parked(id).map(|p| p.since))?;
            Some(shot.marks.get(id).and_then(|m| m.last()).map_or(started, |m| m.at))
        };
        let minutes = |from: Timestamp| {
            let passed = end.duration_since(from) - spans::asleep(&shot.sleeps, from, end);
            passed.max(SignedDuration::ZERO).as_mins()
        };
        let going = lines.iter().filter(|l| matches!(l.mark, Mark::Works | Mark::Yours));
        let going = going.filter_map(|l| {
            Some(Now {
                id: line(&l.id),
                title: line(&l.title),
                mark: l.mark,
                words: line(&l.words),
                program: l.mark == Mark::Works && shot.checking(&l.id),
                minutes: minutes(since(&l.id)?),
            })
        });
        let going = going.collect();
        let tasks = lines.into_iter().map(|l| Row {
            id: line(&l.id),
            title: line(&l.title),
            priority: l.priority,
            mark: l.mark,
            words: line(&l.words),
            waits_for: l.waits_for.iter().map(|id| line(id)).collect(),
        });
        let limit = |span: Span| {
            let (_, limits) = shot.limits.as_ref()?;
            // Окно лимита одной модели — не общий лимит; сброшенное уже ничего не говорит.
            let window = limits.0.iter().find(|w| w.span == span && w.model.is_none() && w.resets > now)?;
            Some(Limit { used: window.used.round() as u32, resets: window.resets })
        };
        let last = &shot.events[shot.events.len().saturating_sub(EVENTS)..];
        let events =
            last.iter().map(|e| Event { at: e.at, issue: e.issue.as_deref().map(line), text: line(headline(&e.text)) });
        let progress = shot.queue.as_ref().zip(shot.forest.as_ref()).map(|(queue, forest)| {
            let title = match &queue.target {
                Target::Epic(id) => Some(line(forest.get(id).map_or(id, |epic| &epic.title))),
                Target::Group(name) => Some(line(name)),
                Target::Project => None,
            };
            Progress { title, parts: shot.progress() }
        });
        Self {
            project: line(&shot.project),
            running,
            reading: shot.forest.is_none() && shot.troubles.is_empty(),
            progress,
            now: going,
            tasks: tasks.collect(),
            five_hours: limit(Span::Session),
            week: limit(Span::Week),
            events: events.collect(),
            troubles: shot.troubles.values().map(|why| line(why)).collect(),
        }
    }
}
