//! Снимок очереди для окна: готовые к показу строки. Отметки, слова и порядок — те же, что у
//! `bdvr list`; своих расчётов о задачах здесь нет.

use std::collections::HashMap;
use std::path::Path;

use jiff::{SignedDuration, Timestamp};
use serde::Serialize;

use crate::board::{self, Demand};
use crate::engine::{Engine, Why};
use crate::forest::{Forest, Target};
use crate::journal::{Journal, Paid, Spend};
use crate::list::{self, Known, Line, Mark};
use crate::model::Issue;
use crate::pace::Span;
use crate::rate::Level;
use crate::screen::{self, Shot, headline};
use crate::spans::{self, Phase};
use crate::watch::plain;
use crate::words;

/// Сколько последних событий в снимке.
const EVENTS: usize = 20;
/// Сколько последних событий задачи в её карточке.
const CARD_EVENTS: usize = 8;

/// Всё, что окно показывает об одном проекте.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct View {
    pub project: String,
    /// Очередь есть, и её кто-то ведёт.
    pub running: bool,
    /// Новых задач очередь не берёт.
    pub paused: bool,
    /// Команда, что продолжит очередь, которую никто не ведёт. См. [`View::at`].
    pub resume: Option<String>,
    /// Задача, которую смотрят. См. [`View::about`].
    pub card: Option<Card>,
    /// Задачи ещё ни разу не прочитаны: пустота ниже пока ничего не значит.
    pub reading: bool,
    /// `None` — очереди нет или задачи не прочитаны.
    pub progress: Option<Progress>,
    /// Задачи очереди, что идут или ждут человека.
    pub now: Vec<Now>,
    /// Задачи идущего эпика или группы по порядку выполнения; без очереди пусто.
    pub queue: Vec<Row>,
    /// Незакрытые задачи по разделам `bdvr list`.
    pub sections: Vec<Section>,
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
pub struct Section {
    pub mark: Mark,
    pub name: &'static str,
    /// Сколько задач раздела стоят сами, не под другой, как считает `bdvr list`.
    pub count: usize,
    pub rows: Vec<Row>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Row {
    pub id: String,
    /// ID без имени проекта.
    pub number: String,
    pub title: String,
    pub priority: i64,
    pub mark: Mark,
    pub words: String,
    pub waits_for: Vec<String>,
    pub complexity: Option<Level>,
    /// На сколько ступеней она под той, что её держит; 0 — стоит сама.
    pub depth: usize,
    /// Задачу ведёт уже не агент: идут проверки или слияние.
    pub program: bool,
    /// Шаг очереди: код, проверка, приёмка, слияние — 0–3, сделана — 4. `None` — очередь её не брала
    /// или строка не из очереди.
    pub step: Option<u8>,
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

/// Всё о выбранной задаче.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Card {
    pub id: String,
    pub number: String,
    pub title: String,
    pub mark: Mark,
    pub program: bool,
    pub complexity: Option<Level>,
    /// Что с задачей сейчас.
    pub words: String,
    /// Как [`Row::step`].
    pub step: Option<u8>,
    /// Сколько задача в нынешнем шаге, если идёт или ждёт человека.
    pub minutes_here: Option<i64>,
    /// Чего задача ждёт от человека.
    pub ask: Option<Ask>,
    /// Ответ лежит на доске, очередь его ещё не прочла.
    pub sent: bool,
    /// Живая сессия задачи: к ней подключает команда.
    pub session: Option<String>,
    /// Модель, с которой работала сессия.
    pub model: Option<String>,
    /// Токены по журналу сессии или по итогам на доске.
    pub tokens: Option<String>,
    /// Сколько задача идёт с первой сессии; сон компьютера не в счёт.
    pub minutes: Option<i64>,
    /// Последние события задачи, новые сверху.
    pub events: Vec<Event>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Ask {
    /// Когда задачу отложили с этим вопросом; `None` — диалог открыт в самой сессии.
    pub since: Option<Timestamp>,
    /// Вопрос агента или то, что не так.
    pub title: String,
    pub details: String,
    /// Готовые ответы, если сессия их назвала.
    pub options: Vec<String>,
    /// Очередь примет ответ словами.
    pub answers: bool,
}

/// Текст в несколько строк: управляющие знаки убраны, переносы на месте.
fn text(of: &str) -> String {
    plain(&of.replace('\t', "    ")).trim().to_owned()
}

fn ask(shot: &Shot, id: &str, words: &str) -> Ask {
    let parked = shot.queue.as_ref().and_then(|q| q.parked(id));
    let (title, details) = match parked.map(|p| &p.why) {
        Some(Why::Question { .. }) => screen::question(shot, id),
        Some(why) => {
            let all = words::trouble(why);
            let (first, rest) = all.split_once('\n').unwrap_or((&all, ""));
            (first.to_owned(), rest.to_owned())
        }
        // Диалог открыт в самой сессии: на доске о нём ничего нет.
        None => (words.to_owned(), String::new()),
    };
    Ask {
        since: parked.map(|p| p.since),
        title: text(&title),
        details: text(&details),
        options: screen::options(shot, id).iter().map(|o| line(o)).collect(),
        answers: shot.queue.as_ref().is_some_and(|q| Engine::new(q.clone()).takes_answer(id)),
    }
}

/// Токены и минуты всех сессий задачи, что очередь вела.
fn cost(shot: &Shot, id: &str, now: Timestamp) -> (Option<String>, Option<i64>) {
    let runs: Vec<_> = shot.runs.iter().filter(|r| r.issue == id && !r.side()).collect();
    let mut spend = Spend::default();
    for r in &runs {
        spend += shot.journals.get(&r.session).map_or(r.total.spend, Journal::spend);
    }
    // Деньги показывает `bdvr spend`: здесь, как в терминале у идущей задачи, только токены.
    let tokens = (spend.tokens() > 0).then(|| words::volume(&Spend { paid: Paid::default(), ..spend }));
    let minutes = runs.iter().map(|r| r.started).min().map(|from| {
        let going = shot.queue.as_ref().is_some_and(|q| q.job(id).is_some() || q.parked(id).is_some());
        let ended = runs.iter().filter_map(|r| r.ended).max().filter(|_| !going);
        let to = ended.unwrap_or(now).max(from);
        let closed = spans::split(&shot.marks(id), &shot.sleeps, from, to).closed;
        (to.duration_since(from) - spans::asleep(&shot.sleeps, from, to) - closed).max(SignedDuration::ZERO).as_mins()
    });
    (tokens, minutes)
}

/// Начало минуты. Всё, что зависит от времени, считается от него: снимок меняется не чаще раза в неё.
fn minute(now: Timestamp) -> Timestamp {
    Timestamp::from_second(now.as_second().div_euclid(60) * 60).unwrap_or(now)
}

/// Задача ждёт человека: его ждут и тогда, когда очередь никто не ведёт.
fn waits_for_person(shot: &Shot, id: &str) -> bool {
    match shot.marks(id).last() {
        Some(mark) => mark.phase == Phase::Human,
        // Без отметок остаётся причина, по которой задачу отложили.
        None => shot.queue.as_ref().and_then(|q| q.parked(id)).is_some_and(|p| !p.why.returns()),
    }
}

/// Переносы и управляющие знаки чужого текста не должны ломать строку.
fn line(text: &str) -> String {
    plain(&text.replace(['\n', '\t'], " "))
}

fn event(e: &board::Event) -> Event {
    Event { at: e.at, issue: e.issue.as_deref().map(line), text: line(headline(&e.text)) }
}

/// Из чего делаются строки списков.
struct Rows<'a> {
    shot: &'a Shot,
    forest: &'a Forest,
    /// Начало ID, общее для всех: имя проекта.
    same: &'a str,
}

impl Rows<'_> {
    fn number<'i>(&self, id: &'i str) -> &'i str {
        id.strip_prefix(self.same).unwrap_or(id)
    }

    fn row(&self, is: &Issue, mark: Mark, words: &str) -> Row {
        Row {
            id: line(&is.id),
            number: line(self.number(&is.id)),
            title: line(list::own_title(is)),
            priority: is.priority,
            mark,
            words: line(words),
            waits_for: Vec::new(),
            complexity: Level::of(is),
            depth: 0,
            program: mark == Mark::Works && self.shot.checking(&is.id),
            step: None,
        }
    }

    fn listed(&self, l: &Line, parent: Option<&str>) -> Option<Row> {
        let words = words::listed(l, parent, |id| self.number(id));
        let mut row = self.row(self.forest.get(&l.id)?, l.mark, &words);
        row.waits_for = l.waits_for.iter().map(|id| line(id)).collect();
        Some(row)
    }

    fn sections(&self, lines: &[Line]) -> Vec<Section> {
        let keys: Vec<_> =
            lines.iter().map(|l| (l.id.as_str(), l.home, l.waits_for.iter().map(String::as_str).collect())).collect();
        let places = list::arrange(&keys);
        let section = |mark: Mark| {
            let inside = places.iter().filter(|p| p.part == mark);
            let rows = inside.clone().filter_map(|p| {
                let parent = p.under.map(|i| lines[i].id.as_str());
                Some(Row { depth: p.depth, ..self.listed(&lines[p.at], parent)? })
            });
            let count = inside.filter(|p| p.depth == 0).count();
            Section { mark, name: words::part(mark), count, rows: rows.collect() }
        };
        Mark::ALL.map(section).into_iter().filter(|s| !s.rows.is_empty()).collect()
    }

    /// Задачи набора очереди без убранных. У очереди по всему проекту закрытое до неё — не её.
    fn queue(&self, lines: &[Line]) -> Vec<Row> {
        let (Some(queue), Some(set)) = (&self.shot.queue, self.shot.set()) else { return Vec::new() };
        let lines: HashMap<&str, &Line> = lines.iter().map(|l| (l.id.as_str(), l)).collect();
        let whole = queue.target == Target::Project;
        let row = |id: &str, closed: bool| {
            let is = self.forest.get(id)?;
            let mine = queue.done.iter().any(|d| d == id);
            if closed && !mine && whole && is.closed_at.is_none_or(|at| at < queue.started) {
                return None;
            }
            if closed || mine {
                return Some(Row { step: Some(4), ..self.row(is, Mark::Done, words::state(Mark::Done)) });
            }
            let l = lines.get(id)?;
            let row = self.listed(l, None)?;
            // Раздела рядом нет: состояние называет сама строка. У ждущей — те, кого она ждёт.
            let words = if l.mark == Mark::Waits && !row.words.is_empty() { row.words.clone() } else { line(&l.words) };
            Some(Row { words, step: self.shot.step(id), ..row })
        };
        let kept = set.0.iter().filter(|r| !queue.dropped.contains(&r.id));
        kept.filter_map(|r| row(&r.id, r.closed)).collect()
    }
}

