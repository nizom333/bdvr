//! Экран в терминале: слева задачи, справа выбранная, внизу строка ответа и клавиши. Две
//! вкладки: очередь — то, что идёт и ждёт человека, и все задачи проекта деревом.
//!
//! `Shot` — снимок всего, что видно. Рисование и клавиши зависят только от него, поэтому
//! проверяются без терминала. Очередью экран не управляет: он просит о действии, а выполняет
//! его `ui` — поручением на доске.

use std::borrow::Cow;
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
use crate::forest::{Forest, Hold, Set, Target};
use crate::how::How;
use crate::journal::{Call, Journal, Spend};
use crate::keys;
use crate::model::{HUMAN_LABEL, Issue, Status};
use crate::pace::{Limits, SLACK, STALE};
use crate::page;
use crate::prefs::{self, Prefs};
use crate::rate::{self, Level};
use crate::report::Report;
use crate::settings::{self, Layer, Value};
use crate::theme::{self, BAD, HEAD, OK, WARN, WORK};
use crate::tree::{self, Node, View};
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
    /// Умеет ли терминал экрана открыть вкладку.
    pub tabs: bool,
    pub now: Timestamp,
    /// Начало сегодняшнего дня.
    pub today: Timestamp,
    pub queue: Option<Queue>,
    /// С чем запущена очередь.
    pub how: Option<How>,
    /// С чем пошла бы очередь, запущенная сейчас без флагов.
    pub settled: How,
    /// Настройки из файлов: проекта и человека.
    pub files: Vec<Layer>,
    /// Что в файлах настроек пропущено и почему.
    pub skipped: Vec<String>,
    /// Очередь кто-то ведёт.
    pub running: bool,
    /// Очередь идёт на прежней версии программы.
    pub outdated: bool,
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
    /// Чего стоила каждая задача за всё время, по прайсу API.
    pub spent_by: HashMap<String, u64>,
    /// Сколько приёмочных проверок у задачи.
    pub checks: HashMap<String, usize>,
    /// Последний отчёт каждой задачи очереди.
    pub reports: HashMap<String, Report>,
    /// Комментарии задачи, выбранной в дереве.
    pub comments: Option<(String, Vec<String>)>,
    /// Какую задачу смотрят в дереве: её комментарии и читать.
    pub looking: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    Waits,
    /// Задача с меткой для человека: агент её не берёт.
    Yours,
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
            Self::Yours => "Делаете вы",
            Self::Works => "В работе",
            Self::Next => "Дальше",
            Self::Later => "Ждёт другие задачи",
            Self::Dropped => "Убраны из очереди",
            Self::Done => "Сделано очередью",
        }
    }

    fn mark(self) -> Span<'static> {
        match self {
            Self::Waits | Self::Yours => "●".fg(WARN),
            Self::Works => "●".fg(WORK),
            Self::Next | Self::Later => "○".into(),
            Self::Dropped => "×".dim(),
            Self::Done => "✓".fg(OK),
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
    /// Начать очередь на задаче или эпике, с вопросом перед каждой задачей.
    Run {
        epic: String,
    },
    /// То же на группе.
    RunGroup {
        group: String,
    },
    /// Записать настройку в файл проекта (`shared`) или человека; без `value` — убрать.
    Set {
        key: &'static str,
        value: Option<Value>,
        shared: bool,
    },
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Queue,
    Tasks,
    Settings,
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
    /// Откроется ли сессия новой вкладкой.
    pub fn opens_tab(&self) -> bool {
        self.tabs && self.setting("ui.open").text() == Some("tab")
    }

    /// Клавиша действия `keys.<name>`: своя или по умолчанию.
    pub fn key(&self, name: &str) -> char {
        keys::of(&self.files, name)
    }

    /// Действующее значение настройки из файлов человека и проекта.
    pub fn setting(&self, key: &str) -> Value {
        settings::find(key).map_or(Value::Unset, |e| settings::resolve(e, &self.files).0)
    }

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
                Group::Yours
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

    /// Токены и цена сессий этой очереди, а без неё — начатых сегодня, и сколько работали сами
    /// сессии; у идущей — по журналу.
    fn spent(&self) -> (Spend, SignedDuration) {
        let from = self.queue.as_ref().map_or(self.today, |q| q.started);
        let mut all = Spend::default();
        let mut time = SignedDuration::ZERO;
        for r in self.runs.iter().filter(|r| r.started >= from) {
            let journal = self.journals.get(&r.session);
            all += journal.map_or(r.total.spend, Journal::spend);
            if !r.side() {
                let to = r.ended.or_else(|| journal.and_then(Journal::last)).unwrap_or(r.started);
                time += to.duration_since(r.started).max(SignedDuration::ZERO);
            }
        }
        (all, time)
    }
}

