//! Экран в терминале: слева задачи, справа выбранная, внизу строка ответа и клавиши.
//!
//! `Shot` — снимок всего, что видно. Рисование и клавиши зависят только от него, поэтому
//! проверяются без терминала. Очередью экран не управляет: он просит о действии, а выполняет
//! его `ui` — поручением на доске.

use std::collections::{BTreeMap, HashMap, HashSet};

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, BorderType, List, ListItem, ListState, Paragraph, Wrap};

use crate::board::{Event, Run};
use crate::claude::Agent;
use crate::engine::{Parked, Pause, Queue, State, Why};
use crate::forest::{Forest, Set, Target};
use crate::journal::{Call, Journal, Spend};
use crate::model::{HUMAN_LABEL, Issue, Status};
use crate::pace::{Limits, SLACK};
use crate::words::{self, dollars};

/// Сколько сделанных задач показывать: остальные — в `bdvr spend`.
const DONE_SHOWN: usize = 8;

/// Сколько строк слов агента показывать в ленте. Последние слова видны почти целиком.
const TEXT_LINES: usize = 6;
const LAST_LINES: usize = 80;

/// Ширина времени в ленте: под ним текст не пишется.
const TIME: usize = 7;

/// Сколько последних шагов сессии показывать.
const STEPS: usize = 200;

const PAGE: u16 = 10;

/// Всё, что видно сейчас.
#[derive(Default)]
pub struct Shot {
    pub now: Timestamp,
    /// Начало сегодняшнего дня.
    pub today: Timestamp,
    pub queue: Option<Queue>,
    /// Очередь кто-то ведёт.
    pub running: bool,
    /// `None` — задачи ещё не прочитаны.
    pub forest: Option<Forest>,
    pub agents: Vec<Agent>,
    pub limits: Option<(Timestamp, Limits)>,
    /// Журналы сессий очереди, по короткому id.
    pub journals: HashMap<String, Journal>,
    pub events: Vec<Event>,
    /// Сессии этой очереди и сегодняшние.
    pub runs: Vec<Run>,
    /// Что не прочиталось: откуда и почему.
    pub troubles: BTreeMap<&'static str, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    Waits,
    Works,
    Next,
    Later,
    Dropped,
    Done,
}

impl Group {
    fn title(self) -> &'static str {
        match self {
            Self::Waits => "Ждёт вас",
            Self::Works => "В работе",
            Self::Next => "Дальше",
            Self::Later => "Ждёт другие задачи",
            Self::Dropped => "Убраны из очереди",
            Self::Done => "Сделано очередью",
        }
    }

    fn mark(self) -> Span<'static> {
        match self {
            Self::Waits => "●".fg(Color::Yellow),
            Self::Works => "●".fg(Color::Cyan),
            Self::Next | Self::Later => "○".into(),
            Self::Dropped => "×".dim(),
            Self::Done => "✓".fg(Color::Green),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub group: Group,
    pub issue: String,
}

/// Чего хочет человек.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Quit,
    Answer {
        issue: String,
        text: String,
    },
    Open {
        session: String,
    },
    Pause,
    Resume,
    Retry {
        issue: String,
    },
    /// Проверить работу как есть, не будя сессию.
    Check {
        issue: String,
    },
    Drop {
        issue: String,
    },
}

impl Shot {
    fn issue(&self, id: &str) -> Option<&Issue> {
        self.forest.as_ref()?.get(id)
    }

    fn title(&self, id: &str) -> &str {
        self.issue(id).map(|x| x.title.as_str()).unwrap_or_default()
    }

    fn parked(&self, issue: &str) -> Option<&Parked> {
        self.queue.as_ref()?.parked(issue)
    }

    fn session(&self, issue: &str) -> Option<&str> {
        let job = self.queue.as_ref()?.job(issue).and_then(|j| j.session.as_deref());
        job.or_else(|| self.parked(issue)?.session.as_deref())
    }