impl View {
    pub fn of(shot: &Shot, now: Timestamp) -> Self {
        let now = minute(now);
        let running = shot.running && shot.queue.is_some();
        let known = Known { now, ..shot.known() };
        let lines = shot.forest.as_ref().map(|forest| list::flat(forest, &known)).unwrap_or_default();
        // Работа и проверки очереди, что никто не ведёт, стоят там, где её вели в последний раз.
        let end = |id: &str| if running || waits_for_person(shot, id) { now } else { shot.seen.unwrap_or(now) };
        let since = |id: &str| {
            let queue = shot.queue.as_ref()?;
            let started = queue.job(id).map(|j| j.since).or_else(|| queue.parked(id).map(|p| p.since))?;
            Some(shot.marks.get(id).and_then(|m| m.last()).map_or(started, |m| m.at))
        };
        let minutes = |id: &str, from: Timestamp| {
            let end = end(id);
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
                minutes: minutes(&l.id, since(&l.id)?),
            })
        });
        let going = going.collect();
        let (queue, sections) = match &shot.forest {
            Some(forest) => {
                let ids = forest.listed();
                let rows = Rows { shot, forest, same: list::prefix(&ids) };
                (rows.queue(&lines), rows.sections(&lines))
            }
            None => Default::default(),
        };
        let limit = |span: Span| {
            let (_, limits) = shot.limits.as_ref()?;
            // Окно лимита одной модели — не общий лимит; сброшенное уже ничего не говорит.
            let window = limits.0.iter().find(|w| w.span == span && w.model.is_none() && w.resets > now)?;
            Some(Limit { used: window.used.round() as u32, resets: window.resets })
        };
        let events = shot.events[shot.events.len().saturating_sub(EVENTS)..].iter().map(event);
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
            paused: shot.queue.as_ref().is_some_and(|q| q.pause.is_some()),
            resume: None,
            card: None,
            reading: shot.forest.is_none(),
            progress,
            now: going,
            queue,
            sections,
            five_hours: limit(Span::Session),
            week: limit(Span::Week),
            events: events.collect(),
            troubles: shot.troubles.values().map(|why| line(why)).collect(),
        }
    }

    /// Называет команду, если очередь проекта `project` есть, а вести её некому.
    pub fn at(mut self, project: &Path) -> Self {
        let stopped = !self.running && self.progress.is_some();
        self.resume = stopped.then(|| words::at_project("bdvr resume", project));
        self
    }

    /// Добавляет карточку задачи `id`; `demands` — поручения, которые очередь ещё не прочла.
    pub fn about(mut self, shot: &Shot, id: &str, demands: &[Demand], now: Timestamp) -> Self {
        let listed = self.sections.iter().flat_map(|s| s.rows.iter().map(move |r| (r, s.name)));
        let queued = self.queue.iter().find(|r| r.id == id);
        let found = queued.map(|r| (r, "")).or_else(|| listed.clone().find(|(r, _)| r.id == id));
        self.card = found.map(|(row, section)| {
            let words = if row.words.is_empty() { section.to_owned() } else { row.words.clone() };
            let ask = (row.mark == Mark::Yours).then(|| ask(shot, id, &words));
            let answered = |d: &Demand| matches!(d, Demand::Answer { issue, .. } if issue == id);
            let (tokens, minutes) = cost(shot, id, minute(now));
            let events = shot.events.iter().rev().filter(|e| e.issue.as_deref() == Some(id)).take(CARD_EVENTS);
            Card {
                id: row.id.clone(),
                number: row.number.clone(),
                title: row.title.clone(),
                mark: row.mark,
                program: row.program,
                complexity: row.complexity,
                step: shot.step(id).or(row.step),
                minutes_here: self.now.iter().find(|n| n.id == id).map(|n| n.minutes),
                sent: ask.is_some() && demands.iter().any(answered),
                ask,
                words,
                session: shot.known().agent(id).map(|a| line(&a.id)),
                model: screen::ran(shot, id).map(line),
                tokens,
                minutes,
                events: events.map(event).collect(),
            }
        });
        self
    }
}