/// Задача вернётся сама: от человека ничего не нужно.
fn returns(why: &Why) -> bool {
    matches!(why, Why::Limit { .. } | Why::Server { .. } | Why::Ready | Why::Recheck)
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
    pub tab: Tab,
    pub tree: View,
    /// Выбранная в дереве.
    pub picked: Option<String>,
    /// Под какой группой выбрана: задача с двумя метками стоит под обеими.
    pub picked_under: String,
    /// Набирают, что искать в дереве.
    pub finding: bool,
    /// Ждёт подтверждения запуск очереди на этой задаче.
    pub confirm: Option<String>,
    pub prefs: Prefs,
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

    /// Вставка из буфера: в поле ответа — целиком, одной строкой; вне его — ничего.
    pub fn paste(&mut self, pasted: &str) {
        if let Some((_, text)) = self.input.as_mut() {
            text.push_str(&pasted.split_whitespace().collect::<Vec<_>>().join(" "));
        } else if let Some(text) = self.prefs.typing() {
            text.push_str(pasted.trim());
        }
    }

    /// Разбирает клавишу. Буквы работают и в русской раскладке; свои клавиши переводит `keys`.
    pub fn press(&mut self, key: KeyEvent, shot: &Shot) -> Option<Action> {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        if control {
            return matches!(key.code, KeyCode::Char('c' | 'с')).then_some(Action::Quit);
        }
        let busy = self.input.is_some() || self.finding || self.prefs.typing().is_some() || self.prefs.capturing();
        if key.code == KeyCode::Tab && !busy {
            self.tab = match self.tab {
                Tab::Queue => Tab::Tasks,
                Tab::Tasks => Tab::Settings,
                Tab::Settings => Tab::Queue,
            };
            (self.flash, self.confirm, self.back) = (None, None, 0);
            self.prefs.leave();
            return None;
        }
        if self.tab == Tab::Settings {
            return self.prefs.press(key.code, shot, &mut self.flash);
        }
        if self.tab == Tab::Tasks {
            return self.press_tree(key, shot);
        }
        let rows = shot.rows();
        let row = self.current(&rows).cloned();
        let (older, newer) = match row.as_ref() {
            Some(r) if reads_up(shot, r) => (PAGE, 0),
            _ => (0, PAGE),
        };
        // Пока пишут ответ, вопрос можно листать.
        match key.code {
            KeyCode::PageUp => self.back = (self.back + older).saturating_sub(newer),
            KeyCode::PageDown => self.back = (self.back + newer).saturating_sub(older),
            _ if self.input.is_some() => return self.typed(key),
            _ => {}
        }
        let code = keys::pressed(&shot.files, key.code);
        self.flash = None;
        // Выбор держится за задачу, а не за место: она может переехать в другую группу.
        self.selected = row.as_ref().map(|r| r.issue.clone());
        match code {
            KeyCode::Char('q') | KeyCode::Esc => return Some(Action::Quit),
            KeyCode::Down | KeyCode::Char('j') => self.step(&rows, 1),
            KeyCode::Up | KeyCode::Char('k') => self.step(&rows, -1),
            KeyCode::Char('p') => return self.asked(pause(shot)),
            KeyCode::Char(c) => {
                let row = row?;
                let act = match c {
                    'a' => match ask(shot, &row) {
                        Ok(()) => {
                            self.input = Some((row.issue, String::new()));
                            self.back = 0;
                            return None;
                        }
                        Err(e) => Err(e.into()),
                    },
                    'o' => open(shot, &row),
                    'r' => retry(shot, &row),
                    'c' => check(shot, &row),
                    'x' => drop_or_return(shot, &row),
                    _ => return None,
                };
                return self.asked(act);
            }
            _ => {}
        }
        None
    }

    /// Задача, выбранная в дереве; пропавшая заменяется первой.
    pub fn looking(&self, nodes: &[Node]) -> Option<usize> {
        let same = |n: &Node| Some(&n.id) == self.picked.as_ref();
        let at = nodes.iter().position(|n| same(n) && n.under == self.picked_under);
        at.or_else(|| nodes.iter().position(same)).or((!nodes.is_empty()).then_some(0))
    }

    fn press_tree(&mut self, key: KeyEvent, shot: &Shot) -> Option<Action> {
        if self.finding {
            match key.code {
                KeyCode::Esc => (self.finding, self.tree.find) = (false, String::new()),
                KeyCode::Enter => self.finding = false,
                KeyCode::Backspace => drop(self.tree.find.pop()),
                KeyCode::Char(c) => self.tree.find.push(c),
                _ => {}
            }
            return None;
        }
        match key.code {
            KeyCode::PageUp => self.back = self.back.saturating_sub(PAGE),
            KeyCode::PageDown => self.back += PAGE,
            _ => {}
        }
        let code = keys::pressed(&shot.files, key.code);
        let nodes = shot.forest.as_ref().map(|f| tree::rows(f, &self.tree)).unwrap_or_default();
        let at = self.looking(&nodes);
        let node = at.map(|i| nodes[i].clone());
        let confirm = self.confirm.take();
        self.flash = None;
        let mut go = |to: usize| {
            self.picked = nodes.get(to).map(|n| n.id.clone());
            self.picked_under = nodes.get(to).map(|n| n.under.clone()).unwrap_or_default();
            self.back = 0;
        };
        let at = at.unwrap_or(0);
        match code {
            KeyCode::Esc if !self.tree.find.is_empty() => self.tree.find.clear(),
            KeyCode::Char('q') | KeyCode::Esc => return Some(Action::Quit),
            KeyCode::Down | KeyCode::Char('j') => go((at + 1).min(nodes.len().saturating_sub(1))),
            KeyCode::Up | KeyCode::Char('k') => go(at.saturating_sub(1)),
            KeyCode::Char('/') => self.finding = true,
            KeyCode::Char('z') => self.tree.closed = !self.tree.closed,
            KeyCode::Char('g') => self.tree.ready = !self.tree.ready,
            KeyCode::Char('v') => {
                (self.tree.groups, self.back) = (!self.tree.groups, 0);
                return None;
            }
            _ => {}
        }
        let node = node?;
        match code {
            KeyCode::Right | KeyCode::Enter | KeyCode::Char('l') if node.kids && !node.open => {
                self.tree.open.insert(node.id);
            }
            KeyCode::Right | KeyCode::Char('l') if node.open => go(at + 1),
            KeyCode::Left | KeyCode::Char('h') if node.open => drop(self.tree.open.remove(&node.id)),
            KeyCode::Left | KeyCode::Char('h') => {
                let parent = nodes[..at].iter().rposition(|n| n.depth + 1 == node.depth);
                if let Some(p) = parent {
                    go(p);
                }
            }
            KeyCode::Char('s') if confirm.as_ref() == Some(&node.id) => {
                return Some(match tree::group_of(&node.id) {
                    Some(name) => Action::RunGroup { group: name.to_owned() },
                    None => Action::Run { epic: node.id },
                });
            }
            KeyCode::Char('s') => match run(shot, &node.id) {
                Ok(()) => {
                    let on = tree::group_of(&node.id).map_or_else(|| node.id.clone(), |name| format!("группе {name}"));
                    let s = shot.key("start");
                    self.flash = Some(format!(
                        "Начать очередь на {on} с вопросом перед каждой задачей? {s} — да, другая клавиша — нет"
                    ));
                    self.confirm = Some(node.id);
                }
                Err(e) => self.flash = Some(e),
            },
            _ => {}
        }
        None
    }

    fn asked(&mut self, act: Asked) -> Option<Action> {
        act.map_err(|e| self.flash = Some(e.into_owned())).ok()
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

type Asked = Result<Action, Cow<'static, str>>;

/// Ответ клавиши очереди на задачу для человека: вернуть её некуда, она и так ваша.
const YOURS: &str = "задача для вас: сделайте её и закройте командой bd close";

fn pause(shot: &Shot) -> Asked {
    match &shot.queue {
        None => Err("очереди нет: начните её командой bdvr run".into()),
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
    let agent = shot.agent(&row.issue).ok_or(Cow::Borrowed("открыть нечего: у задачи сейчас нет работающей сессии"))?;
    Ok(Action::Open { session: agent.id.clone() })
}

fn retry(shot: &Shot, row: &Row) -> Asked {
    if row.group == Group::Yours {
        return Err(YOURS.into());
    }
    match shot.parked(&row.issue).map(|p| &p.why) {
        Some(Why::Question { .. }) => Err(format!("задача ждёт ответа: клавиша {}", shot.key("answer")).into()),
        Some(why) if !returns(why) => Ok(Action::Retry { issue: row.issue.clone() }),
        _ => Err("возвращать нечего: задача не отложена".into()),
    }
}

fn check(shot: &Shot, row: &Row) -> Asked {
    match shot.parked(&row.issue).map(|p| &p.why) {
        Some(Why::Question { .. } | Why::Ended | Why::Cost { .. }) => Ok(Action::Check { issue: row.issue.clone() }),
        _ => Err("проверять нечего: задача не ждёт ни ответа, ни решения".into()),
    }
}

fn drop_or_return(shot: &Shot, row: &Row) -> Asked {
    let q = shot.queue.as_ref().ok_or(Cow::Borrowed("очереди нет: убирать неоткуда"))?;
    if row.group == Group::Done {
        return Err("задача уже сделана".into());
    }
    if q.job(&row.issue).is_some_and(|j| !j.stopped) {
        return Err("её сейчас делает агент".into());
    }
    Ok(Action::Drop { issue: row.issue.clone() })
}

/// Можно ли начать очередь на задаче: другой очереди нет, и в ней есть что делать.
fn run(shot: &Shot, id: &str) -> Result<(), String> {
    if shot.queue.is_some() {
        return Err("очередь уже есть: её видно на вкладке очереди (Tab); новую — после bdvr stop".into());
    }
    let forest = shot.forest.as_ref().ok_or("задачи ещё не прочитаны")?;
    let (target, name) = match tree::group_of(id) {
        Some("") => return Err("это не группа: запустите задачу или эпик".into()),
        Some(name) => (Target::Group(name.to_owned()), format!("группе {name}")),
        None => {
            match forest.hold(id) {
                Some(Hold::Container) | None => {}
                Some(h) => return Err(format!("{id} {}: очереди здесь нечего делать", words::hold(&h))),
            }
            (Target::Epic(id.to_owned()), id.to_owned())
        }
    };
    match forest.set(&target) {
        Some(set) if set.next().is_some() => Ok(()),
        _ => Err(format!("в {name} нет готовых задач: {} покажет только готовые", shot.key("ready"))),
    }
}

/// Справа лента: читают с конца. Иначе — то, что ждёт человека, или описание задачи, с начала.
fn reads_up(shot: &Shot, row: &Row) -> bool {
    (row.group == Group::Done || shot.session(&row.issue).is_some()) && need(shot, row).is_none()
}

pub fn draw(f: &mut Frame, shot: &Shot, ui: &mut Ui) {
    paint(f, shot, ui);
    theme::paint(f.buffer_mut(), shot.setting("ui.theme").text().unwrap_or_default());
}

/// Список и карточка задачи: рядом или друг под другом, как велят `ui.card` и `ui.list_width`.
/// `auto` — ширина списка, пока её не задали.
fn split(area: Rect, shot: &Shot, auto: u16) -> [Rect; 2] {
    if shot.setting("ui.card").text() == Some("bottom") {
        return Layout::vertical([Constraint::Percentage(40), Constraint::Fill(1)]).areas(area);
    }
    let percent = shot.setting("ui.list_width").int().and_then(|n| u16::try_from(n).ok());
    let side = percent.map_or(auto, |p| area.width.saturating_mul(p) / 100);
    Layout::horizontal([Constraint::Length(side), Constraint::Fill(1)]).areas(area)
}

fn paint(f: &mut Frame, shot: &Shot, ui: &mut Ui) {
    let rows = shot.rows();
    let [main, news, keys, status] =
        Layout::vertical([Constraint::Fill(1), Constraint::Length(1), Constraint::Length(1), Constraint::Length(1)])
            .areas(f.area());
    if ui.tab == Tab::Tasks {
        draw_tree(f, main, shot, ui);
        draw_tree_bottom(f, news, keys, shot, ui);
        f.render_widget(status_line(shot), status);
        return;
    }
    if ui.tab == Tab::Settings {
        prefs::draw(f, [main, news, keys], shot, &ui.prefs, ui.flash.as_deref());
        f.render_widget(status_line(shot), status);
        return;
    }
    let [side, body] = split(main, shot, (main.width * 2 / 5).min(44));
    let current = ui.current(&rows).cloned();
    draw_side(f, side, shot, &rows, current.as_ref());
    match &current {
        Some(row) => draw_task(f, body, shot, row, ui),
        None => draw_empty(f, body, shot),
    }
    draw_bottom(f, news, keys, shot, ui, current.as_ref());
    f.render_widget(status_line(shot), status);
}

pub(crate) fn frame() -> Block<'static> {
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
    same_prefix(&rows.iter().map(|r| r.issue.as_str()).collect::<Vec<_>>())
}

fn same_prefix(ids: &[&str]) -> usize {
    let Some(first) = ids.first() else { return 0 };
    let starts = first.rmatch_indices('-').map(|(i, _)| i + 1);
    starts.into_iter().find(|&i| ids.iter().all(|id| id.starts_with(&first[..i]))).unwrap_or(0)
}

/// Значок задачи в дереве: что с ней сейчас для очереди.
fn hold_mark(hold: Option<&Hold>) -> Span<'static> {
    match hold {
        None => "▶".fg(OK),
        Some(Hold::Closed) => "✓".fg(OK),
        Some(Hold::Working) => "●".fg(WORK),
        Some(Hold::Deferred(_) | Hold::Merging(..)) => "‖".dim(),
        Some(Hold::Waits(_) | Hold::ParentWaits(..) | Hold::SharedFile(..)) => "⊘".fg(WARN),
        Some(Hold::Human) => "◆".fg(WARN),
        Some(Hold::Container) => "○".into(),
        Some(Hold::Status) => "?".dim(),
    }
}

/// Сложность столбиком, риск — восклицательным знаком.
fn badges(is: &Issue) -> Vec<Span<'static>> {
    let level = match Level::of(is) {
        Some(Level::Simple) => "▁",
        Some(Level::Medium) => "▄",
        Some(Level::Hard) => "█",
        None => " ",
    };
    let risk = if rate::risky(is) { "!".fg(BAD) } else { " ".into() };
    vec![format!(" P{}", is.priority).dim(), " ".into(), level.dim(), risk]
}