    /// Живая сессия задачи в списке Claude Code.
    fn agent(&self, issue: &str) -> Option<&Agent> {
        let session = self.session(issue)?;
        self.agents.iter().find(|a| a.id == session)
    }

    fn journal(&self, issue: &str) -> Option<&Journal> {
        self.journals.get(self.session(issue)?)
    }

    /// Задачи очереди, а без неё — всего проекта.
    fn set(&self) -> Option<Set> {
        let target = self.queue.as_ref().map_or(&Target::Project, |q| &q.target);
        self.forest.as_ref()?.set(target)
    }

    /// Задачи по порядку экрана: сначала то, что нужно от человека.
    pub fn rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        let mut add = |group, issue: &str| rows.push(Row { group, issue: issue.to_owned() });
        if let Some(q) = &self.queue {
            for p in &q.parked {
                add(if returns(&p.why) { Group::Works } else { Group::Waits }, &p.issue);
            }
            for j in &q.jobs {
                let asks = self.agent(&j.issue).is_some_and(|a| a.state() == State::Waiting);
                let halted = j.stopped && q.pause == Some(Pause::Stopped);
                add(if asks || halted { Group::Waits } else { Group::Works }, &j.issue);
            }
        }
        let led = |id: &str| self.queue.as_ref().is_some_and(|q| q.job(id).is_some() || q.parked(id).is_some());
        for r in self.set().iter().flat_map(|s| &s.0).filter(|r| !r.closed && !led(&r.id)) {
            let is = self.issue(&r.id);
            let group = if self.queue.as_ref().is_some_and(|q| q.dropped.contains(&r.id)) {
                Group::Dropped
            } else if is.is_some_and(|is| is.status == Status::InProgress) {
                Group::Works
            } else if !r.ready {
                Group::Later
            } else if is.is_some_and(|is| is.labels.iter().any(|l| l == HUMAN_LABEL)) {
                Group::Waits
            } else {
                Group::Next
            };
            add(group, &r.id);
        }
        for id in self.queue.iter().flat_map(|q| q.done.iter().rev().take(DONE_SHOWN)) {
            add(Group::Done, id);
        }
        rows.sort_by_key(|r| r.group);
        rows
    }

    /// Цена сессий этой очереди, а без неё — начатых сегодня; у идущей — по журналу.
    fn spent(&self) -> u64 {
        let from = self.queue.as_ref().map_or(self.today, |q| q.started);
        let runs = self.runs.iter().filter(|r| r.started >= from);
        runs.map(|r| self.journals.get(&r.session).map_or(r.total.spend.micros, |j| j.spend().micros)).sum()
    }
}

/// Задача вернётся сама: от человека ничего не нужно.
fn returns(why: &Why) -> bool {
    matches!(why, Why::Limit { .. } | Why::Server { .. } | Why::NoReview { .. } | Why::Ready | Why::Recheck)
}

/// Что выбрано и набрано на экране.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Ui {
    pub selected: Option<String>,
    /// Ответ, который набирают, и на какую задачу.
    pub input: Option<(String, String)>,
    /// На сколько строк текст справа отмотан от своего начала: у ленты это конец.
    pub back: u16,
    /// Итог последнего действия.
    pub flash: Option<String>,
}

impl Ui {
    /// Выбранная задача; пропавшая с экрана заменяется первой.
    pub fn current<'a>(&self, rows: &'a [Row]) -> Option<&'a Row> {
        rows.iter().find(|r| Some(&r.issue) == self.selected.as_ref()).or(rows.first())
    }

    fn step(&mut self, rows: &[Row], by: isize) {
        let at = rows.iter().position(|r| Some(&r.issue) == self.selected.as_ref()).unwrap_or(0);
        let to = at.saturating_add_signed(by).min(rows.len().saturating_sub(1));
        self.selected = rows.get(to).map(|r| r.issue.clone());
        self.back = 0;
    }

    /// Разбирает клавишу. Буквы работают и в русской раскладке.
    /// Вставка из буфера: в поле ответа — целиком, одной строкой; вне его — ничего.
    pub fn paste(&mut self, pasted: &str) {
        if let Some((_, text)) = self.input.as_mut() {
            text.push_str(&pasted.split_whitespace().collect::<Vec<_>>().join(" "));
        }
    }

    pub fn press(&mut self, key: KeyEvent, shot: &Shot) -> Option<Action> {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        if control {
            return matches!(key.code, KeyCode::Char('c' | 'с')).then_some(Action::Quit);
        }
        if self.input.is_some() {
            return self.typed(key);
        }
        self.flash = None;
        let rows = shot.rows();
        let row = self.current(&rows).cloned();
        // Выбор держится за задачу, а не за место: она может переехать в другую группу.
        self.selected = row.as_ref().map(|r| r.issue.clone());
        let (older, newer) = match row.as_ref() {
            Some(r) if reads_up(shot, r) => (PAGE, 0),
            _ => (0, PAGE),
        };
        match key.code {
            KeyCode::Char('q' | 'й') | KeyCode::Esc => return Some(Action::Quit),
            KeyCode::Down | KeyCode::Char('j' | 'о') => self.step(&rows, 1),
            KeyCode::Up | KeyCode::Char('k' | 'л') => self.step(&rows, -1),
            KeyCode::PageUp => self.back = (self.back + older).saturating_sub(newer),
            KeyCode::PageDown => self.back = (self.back + newer).saturating_sub(older),
            KeyCode::Char('p' | 'з') => return self.asked(pause(shot)),
            KeyCode::Char(c) => {
                let row = row?;
                let act = match c {
                    'a' | 'ф' => match ask(shot, &row) {
                        Ok(()) => {
                            self.input = Some((row.issue, String::new()));
                            return None;
                        }
                        Err(e) => Err(e),
                    },
                    'o' | 'щ' => open(shot, &row),
                    'r' | 'к' => retry(shot, &row),
                    'c' | 'с' => check(shot, &row),
                    'x' | 'ч' => drop_or_return(shot, &row),
                    _ => return None,
                };
                return self.asked(act);
            }
            _ => {}
        }
        None
    }

    fn asked(&mut self, act: Result<Action, &str>) -> Option<Action> {
        act.map_err(|e| self.flash = Some(e.to_owned())).ok()
    }

    fn typed(&mut self, key: KeyEvent) -> Option<Action> {
        let (_, text) = self.input.as_mut()?;
        match key.code {
            KeyCode::Esc => self.input = None,
            KeyCode::Backspace => {
                text.pop();
            }
            KeyCode::Char(c) => text.push(c),
            KeyCode::Enter => {
                let (issue, text) = self.input.take()?;
                let text = text.trim().to_owned();
                return (!text.is_empty()).then_some(Action::Answer { issue, text });
            }
            _ => {}
        }
        None
    }
}

type Asked = Result<Action, &'static str>;

fn pause(shot: &Shot) -> Asked {
    match &shot.queue {
        None => Err("очереди нет: начните её командой bdvr run"),
        Some(q) if shot.running && q.pause.is_none() => Ok(Action::Pause),
        Some(_) => Ok(Action::Resume),
    }
}

fn ask(shot: &Shot, row: &Row) -> Result<(), &'static str> {
    match shot.parked(&row.issue).map(|p| &p.why) {
        Some(Why::Question { .. } | Why::Check { .. }) => Ok(()),
        _ => Err("эта задача ни о чём не спрашивает"),
    }
}

fn open(shot: &Shot, row: &Row) -> Asked {
    let agent = shot.agent(&row.issue).ok_or("открыть нечего: у задачи сейчас нет работающей сессии")?;
    Ok(Action::Open { session: agent.id.clone() })
}