fn draw_tree(f: &mut Frame, area: Rect, shot: &Shot, ui: &mut Ui) {
    let Some(forest) = &shot.forest else { return draw_empty(f, area, shot) };
    let nodes = tree::rows(forest, &ui.tree);
    let [side, body] = split(area, shot, (area.width / 2).min(72));
    let at = ui.looking(&nodes);
    let issues = nodes.iter().map(|n| n.id.as_str()).filter(|id| tree::group_of(id).is_none());
    let same = same_prefix(&issues.collect::<Vec<_>>());
    let groups = if ui.tree.groups { forest.groups() } else { Vec::new() };
    let mut items = Vec::new();
    for n in &nodes {
        let fold = match (n.kids, n.open) {
            (false, _) => "  ",
            (true, false) => "▸ ",
            (true, true) => "▾ ",
        };
        if let Some(name) = tree::group_of(&n.id) {
            let tasks = group_tasks(&groups, name);
            let head = format!(" {fold}{} {}/{}", group_title(name), closed_among(forest, tasks), tasks.len());
            items.push(ListItem::new(Line::from(head).bold()));
            continue;
        }
        let Some(is) = forest.get(&n.id) else { continue };
        let id = &n.id[same.min(n.id.len())..];
        let mut line = vec![format!(" {}{fold}", "  ".repeat(n.depth)).into(), hold_mark(forest.hold(&n.id).as_ref())];
        line.push(format!(" {id}").into());
        line.extend(badges(is));
        let used: usize = line.iter().map(|s| s.content.chars().count()).sum();
        line.push(format!(" {}", cut(&is.title, usize::from(side.width).saturating_sub(used + 3))).dim());
        items.push(ListItem::new(Line::from(line)));
    }
    let mut title = format!(" Задачи · {} ", nodes.len());
    if ui.tree.groups {
        title = " Задачи по группам ".into();
    }
    if ui.tree.ready {
        title.push_str("· только готовые ");
    }
    if ui.tree.closed {
        title.push_str("· с закрытыми ");
    }
    if !ui.tree.find.is_empty() {
        title.push_str(&format!("· «{}» ", cut(&ui.tree.find, 20)));
    }
    let list = List::new(items).block(frame().title(title)).highlight_style(Style::new().reversed());
    f.render_stateful_widget(list, side, &mut ListState::default().with_selected(at));
    let Some(node) = at.map(|i| &nodes[i]) else {
        let text = if ui.tree.find.is_empty() && !ui.tree.ready {
            "Открытых задач нет."
        } else {
            "Ничего не найдено."
        };
        return f.render_widget(Paragraph::new(text).block(frame()), body);
    };
    let group = tree::group_of(&node.id);
    let title = match group {
        Some(name) => format!(" {} ", cut(group_title(name), usize::from(body.width).saturating_sub(4))),
        None => {
            let room = usize::from(body.width).saturating_sub(node.id.chars().count() + 6);
            format!(" {} {} ", node.id, cut(shot.title(&node.id), room))
        }
    };
    let block = frame().title(title);
    let inside = block.inner(body);
    f.render_widget(block, body);
    let width = usize::from(inside.width);
    let lines = match group {
        Some(name) => about_group(forest, name, group_tasks(&groups, name), width),
        None => about(shot, forest, &node.id, width),
    };
    ui.back = ui.back.min((lines.len() as u16).saturating_sub(inside.height));
    f.render_widget(Paragraph::new(lines).scroll((ui.back, 0)), inside);
}

fn group_title(name: &str) -> &str {
    if name.is_empty() { words::NO_GROUP } else { name }
}

fn group_tasks<'a>(groups: &'a [(&str, Vec<&'a str>)], name: &str) -> &'a [&'a str] {
    groups.iter().find(|g| g.0 == name).map_or(&[], |g| &g.1)
}

fn closed_among(forest: &Forest, ids: &[&str]) -> usize {
    ids.iter().filter(|id| forest.get(id).is_some_and(Issue::closed)).count()
}

/// Карточка группы: сколько сделано и что в ней, у настоящей группы — в порядке очереди.
fn about_group(forest: &Forest, name: &str, tasks: &[&str], width: usize) -> Vec<Line<'static>> {
    let count = format!("задач {}, закрыто {}", tasks.len(), closed_among(forest, tasks));
    let mut out = vec![Line::from(count).dim(), Line::default()];
    let queued = forest.set(&Target::Group(name.to_owned())).filter(|_| !name.is_empty());
    // Отложенных в наборе очереди нет: они идут после него.
    let mut order: Vec<&str> =
        queued.iter().flat_map(|s| s.0.iter().map(|r| r.id.as_str())).filter(|id| tasks.contains(id)).collect();
    let rest: Vec<&str> = tasks.iter().copied().filter(|id| !order.contains(id)).collect();
    order.extend(rest);
    for id in order {
        let title = forest.get(id).map_or("", |is| is.title.as_str());
        out.push(Line::from(vec![
            hold_mark(forest.hold(id).as_ref()),
            format!(" {id}").into(),
            format!(" {}", cut(title, width.saturating_sub(id.chars().count() + 4))).dim(),
        ]));
    }
    out
}

/// Карточка задачи в дереве: что с ней, сколько стоила, связи, текст и комментарии.
fn about(shot: &Shot, forest: &Forest, id: &str, width: usize) -> Vec<Line<'static>> {
    let Some(is) = forest.get(id) else { return Vec::new() };
    let hold = forest.hold(id);
    let state = hold.as_ref().map_or_else(|| "готова: очередь её возьмёт".to_owned(), words::hold);
    let mut facts = vec![format!("P{}", is.priority)];
    if !is.issue_type.is_empty() {
        facts.push(is.issue_type.clone());
    }
    facts.extend(Level::of(is).map(|l| l.label().trim_start_matches("complexity:").to_owned()));
    if rate::risky(is) {
        facts.push("рискованная".into());
    }
    let mut out = vec![Line::from(vec![
        hold_mark(hold.as_ref()),
        format!(" {} · {}", capital(&state), facts.join(" · ")).into(),
    ])];
    if let Some(said) = words::sizing(is) {
        out.push(Line::from(capital(&said).fg(WARN)));
    }
    if !is.closed() && is.issue_type != "epic" {
        // Идущая очередь помнит, с чем её запустили; без неё — настройки.
        let how = shot.how.as_ref().filter(|_| shot.queue.is_some()).unwrap_or(&shot.settled);
        let asked =
            rate::Asked { model: how.model.as_deref(), effort: how.effort.as_deref(), advisor: how.advisor.as_deref() };
        out.push(Line::from(format!("  {}", words::plan_line(how.picks.plan(asked, Level::of(is))))).dim());
    }
    let mut queue = Vec::new();
    if let Some(q) = &shot.queue {
        let said = if q.job(id).is_some() {
            Some("в очереди: делается")
        } else if q.parked(id).is_some() {
            Some("в очереди: отложена, подробности на вкладке очереди")
        } else if q.done.iter().any(|d| d == id) {
            Some("сделана этой очередью")
        } else if q.dropped.contains(id) {
            Some("убрана из очереди")
        } else {
            None
        };
        queue.extend(said.map(str::to_owned));
    }
    if let Some(&m) = shot.spent_by.get(id).filter(|m| **m > 0) {
        queue.push(format!("${:.2} по прайсу API", dollars(m)));
    }
    if let Some(&n) = shot.checks.get(id).filter(|n| **n > 0) {
        queue.push(format!("приёмочных проверок: {n}"));
    }
    if !queue.is_empty() {
        out.push(Line::from(format!("  {}", queue.join(" · "))).dim());
    }
    out.push(Line::default());
    let link = |word: &'static str, other: &str| {
        let done = forest.get(other).is_some_and(Issue::closed);
        let mark = if done { "✓ ".fg(OK) } else { "  ".into() };
        Line::from(vec![
            format!("{word} ").dim(),
            mark,
            other.to_owned().into(),
            format!(" {}", cut(shot.title(other), width.saturating_sub(other.len() + 16))).dim(),
        ])
    };
    let before = out.len();
    out.extend(is.blockers().map(|b| link("ждёт     ", b)));
    out.extend(forest.blocks(id).into_iter().map(|b| link("блокирует", b)));
    let kids = forest.children(id);
    if !kids.is_empty() {
        let closed = kids.iter().filter(|k| forest.get(k).is_some_and(Issue::closed)).count();
        out.push(Line::from(format!("внутри {} задач, закрыто {closed}", kids.len())).dim());
    }
    if out.len() > before {
        out.push(Line::default());
    }
    let mut text = clean(&is.description);
    for (title, part) in [("Критерии приёмки", &is.acceptance_criteria), ("Заметки", &is.notes)] {
        if !part.trim().is_empty() {
            text.push_str(&format!("\n\n## {title}\n\n{}", clean(part)));
        }
    }
    out.extend(page::lines(&text, width));
    if let Some((_, said)) = shot.comments.as_ref().filter(|(of, said)| of == id && !said.is_empty()) {
        out.push(Line::default());
        out.push(Line::from(format!("Комментарии · {}", said.len())).fg(HEAD).bold());
        for c in said {
            out.push(Line::default());
            out.extend(page::lines(&clean(c), width));
        }
    }
    out
}