fn retry(shot: &Shot, row: &Row) -> Asked {
    match shot.parked(&row.issue).map(|p| &p.why) {
        Some(Why::Question { .. }) => Err("задача ждёт ответа: клавиша a"),
        Some(why) if !returns(why) => Ok(Action::Retry { issue: row.issue.clone() }),
        _ => Err("возвращать нечего: задача не отложена"),
    }
}

fn check(shot: &Shot, row: &Row) -> Asked {
    match shot.parked(&row.issue).map(|p| &p.why) {
        Some(Why::Question { .. } | Why::Ended | Why::Cost { .. }) => Ok(Action::Check { issue: row.issue.clone() }),
        _ => Err("проверять нечего: задача не ждёт ни ответа, ни решения"),
    }
}

fn drop_or_return(shot: &Shot, row: &Row) -> Asked {
    let q = shot.queue.as_ref().ok_or("очереди нет: убирать неоткуда")?;
    if row.group == Group::Done {
        return Err("задача уже сделана");
    }
    if q.job(&row.issue).is_some_and(|j| !j.stopped) {
        return Err("её сейчас делает агент");
    }
    Ok(Action::Drop { issue: row.issue.clone() })
}

/// Справа лента: читают с конца. Иначе — описание задачи, с начала.
fn reads_up(shot: &Shot, row: &Row) -> bool {
    row.group == Group::Done || shot.session(&row.issue).is_some()
}

pub fn draw(f: &mut Frame, shot: &Shot, ui: &mut Ui) {
    let rows = shot.rows();
    let [main, news, keys, status] =
        Layout::vertical([Constraint::Fill(1), Constraint::Length(1), Constraint::Length(1), Constraint::Length(1)])
            .areas(f.area());
    let side = (main.width * 2 / 5).min(44);
    let [side, body] = Layout::horizontal([Constraint::Length(side), Constraint::Fill(1)]).areas(main);
    let current = ui.current(&rows).cloned();
    draw_side(f, side, shot, &rows, current.as_ref());
    match &current {
        Some(row) => draw_task(f, body, shot, row, ui),
        None => draw_empty(f, body, shot),
    }
    draw_bottom(f, news, keys, shot, ui, current.as_ref());
    f.render_widget(status_line(shot), status);
}

fn frame() -> Block<'static> {
    Block::bordered().border_type(BorderType::Rounded).border_style(Style::new().dim())
}

fn draw_side(f: &mut Frame, area: Rect, shot: &Shot, rows: &[Row], current: Option<&Row>) {
    let mut items = Vec::new();
    let mut at = None;
    let same = same_start(rows);
    for (i, row) in rows.iter().enumerate() {
        if i == 0 || rows[i - 1].group != row.group {
            if i > 0 {
                items.push(ListItem::new(""));
            }
            let n = rows.iter().filter(|r| r.group == row.group).count();
            let all = shot.queue.as_ref().filter(|_| row.group == Group::Done).map_or(n, |q| q.done.len());
            let more = if all > n { format!(", последние {n}") } else { String::new() };
            items.push(ListItem::new(format!("{} {all}{more}", row.group.title()).bold()));
        }
        if Some(row) == current {
            at = Some(items.len());
        }
        let id = &row.issue[same..];
        let room = usize::from(area.width).saturating_sub(id.chars().count() + 6);
        items.push(ListItem::new(Line::from(vec![
            " ".into(),
            row.group.mark(),
            format!(" {id}").into(),
            format!(" {}", cut(shot.title(&row.issue), room)).dim(),
        ])));
    }
    let title = if shot.queue.is_some() { " Очередь " } else { " Задачи проекта " };
    let list = List::new(items).block(frame().title(title)).highlight_style(Style::new().reversed());
    f.render_stateful_widget(list, area, &mut ListState::default().with_selected(at));
}

/// Сколько байт в начале номеров одинаково: имя проекта занимало бы место названия задачи.
fn same_start(rows: &[Row]) -> usize {
    let Some(first) = rows.first() else { return 0 };
    let starts = first.issue.rmatch_indices('-').map(|(i, _)| i + 1);
    starts.into_iter().find(|&i| rows.iter().all(|r| r.issue.starts_with(&first.issue[..i]))).unwrap_or(0)
}