fn draw_tree_bottom(f: &mut Frame, news: Rect, keys: Rect, shot: &Shot, ui: &Ui) {
    if ui.finding {
        f.render_widget(Line::from(" Поиск по ID и заголовку · Enter — оставить, Esc — сбросить").dim(), news);
        f.render_widget(Line::from(vec![" / ".fg(WARN), ui.tree.find.clone().into(), "▏".fg(WARN)]), keys);
        return;
    }
    let text = ui.flash.clone().or_else(|| shot.troubles.values().next().cloned()).unwrap_or_default();
    f.render_widget(Line::from(format!(" {}", cut(&text, usize::from(news.width).saturating_sub(2)))).fg(WARN), news);
    let closed = if ui.tree.closed { "скрыть закрытые" } else { "закрытые" };
    let ready = if ui.tree.ready { "все" } else { "только готовые" };
    let view = if ui.tree.groups { "по эпикам" } else { "по группам" };
    let hints = [
        "Tab настройки".to_owned(),
        "→← раскрыть".to_owned(),
        format!("{} {view}", shot.key("groups")),
        format!("{} поиск", shot.key("search")),
        format!("{} {closed}", shot.key("closed")),
        format!("{} {ready}", shot.key("ready")),
        format!("{} начать очередь", shot.key("start")),
        "PgUp PgDn текст".to_owned(),
        "q выход".to_owned(),
    ];
    f.render_widget(Line::from(format!(" {}", hints.join(" · "))).dim(), keys);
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
    let head = card(shot, row, width);
    let height = (head.len() as u16).min(inside.height / 2);
    let [top, _, body] =
        Layout::vertical([Constraint::Length(height), Constraint::Length(1), Constraint::Fill(1)]).areas(inside);
    f.render_widget(Text::from(head), top);
    let up = reads_up(shot, row);
    let lines = match need(shot, row) {
        Some(need) => asked(shot, row, &need, width),
        None if up => timeline(shot, row, width),
        None => plan(shot, &row.issue, width),
    };
    let end = (lines.len() as u16).saturating_sub(body.height);
    ui.back = ui.back.min(end);
    let from = if up { end - ui.back } else { ui.back };
    f.render_widget(Paragraph::new(lines).scroll((from, 0)), body);
}

/// Что задача ждёт от человека: вопрос агента или почему её работа не влита.
struct Need {
    title: &'static str,
    color: Color,
    text: String,
    question: bool,
}

fn need(shot: &Shot, row: &Row) -> Option<Need> {
    match shot.parked(&row.issue).map(|p| &p.why)? {
        Why::Question { text } => Some(Need { title: "Вопрос", color: WARN, text: text.clone(), question: true }),
        why if returns(why) => None,
        why => {
            let all = words::trouble(why);
            let (_, rest) = all.split_once('\n')?;
            Some(Need { title: "Подробности", color: BAD, text: rest.to_owned(), question: false })
        }
    }
}

/// Сверху панели: состояние одной строкой с ценой, временем и моделью, ниже — вызовы.
fn card(shot: &Shot, row: &Row, width: usize) -> Vec<Line<'static>> {
    let parked = shot.parked(&row.issue).map(|p| &p.why);
    let agent = shot.agent(&row.issue);
    let handed = shot.journal(&row.issue).is_some_and(Journal::ready);
    let state = match (row.group, parked) {
        (_, Some(Why::Question { .. })) => "Ждёт ответа".into(),
        (_, Some(why)) => capital(&clean(words::trouble(why).lines().next().unwrap_or_default())),
        (Group::Waits, _) if agent.is_some() => format!("Просит разрешения: откройте сессию — {}", shot.key("open")),
        (Group::Waits, _) if shot.session(&row.issue).is_some() => "Агента остановили".into(),
        (Group::Waits, _) => "Ждёт вас".into(),
        (Group::Yours, _) => "Эту задачу делаете вы".into(),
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
    let facts = facts(shot, row, handed).join(" · ");
    let mut out: Vec<Line> = Vec::new();
    let wide = |s: &str| Span::raw(s).width();
    if !facts.is_empty() && 2 + wide(&state) + 3 + wide(&facts) <= width {
        out.push(Line::from(vec![row.group.mark(), " ".into(), state.bold(), format!(" · {facts}").dim()]));
    } else {
        for (i, text) in wrap(&state, width.saturating_sub(2)).into_iter().enumerate() {
            let mark = if i == 0 { row.group.mark() } else { " ".into() };
            out.push(Line::from(vec![mark, " ".into(), text.bold()]));
        }
        out.extend(wrap(&facts, width.saturating_sub(2)).into_iter().map(|l| Line::from(format!("  {l}")).dim()));
    }
    let Some(j) = shot.journal(&row.issue) else { return out };
    if !j.doing().is_empty() {
        out.push(Line::from(format!("  {}", cut(j.doing(), width.saturating_sub(2)))));
    }
    let shown = j.calls().len().saturating_sub(width.saturating_sub(2));
    let bar = j.calls()[shown..].iter().map(|c| match c {
        Call::Ok => "▪".fg(OK),
        Call::Failed => "▪".fg(BAD),
        Call::Running => "▪".fg(WORK),
    });
    out.push(Line::from_iter(["  ".into()].into_iter().chain(bar)));
    out
}

/// Цена, токены, время и модель — по журналу идущей сессии, а без него — по итогам на доске.
fn facts(shot: &Shot, row: &Row, handed: bool) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(j) = shot.journal(&row.issue) {
        let spend = j.spend();
        out.extend((!words::unpriced(&spend)).then(|| format!("${:.2}", dollars(spend.micros))));
        out.extend((spend != Spend::default()).then(|| words::volume(&spend)));
        out.push(format!("вызовов {}", j.calls().len()));
        if j.failed() > 0 {
            out.push(format!("с ошибкой {}", j.failed()));
        }
        if let (Some(from), Some(last)) = (j.started(), j.last()) {
            if handed {
                out.push(format!("работала {}", ago(last, from)));
            } else {
                out.push(format!("тихо {}", ago(shot.now, last)));
                out.push(format!("идёт {}", ago(shot.now, from)));
            }
        }
        out.extend((!j.model().is_empty()).then(|| short(j.model())));
        if j.compactions() > 0 {
            out.push(format!("сжатий {}", j.compactions()));
        }
        return out;
    }
    let runs: Vec<&Run> = shot.runs.iter().filter(|r| r.issue == row.issue).collect();
    if let Some(last) = runs.iter().rfind(|r| !r.side()) {
        let mut spend = Spend::default();
        runs.iter().for_each(|r| spend += r.total.spend);
        out.extend((!words::unpriced(&spend)).then(|| format!("${:.2}", dollars(spend.micros))));
        out.extend((spend.input + spend.output + spend.written + spend.read > 0).then(|| words::volume(&spend)));
        out.push(format!("вызовов {}", runs.iter().map(|r| r.total.calls).sum::<usize>()));
        out.push(short(&last.total.model));
    }
    out
}