fn draw_empty(f: &mut Frame, area: Rect, shot: &Shot) {
    let text = match (&shot.forest, &shot.queue) {
        (None, _) => "Читаю задачи…",
        (_, Some(_)) => "В очереди не осталось задач.",
        _ => "Открытых задач нет.",
    };
    f.render_widget(Paragraph::new(text).wrap(Wrap { trim: false }).block(frame()), area);
}

fn draw_task(f: &mut Frame, area: Rect, shot: &Shot, row: &Row, ui: &mut Ui) {
    let room = usize::from(area.width).saturating_sub(row.issue.chars().count() + 6);
    let block = frame().title(format!(" {} {} ", row.issue, cut(shot.title(&row.issue), room)));
    let inside = block.inner(area);
    f.render_widget(block, area);
    let width = usize::from(inside.width);
    let card = card(shot, row, width);
    // Длинный вопрос не вытесняет ленту целиком.
    let height = (card.len() as u16).min(inside.height * 2 / 3);
    let [top, _, feed] =
        Layout::vertical([Constraint::Length(height), Constraint::Length(1), Constraint::Fill(1)]).areas(inside);
    f.render_widget(Text::from(card), top);
    let up = reads_up(shot, row);
    let lines = if up { timeline(shot, row, width) } else { plan(shot, &row.issue, width) };
    let end = (lines.len() as u16).saturating_sub(feed.height);
    ui.back = ui.back.min(end);
    let from = if up { end - ui.back } else { ui.back };
    f.render_widget(Paragraph::new(lines).scroll((from, 0)), feed);
}

/// Что с задачей сейчас: состояние, чего от вас ждут, счёт вызовов и цена.
fn card(shot: &Shot, row: &Row, width: usize) -> Vec<Line<'static>> {
    let parked = shot.parked(&row.issue).map(|p| &p.why);
    let agent = shot.agent(&row.issue);
    let handed = shot.journal(&row.issue).is_some_and(Journal::ready);
    let state = match (row.group, parked) {
        (_, Some(why)) => capital(&clean(&words::trouble(why))),
        (Group::Waits, _) if agent.is_some() => "Просит разрешения: откройте сессию — o".into(),
        (Group::Waits, _) if shot.session(&row.issue).is_some() => "Агента остановили".into(),
        (Group::Waits, _) => "Эту задачу делает человек".into(),
        (Group::Works, _) if shot.session(&row.issue).is_none() => "В работе не из этой очереди".into(),
        (Group::Works, _) => match agent.map(Agent::state) {
            Some(State::Working) => "Работает".into(),
            _ if handed => "Работа сдана: очередь проверяет её и вливает".into(),
            Some(_) => "Сессия закончила ход".into(),
            None => "Сессия запускается".into(),
        },
        (Group::Next, _) => "Можно начинать".into(),
        (Group::Later, _) => "Ждёт другие задачи".into(),
        (Group::Dropped, _) => "Убрана из очереди".into(),
        (Group::Done, _) => "Сделана".into(),
    };
    let mut out: Vec<Line> = Vec::new();
    for (i, text) in wrap(&state, width.saturating_sub(2)).into_iter().enumerate() {
        let mark = if i == 0 { row.group.mark() } else { " ".into() };
        out.push(Line::from(vec![mark, " ".into(), text.bold()]));
    }
    let asked = matches!(parked, Some(Why::Question { .. }));
    if let Some(micros) = shot.journal(&row.issue).and_then(|j| j.wake(shot.now)).filter(|_| asked) {
        out.push(Line::from(format!("  {}", words::wake_price(micros))).fg(Color::Yellow));
    }
    if let Some(j) = shot.journal(&row.issue) {
        if !j.doing().is_empty() {
            out.push(Line::from(format!("  {}", cut(j.doing(), width.saturating_sub(2)))));
        }
        // Узкий экран обрежет строку справа: там то, что нужно реже.
        let spend = j.spend();
        let calls =
            format!("  ${:.2}{} · вызовов {}", dollars(spend.micros), words::and_volume(&spend), j.calls().len());
        let mut facts: Vec<Span> = vec![calls.into()];
        if j.failed() > 0 {
            facts.push(format!(" · с ошибкой {}", j.failed()).fg(Color::Red));
        }
        if let (Some(from), Some(last)) = (j.started(), j.last()) {
            let time = if handed {
                format!(" · работала {}", ago(last, from))
            } else {
                format!(" · тихо {} · идёт {}", ago(shot.now, last), ago(shot.now, from))
            };
            facts.push(time.into());
        }
        if !j.model().is_empty() {
            facts.push(format!(" · {}", short(j.model())).into());
        }
        if j.compactions() > 0 {
            facts.push(format!(" · сжатий {}", j.compactions()).into());
        }
        out.push(Line::from(facts).dim());
        let shown = j.calls().len().saturating_sub(width.saturating_sub(2));
        let bar = j.calls()[shown..].iter().map(|c| match c {
            Call::Ok => "▪".fg(Color::Green),
            Call::Failed => "▪".fg(Color::Red),
            Call::Running => "▪".fg(Color::Cyan),
        });
        out.push(Line::from_iter(["  ".into()].into_iter().chain(bar)));
        return out;
    }
    let runs: Vec<&Run> = shot.runs.iter().filter(|r| r.issue == row.issue).collect();
    if let Some(last) = runs.iter().rfind(|r| !r.side()) {
        let mut spend = Spend::default();
        runs.iter().for_each(|r| spend += r.total.spend);
        let calls: usize = runs.iter().map(|r| r.total.calls).sum();
        let model = short(&last.total.model);
        let volume = words::and_volume(&spend);
        out.push(Line::from(format!("  ${:.2}{volume} · вызовов {calls} · {model}", dollars(spend.micros))).dim());
    }
    out
}