/// Задача ждёт человека. Сначала то, что нужно решить, затем последнее сообщение сессии,
/// затем события задачи; читают сверху.
fn asked(shot: &Shot, row: &Row, need: &Need, width: usize) -> Vec<Line<'static>> {
    let bar = || Span::styled("┃ ", Style::new().fg(need.color));
    let inner = width.saturating_sub(2);
    let mut out = vec![Line::from(vec![bar(), need.title.fg(need.color).bold()])];
    let text = if need.question {
        page::lines(&clean(&need.text), inner)
    } else {
        wrap(&clean(&need.text), inner).into_iter().map(Line::from).collect()
    };
    let price = shot.journal(&row.issue).and_then(|j| j.wake(shot.now)).filter(|_| need.question);
    let price = price.map(|micros| wrap(&words::wake_price(micros), inner)).unwrap_or_default();
    for line in text.into_iter().chain(price.into_iter().map(|l| Line::from(l).dim())) {
        out.push(Line::from([bar()].into_iter().chain(line.spans).collect::<Vec<_>>()).style(line.style));
    }
    if let Some((at, text)) = last_words(shot, row) {
        // Раздел «нужно решение» повторил бы вопрос, показанный выше.
        let text = if need.question { page::without(&text, "Needs a decision") } else { text };
        let lines = page::lines(&clean(spoken(&text)), width);
        if !lines.is_empty() {
            out.push(Line::default());
            out.push(Line::from(format!("Последнее сообщение сессии, {}", clock(at))).dim());
            out.extend(lines);
        }
    }
    let events: Vec<Line> =
        shot.events.iter().filter(|e| e.issue.as_ref() == Some(&row.issue)).map(|e| event(e, width)).collect();
    if !events.is_empty() {
        out.push(Line::default());
        out.extend(events);
    }
    out
}

/// Чем сессия закончила: по журналу, а без него — итог на доске.
fn last_words(shot: &Shot, row: &Row) -> Option<(Timestamp, String)> {
    // Отчёт прежней работы у открытой заново задачи — уже не о ней.
    let began = shot.runs.iter().rfind(|r| r.issue == row.issue && !r.side()).map(|r| r.started);
    if let Some(report) = shot.reports.get(&row.issue).filter(|r| began.is_none_or(|at| r.at >= at)) {
        return Some((report.at, report.text()));
    }
    if let Some(j) = shot.journal(&row.issue) {
        return Some((j.steps().last()?.at, j.report()));
    }
    let run = shot.runs.iter().rfind(|r| r.issue == row.issue && !r.total.report.is_empty())?;
    Some((run.ended.unwrap_or(run.started), run.total.report.clone()))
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
    out.extend(page::lines(&clean(&is.description), width));
    out
}

/// Лента задачи: события очереди и слова агента вперемешку, по времени. От события видна одна
/// строка: подробности — в карточке, а подсказки для команд здесь не нужны.
fn timeline(shot: &Shot, row: &Row, width: usize) -> Vec<Line<'static>> {
    let mut all: Vec<(Timestamp, Vec<Line>)> = shot
        .events
        .iter()
        .filter(|e| e.issue.as_ref() == Some(&row.issue))
        .map(|e| (e.at, vec![event(e, width)]))
        .collect();
    if let Some(j) = shot.journal(&row.issue) {
        let steps = &j.steps()[j.steps().len().saturating_sub(STEPS)..];
        for (i, s) in steps.iter().enumerate() {
            let last = i + 1 == steps.len();
            let mut lines = said(s.at, &s.text, if last { LAST_LINES } else { TEXT_LINES }, width);
            if s.calls > 0 {
                let mut sum = vec![format!("       └ вызовов {} · {}", s.calls, ago(s.until, s.at)).dim()];
                if s.failed > 0 {
                    sum.push(format!(" · с ошибкой {}", s.failed).fg(BAD));
                }
                lines.push(Line::from(sum));
            }
            all.push((s.at, lines));
        }
    } else if let Some((at, text)) = last_words(shot, row) {
        // Журнал законченной сессии не читаем: её последние слова есть на доске.
        all.push((at, said(at, &text, LAST_LINES, width)));
    }
    all.sort_by_key(|(at, _)| *at);
    all.into_iter().flat_map(|(_, l)| l).collect()
}

/// Событие очереди одной серой строкой. Вопрос целиком виден выше: здесь хватит «спрашивает».
fn event(e: &Event, width: usize) -> Line<'static> {
    let first = e.text.lines().next().unwrap_or_default();
    let first = if first.strip_prefix(words::ASKS).is_some_and(|r| r.starts_with(':')) { words::ASKS } else { first };
    Line::from(vec![format!("{:TIME$}", clock(e.at)).into(), cut(first, width.saturating_sub(TIME)).into()]).dim()
}