/// Неначатая задача: чего она ждёт и что в ней сказано.
fn plan(shot: &Shot, id: &str, width: usize) -> Vec<Line<'static>> {
    let Some(is) = shot.issue(id) else { return Vec::new() };
    let open: HashSet<&str> = is.blockers().filter(|b| shot.issue(b).is_none_or(|x| !x.closed())).collect();
    let mut out = Vec::new();
    for b in is.blockers().filter(|b| open.contains(b)) {
        out.push(Line::from(vec!["ждёт ".dim(), b.to_owned().into(), format!(" {}", clean(shot.title(b))).dim()]));
    }
    if !out.is_empty() {
        out.push(Line::default());
    }
    out.extend(wrap(&clean(&is.description), width).into_iter().map(Line::from));
    out
}

/// Лента задачи: события очереди и слова агента вперемешку, по времени. От события видна первая
/// строка: вопрос целиком — в карточке, а подсказки для команд здесь не нужны.
fn timeline(shot: &Shot, row: &Row, width: usize) -> Vec<Line<'static>> {
    let mut all: Vec<(Timestamp, Vec<Line>)> = shot
        .events
        .iter()
        .filter(|e| e.issue.as_ref() == Some(&row.issue))
        .map(|e| (e.at, said(e.at, e.text.lines().next().unwrap_or_default(), TEXT_LINES, width, true)))
        .collect();
    if let Some(j) = shot.journal(&row.issue) {
        let steps = &j.steps()[j.steps().len().saturating_sub(STEPS)..];
        for (i, s) in steps.iter().enumerate() {
            let last = i + 1 == steps.len();
            let mut lines = said(s.at, &s.text, if last { LAST_LINES } else { TEXT_LINES }, width, false);
            if s.calls > 0 {
                let mut sum = vec![format!("       └ вызовов {} · {}", s.calls, ago(s.until, s.at)).dim()];
                if s.failed > 0 {
                    sum.push(format!(" · с ошибкой {}", s.failed).fg(Color::Red));
                }
                lines.push(Line::from(sum));
            }
            all.push((s.at, lines));
        }
    } else if let Some(run) = shot.runs.iter().rfind(|r| r.issue == row.issue && !r.total.report.is_empty()) {
        // Журнал законченной сессии не читаем: её последние слова есть на доске.
        let at = run.ended.unwrap_or(run.started);
        all.push((at, said(at, &run.total.report, LAST_LINES, width, false)));
    }
    all.sort_by_key(|(at, _)| *at);
    all.into_iter().flat_map(|(_, l)| l).collect()
}

/// Слова со временем слева; длинные обрезаются.
fn said(at: Timestamp, text: &str, most: usize, width: usize, quiet: bool) -> Vec<Line<'static>> {
    let time = at.to_zoned_datetime(TimeZone::system()).strftime("%H:%M").to_string();
    let mut text = wrap(&clean(text), width.saturating_sub(TIME));
    if text.len() > most {
        text.truncate(most);
        text.push("…".into());
    }
    let lines = text.into_iter().enumerate().map(|(i, l)| {
        let time = if i == 0 { time.as_str() } else { "" };
        Line::from(vec![format!("{time:TIME$}").dim(), if quiet { l.dim() } else { l.into() }])
    });
    lines.collect()
}

/// Строки не шире `width`: перенос по словам, отступ строки сохраняется.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let wide = |s: &str| Span::raw(s).width();
    let mut out = Vec::new();
    for line in text.lines() {
        let indent: String = line.chars().take_while(|c| *c == ' ').take(width / 2).collect();
        let mut now = indent.clone();
        for word in line.split_whitespace() {
            let gap = usize::from(now.len() > indent.len());
            if gap == 1 && wide(&now) + gap + wide(word) > width {
                out.push(std::mem::replace(&mut now, indent.clone()));
            } else if gap == 1 {
                now.push(' ');
            }
            // Слово длиннее строки режется: пути и ссылки видны целиком.
            for c in word.chars() {
                if now.len() > indent.len() && wide(&now) + wide(c.encode_utf8(&mut [0; 4])) > width {
                    out.push(std::mem::replace(&mut now, indent.clone()));
                }
                now.push(c);
            }
        }
        out.push(if now.len() > indent.len() { now } else { String::new() });
    }
    out
}

fn draw_bottom(f: &mut Frame, news: Rect, keys: Rect, shot: &Shot, ui: &Ui, current: Option<&Row>) {
    if let Some((issue, text)) = &ui.input {
        let hint = format!(" Ответ на вопрос {issue} · Enter — отправить, Esc — отмена");
        f.render_widget(Line::from(hint).dim(), news);
        // Видно конец набранного: там курсор.
        let room = usize::from(keys.width).saturating_sub(4);
        let tail: String = text.chars().skip(text.chars().count().saturating_sub(room)).collect();
        f.render_widget(Line::from(vec![" › ".fg(Color::Yellow), tail.into(), "▏".fg(Color::Yellow)]), keys);
        return;
    }
    let stands = shot.queue.as_ref().and_then(|q| match &q.pause {
        _ if !shot.running && q.moving() => Some("Очередь никто не ведёт".to_owned()),
        Some(why) if q.moving() => Some(format!("Новых задач не берёт, начатые доводит: {}", words::stands(why))),
        Some(why) => Some(format!("Очередь стоит: {}", words::stands(why))),
        None if !shot.running => Some("Очередь никто не ведёт".into()),
        None => None,
    });
    // Очереди уже нет: чем она закончилась сегодня.
    let ended = || shot.events.iter().rfind(|e| e.issue.is_none() && e.at >= shot.today);
    let stands = stands.or_else(|| ended().filter(|_| shot.queue.is_none()).map(|e| capital(&e.text)));
    let news_text = ui.flash.clone().or_else(|| shot.troubles.values().next().cloned()).or(stands);
    let text = cut(&news_text.unwrap_or_default(), usize::from(news.width).saturating_sub(2));
    f.render_widget(Line::from(format!(" {text}")).fg(Color::Yellow), news);

    // Только то, что сейчас сработает.
    let mut hints = Vec::new();
    if let Some(row) = current {
        hints.extend(ask(shot, row).map(|()| "a ответить"));
        hints.extend(open(shot, row).map(|_| "o открыть сессию (назад — Ctrl+Z)"));
        hints.extend(retry(shot, row).map(|_| "r вернуть в работу"));
        hints.extend(check(shot, row).map(|_| "c проверить как есть"));
        let gone = row.group == Group::Dropped;
        hints.extend(drop_or_return(shot, row).map(|_| if gone { "x вернуть в очередь" } else { "x убрать" }));
    }
    hints.extend(pause(shot).map(|a| if a == Action::Pause { "p пауза" } else { "p продолжить очередь" }));
    hints.extend(["↑↓ выбор", "PgUp PgDn текст", "q выход"]);
    f.render_widget(Line::from(format!(" {}", hints.join(" · "))).dim(), keys);
}