/// Слова агента со временем слева, в разметке; длинные обрезаются.
fn said(at: Timestamp, text: &str, most: usize, width: usize) -> Vec<Line<'static>> {
    let time = clock(at);
    let mut text = page::lines(&clean(spoken(text)), width.saturating_sub(TIME));
    if text.len() > most {
        text.truncate(most);
        text.push(Line::from("…"));
    }
    let lines = text.into_iter().enumerate().map(|(i, line)| {
        let time = if i == 0 { time.as_str() } else { "" };
        let spans = [format!("{time:TIME$}").dim()].into_iter().chain(line.spans);
        Line::from(spans.collect::<Vec<_>>()).style(line.style)
    });
    lines.collect()
}

/// Без слова READY в конце: оно для очереди, а не для человека.
fn spoken(text: &str) -> &str {
    let text = text.trim_end();
    match text.strip_suffix("READY") {
        Some(rest) if rest.is_empty() || rest.ends_with('\n') => rest.trim_end(),
        _ => text,
    }
}

fn clock(at: Timestamp) -> String {
    at.to_zoned_datetime(TimeZone::system()).strftime("%H:%M").to_string()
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
        let hint = format!(" Ответ на вопрос {issue} · Enter — отправить, Esc — отмена, PgUp PgDn — листать вопрос");
        f.render_widget(Line::from(hint).dim(), news);
        // Видно конец набранного: там курсор.
        let room = usize::from(keys.width).saturating_sub(4);
        let tail: String = text.chars().skip(text.chars().count().saturating_sub(room)).collect();
        f.render_widget(Line::from(vec![" › ".fg(WARN), tail.into(), "▏".fg(WARN)]), keys);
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
    // Причина остановки важнее: по ней человек знает, чего от него ждут.
    let stands = match stands {
        Some(why) if shot.outdated => Some(format!("{why} · {}", words::OUTDATED_MARK)),
        None => shot.outdated.then(|| capital(words::OUTDATED)),
        why => why,
    };
    let news_text = ui.flash.clone().or_else(|| shot.troubles.values().next().cloned()).or(stands);
    let text = cut(&news_text.unwrap_or_default(), usize::from(news.width).saturating_sub(2));
    f.render_widget(Line::from(format!(" {text}")).fg(WARN), news);

    // Только то, что сейчас сработает; для задачи человека — что делать ему.
    let close =
        current.filter(|r| r.group == Group::Yours).map(|r| format!("сделайте и закройте: bd close {}", r.issue));
    let mut hints: Vec<String> = close.into_iter().collect();
    let hint = |name: &str, what: &str| format!("{} {what}", shot.key(name));
    if let Some(row) = current {
        hints.extend(ask(shot, row).map(|()| hint("answer", "ответить")));
        let opens = if shot.opens_tab() {
            "сессия вкладкой"
        } else {
            "открыть сессию (назад — Ctrl+Z)"
        };
        hints.extend(open(shot, row).map(|_| hint("open", opens)));
        hints.extend(retry(shot, row).map(|_| hint("retry", "вернуть в работу")));
        hints.extend(check(shot, row).map(|_| hint("check", "проверить как есть")));
        let gone = row.group == Group::Dropped;
        let what = if gone { "вернуть в очередь" } else { "убрать" };
        hints.extend(drop_or_return(shot, row).map(|_| hint("drop", what)));
    }
    let paused = |a| if a == Action::Pause { "пауза" } else { "продолжить очередь" };
    hints.extend(pause(shot).map(|a| hint("pause", paused(a))));
    hints.extend(["↑↓ выбор", "Tab все задачи", "PgUp PgDn текст", "q выход"].map(str::to_owned));
    f.render_widget(Line::from(format!(" {}", hints.join(" · "))).dim(), keys);
}

fn status_line(shot: &Shot) -> Line<'static> {
    let mut line = vec![match (&shot.queue, shot.running) {
        (None, _) => " очереди нет".into(),
        (Some(q), true) if q.pause.is_none() => " ▶ очередь идёт".fg(OK),
        (Some(q), true) if q.moving() => " ‖ доводит начатое".fg(WARN),
        (Some(_), _) => " ‖ очередь стоит".fg(WARN),
    }];
    if let Some(set) = shot.set().filter(|_| shot.queue.is_some()) {
        line.push(format!(" · закрыто {} из {}", set.closed(), set.0.len()).into());
    }
    if let (Some(q), Some(h)) = (&shot.queue, &shot.how) {
        let said = words::running_with(h.parallel, h.ask, h.pace, h.cap, q.budget, q.day_budget);
        line.push(format!(" · {said}").into());
    }
    let whose = if shot.queue.is_some() { "за очередь" } else { "сегодня" };
    let (spend, time) = shot.spent();
    let (tokens, time) = (words::tokens(spend.tokens()), words::lasted(time));
    line.push(format!(" · {whose} {tokens} токенов, {time} работы сессий").into());
    for w in shot.limits.iter().flat_map(|(_, l)| &l.0).filter(|w| w.resets > shot.now) {
        let norm = w.line(shot.now);
        let used = format!("{:.0}%", w.used);
        line.push(format!(" │ {} ", w.name()).into());
        line.push(if w.used > norm + SLACK { used.fg(BAD) } else { used.into() });
        line.push(format!(" при норме {norm:.0}%").dim());
    }
    if let Some((at, _)) = shot.limits.as_ref().filter(|(at, _)| shot.now.duration_since(*at) >= STALE) {
        line.push(format!(" │ {}", words::stale(shot.now.duration_since(*at))).fg(WARN));
    }
    // Доллары — справка: в узком окне обрезаются они, а не лимиты.
    line.push(format!(" │ {} по прайсу API", words::money(spend.micros)).dim());
    Line::from(line)
}

/// Без управляющих символов: слова агента не должны двигать курсор терминала.
fn clean(text: &str) -> String {
    text.replace('\t', "    ").chars().filter(|c| *c == '\n' || !c.is_control()).collect()
}

pub(crate) fn cut(text: &str, room: usize) -> String {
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
    words::lasted(now.duration_since(then))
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