fn status_line(shot: &Shot) -> Line<'static> {
    let mut line = vec![match (&shot.queue, shot.running) {
        (None, _) => " очереди нет".into(),
        (Some(q), true) if q.pause.is_none() => " ▶ очередь идёт".fg(Color::Green),
        (Some(q), true) if q.moving() => " ‖ доводит начатое".fg(Color::Yellow),
        (Some(_), _) => " ‖ очередь стоит".fg(Color::Yellow),
    }];
    if let Some(set) = shot.set().filter(|_| shot.queue.is_some()) {
        line.push(format!(" · закрыто {} из {}", set.closed(), set.0.len()).into());
    }
    let whose = if shot.queue.is_some() { "за очередь" } else { "сегодня" };
    line.push(format!(" · {whose} ${:.2} по прайсу API", dollars(shot.spent())).into());
    for w in shot.limits.iter().flat_map(|(_, l)| &l.0).filter(|w| w.resets > shot.now) {
        let norm = w.line(shot.now);
        let used = format!("{:.0}%", w.used);
        line.push(format!(" │ {} ", w.name()).into());
        line.push(if w.used > norm + SLACK { used.fg(Color::Red) } else { used.into() });
        line.push(format!(" при норме {norm:.0}%").dim());
    }
    Line::from(line)
}

/// Без управляющих символов: слова агента не должны двигать курсор терминала.
fn clean(text: &str) -> String {
    text.replace('\t', "    ").chars().filter(|c| *c == '\n' || !c.is_control()).collect()
}

fn cut(text: &str, room: usize) -> String {
    let text = clean(text).replace('\n', " ");
    if text.chars().count() <= room {
        return text;
    }
    text.chars().take(room.saturating_sub(1)).chain(['…']).collect()
}

fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// «claude-opus-5-5» → «opus-5-5».
fn short(model: &str) -> String {
    clean(model.strip_prefix("claude-").unwrap_or(model))
}

fn ago(now: Timestamp, then: Timestamp) -> String {
    let secs = now.duration_since(then).max(SignedDuration::ZERO).as_secs();
    match secs {
        0..60 => format!("{secs} с"),
        60..3600 => format!("{} мин", secs / 60),
        _ => format!("{} ч {} мин", secs / 3600, secs % 3600 / 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_not_lost_and_lines_fit() {
        assert_eq!(wrap("- раз два три\n\n  - четыре пять", 9), ["- раз два", "три", "", "  -", "  четыре", "  пять"]);
        assert_eq!(wrap("а/длинный/путь", 5), ["а/дли", "нный/", "путь"]);
        assert_eq!(wrap("日本語", 4), ["日本", "語"]);
        assert_eq!(wrap("аб", 0), ["а", "б"]);
    }
}
