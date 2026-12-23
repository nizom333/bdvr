//! Экран в терминале: слева список задач по спекам, справа выбранная, сверху — что нужно от
//! человека, внизу строка ответа и клавиши. Две вкладки: задачи и настройки.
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

use crate::board::{Delay, Event, Reason, Run};
use crate::claude::Agent;
use crate::engine::{Parked, Pause, Queue, State, Why};
use crate::forest::{Forest, Hold, Set, Target};
use crate::group;
use crate::how::How;
use crate::journal::{Call, Journal, Spend};
use crate::keys;
use crate::list::{self, Fold, Mark, group_of};
use crate::model::{HUMAN_LABEL, Issue, Status};
use crate::pace::{Limits, SLACK, STALE};
use crate::page;
use crate::prefs::{self, Prefs};
use crate::rate::{self, Level};
use crate::report::Report;
use crate::sessions::SILENT;
use crate::settings::{self, Layer, Value};
use crate::spans::{self, Sleep};
use crate::theme::{self, BAD, HEAD, OK, WARN, WORK};
use crate::words::{self, dollars};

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
    /// Какие готовые задачи очередь начнёт позже и почему: с доски, не свой расчёт.
    pub delays: Vec<Delay>,
    /// `None` — задачи ещё не прочитаны.
    pub forest: Option<Forest>,
    pub agents: Vec<Agent>,
    pub limits: Option<(Timestamp, Limits)>,
    /// Журналы сессий очереди, по короткому id.
    pub journals: HashMap<String, Journal>,
    pub events: Vec<Event>,
    /// Сессии этой очереди и сегодняшние.
    pub runs: Vec<Run>,
    /// Когда компьютер спал, пока шла очередь.
    pub sleeps: Vec<Sleep>,
    /// Что не прочиталось: откуда и почему.
    pub troubles: BTreeMap<&'static str, String>,
    /// Чего стоила каждая задача за всё время, по прайсу API.
    pub spent_by: HashMap<String, u64>,
    /// Сколько приёмочных проверок у задачи.
    pub checks: HashMap<String, usize>,
    /// Последний отчёт каждой задачи очереди.
    pub reports: HashMap<String, Report>,
    /// Комментарии задачи, выбранной в списке.
    pub comments: Option<(String, Vec<String>)>,
    /// Какую задачу смотрят в списке: её комментарии и читать.
    pub looking: Option<String>,
}

/// Что с задачей для клавиш и карточки.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    Waits,
    /// Задача с меткой для человека: агент её не берёт.
    Yours,
    Works,
    Dropped,
    Done,
    Open,
}

impl Group {
    fn mark(self) -> Span<'static> {
        match self {
            Self::Waits | Self::Yours => "●".fg(WARN),
            Self::Works => "●".fg(WORK),
            Self::Open => "○".into(),
            Self::Dropped => "×".dim(),
            Self::Done => "✓".fg(OK),
        }
    }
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
    /// Отложить, как `bd defer`.
    Defer {
        issue: String,
    },
    /// Вернуть отложенную, как `bd undefer`.
    Undefer {
        issue: String,
    },
    /// Положить ID в буфер обмена.
    Copy {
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
    /// То же на отмеченных задачах, как `bdvr run <ID>…`.
    RunMarked {
        issues: Vec<String>,
    },
    /// Записать задачи в группу, как `bdvr group add`.
    Group {
        name: String,
        issues: Vec<String>,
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
    Tasks,
    Settings,
}

impl Shot {
    fn issue(&self, id: &str) -> Option<&Issue> {
        self.forest.as_ref()?.get(id)
    }

    /// Запись о задержках переживает процесс очереди: верить ей можно, пока очередь ведут.
    fn delays(&self) -> &[Delay] {
        if self.running && self.queue.is_some() { &self.delays } else { &[] }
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

    /// Строки списка; пока задачи не прочитаны, их нет.
    fn list(&self, view: &Fold) -> Vec<list::Row> {
        let rows = |f| list::rows(f, self.queue.as_ref(), &self.agents, view);
        let mut rows = self.forest.as_ref().map(rows).unwrap_or_default();
        for row in &mut rows {
            let list::Row::Task { id, words: said, .. } = row else { continue };
            if (said == words::TURN_OVER || said == words::SESSION_STARTS) && self.handed(id) {
                *said = words::QUEUE_CHECKS.into();
            } else if said == words::AGENT_WORKS
                && let Some(quiet) = self.silent(id)
            {
                *said = words::silent(quiet);
            } else if said == words::CAN_START
                && let Some(delay) = self.delays().iter().find(|d| d.tasks.contains(id))
            {
                *said = words::delayed_task(&delay.why);
            }
        }
        rows
    }

    /// Сколько назад агент задачи писал в журнал; сон компьютера не в счёт.
    fn quiet(&self, id: &str) -> Option<SignedDuration> {
        let at = self.journal(id)?.active()?;
        Some(self.now.duration_since(at) - spans::asleep(&self.sleeps, at, self.now))
    }

    /// Работу задачи сдали: сессия словом READY или человек за неё.
    fn handed(&self, id: &str) -> bool {
        let by_person = self.queue.as_ref().is_some_and(|q| q.handed.contains(id));
        by_person || self.journal(id).is_some_and(Journal::ready)
    }

    /// Занятый агент, который молчит, а работу не сдал.
    fn silent(&self, id: &str) -> Option<SignedDuration> {
        let busy = self.agent(id).is_some_and(|a| a.state() == State::Working);
        let handed = self.journal(id).is_some_and(Journal::ready);
        self.quiet(id).filter(|quiet| busy && !handed && *quiet >= SILENT)
    }

    /// Задачу ведёт или уже сделала эта очередь: о ней есть сессия, события и вопросы.
    fn led(&self, id: &str) -> bool {
        let led = |q: &Queue| q.job(id).is_some() || q.parked(id).is_some() || q.done.iter().any(|d| d == id);
        self.queue.as_ref().is_some_and(led)
    }

    fn group(&self, id: &str) -> Group {
        if let Some(p) = self.parked(id) {
            return if returns(&p.why) { Group::Works } else { Group::Waits };
        }
        let q = self.queue.as_ref();
        if let Some((q, job)) = q.and_then(|q| Some((q, q.job(id)?))) {
            let asks = self.agent(id).is_some_and(|a| a.state() == State::Waiting);
            let halted = job.stopped && q.pause == Some(Pause::Stopped);
            return if asks || halted { Group::Waits } else { Group::Works };
        }
        let is = self.issue(id);
        if q.is_some_and(|q| q.done.iter().any(|d| d == id)) || is.is_some_and(Issue::closed) {
            return Group::Done;
        }
        if q.is_some_and(|q| q.dropped.contains(id)) {
            return Group::Dropped;
        }
        let human = is.is_some_and(|is| is.labels.iter().any(|l| l == HUMAN_LABEL));
        if is.is_some_and(|is| is.status == Status::InProgress) {
            return if human { Group::Yours } else { Group::Works };
        }
        match self.forest.as_ref().and_then(|f| f.hold(id)) {
            Some(Hold::Human) => Group::Yours,
            _ => Group::Open,
        }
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
    /// ID выбранной строки списка.
    pub selected: Option<String>,
    /// Под какой спекой или группой она выбрана: задача с двумя метками стоит под обеими.
    pub under: String,
    /// Ответ, который набирают, и на какую задачу.
    pub input: Option<(String, String)>,
    /// На сколько строк текст справа отмотан от своего начала: у ленты это конец.
    pub back: u16,
    /// Итог последнего действия.
    pub flash: Option<String>,
    pub tab: Tab,
    /// Как смотреть на список.
    pub view: Fold,
    /// Набирают, что искать в списке.
    pub finding: bool,
    /// Ждёт подтверждения запуск очереди на этой строке или на отмеченных.
    pub confirm: Option<String>,
    /// Отмеченные задачи в порядке отметки: по первой назовётся группа запуска.
    pub marked: Vec<String>,
    /// Имя группы, которое набирают, и для каких задач.
    pub naming: Option<(Vec<String>, String)>,
    pub prefs: Prefs,
}

impl Ui {
    /// Строки списка: выбранную задачу свёртка не прячет.
    fn rows(&self, shot: &Shot) -> Vec<list::Row> {
        let mut view = self.view.clone();
        view.keep.clone_from(&self.selected);
        shot.list(&view)
    }

    /// Где в них выбранная; пропавшую заменяет первая задача, которой нужен человек, или просто первая.
    fn at(&self, rows: &[list::Row]) -> Option<usize> {
        let same = |r: &list::Row| Some(r.key().0) == self.selected.as_deref();
        let at = rows.iter().position(|r| same(r) && r.key().1 == self.under);
        at.or_else(|| rows.iter().position(same))
            .or_else(|| rows.iter().position(|r| matches!(r, list::Row::Task { mark: Mark::Yours, .. })))
            .or_else(|| rows.iter().position(|r| matches!(r, list::Row::Task { .. })))
            .or((!rows.is_empty()).then_some(0))
    }

    /// Задача или эпик выбранной строки: чьи комментарии читать.
    pub fn looking(&self, shot: &Shot) -> Option<String> {
        let rows = self.rows(shot);
        match &rows[self.at(&rows)?] {
            list::Row::Task { id, .. } => Some(id.clone()),
            list::Row::Spec { id, .. } if !id.is_empty() && group_of(id).is_none() => Some(id.clone()),
            _ => None,
        }
    }

    fn pick(&mut self, rows: &[list::Row], at: usize) {
        if let Some((id, under)) = rows.get(at).map(list::Row::key) {
            (self.selected, self.under) = (Some(id.to_owned()), under.to_owned());
        }
    }

    fn go(&mut self, rows: &[list::Row], to: usize) {
        self.pick(rows, to.min(rows.len().saturating_sub(1)));
        self.back = 0;
    }

    /// Вставка из буфера: в поле ответа — целиком, одной строкой; вне его — ничего.
    pub fn paste(&mut self, pasted: &str) {
        if let Some((_, text)) = self.input.as_mut() {
            text.push_str(&pasted.split_whitespace().collect::<Vec<_>>().join(" "));
        } else if let Some((_, name)) = self.naming.as_mut() {
            name.push_str(pasted.trim());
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
        self.prune(shot);
        let busy = self.input.is_some()
            || self.naming.is_some()
            || self.finding
            || self.prefs.typing().is_some()
            || self.prefs.capturing();
        if key.code == KeyCode::Tab && !busy {
            self.tab = match self.tab {
                Tab::Tasks => Tab::Settings,
                Tab::Settings => Tab::Tasks,
            };
            (self.flash, self.confirm, self.back) = (None, None, 0);
            self.prefs.leave();
            return None;
        }
        if self.tab == Tab::Settings {
            return self.prefs.press(key.code, shot, &mut self.flash);
        }
        if self.finding {
            match key.code {
                KeyCode::Esc => (self.finding, self.view.find) = (false, String::new()),
                KeyCode::Enter => self.finding = false,
                KeyCode::Backspace => drop(self.view.find.pop()),
                KeyCode::Char(c) => self.view.find.push(c),
                _ => {}
            }
            return None;
        }
        let rows = self.rows(shot);
        let at = self.at(&rows);
        let row = at.map(|i| rows[i].clone());
        let task = match &row {
            Some(list::Row::Task { id, .. }) => Some(id.as_str()),
            _ => None,
        };
        let (older, newer) = if task.is_some_and(|id| reads_up(shot, id)) { (PAGE, 0) } else { (0, PAGE) };
        // Пока пишут ответ, вопрос можно листать.
        match key.code {
            KeyCode::PageUp => self.back = (self.back + older).saturating_sub(newer),
            KeyCode::PageDown => self.back = (self.back + newer).saturating_sub(older),
            _ if self.input.is_some() => return self.typed(key),
            _ if self.naming.is_some() => return self.named(key),
            _ => {}
        }
        let code = keys::pressed(&shot.files, key.code);
        let confirm = self.confirm.take();
        self.flash = None;
        // Выбор держится за задачу, а не за место: очередь переставляет и сворачивает строки.
        let at = at.unwrap_or(0);
        self.pick(&rows, at);
        match code {
            KeyCode::Esc if !self.marked.is_empty() => self.marked.clear(),
            KeyCode::Esc if !self.view.find.is_empty() => self.view.find.clear(),
            KeyCode::Char('q') | KeyCode::Esc => return Some(Action::Quit),
            KeyCode::Down | KeyCode::Char('j') => self.go(&rows, at + 1),
            KeyCode::Up | KeyCode::Char('k') => self.go(&rows, at.saturating_sub(1)),
            KeyCode::Char('/') => self.finding = true,
            KeyCode::Char('z') => self.view.closed = !self.view.closed,
            KeyCode::Char('g') => self.view.ready = !self.view.ready,
            KeyCode::Char('v') => (self.view.groups, self.back) = (!self.view.groups, 0),
            KeyCode::Char('p') => return self.asked(pause(shot)),
            KeyCode::Right | KeyCode::Enter | KeyCode::Left | KeyCode::Char('l' | 'h') => {
                self.fold(code, &rows, at);
            }
            KeyCode::Char(' ') => self.mark(shot, &rows, at),
            KeyCode::Char('t') => self.group(shot, row?),
            KeyCode::Char('s') if !self.marked.is_empty() => return self.start_marked(shot, confirm),
            KeyCode::Char('s') => return self.start(shot, row?, confirm),
            KeyCode::Char('b') => return self.defer(shot, &row?, confirm),
            KeyCode::Char('y') => return self.copy(&row?),
            KeyCode::Char(c) => {
                let id = task?;
                let act = match c {
                    'a' => match ask(shot, id) {
                        Ok(()) => {
                            self.input = Some((id.to_owned(), String::new()));
                            self.back = 0;
                            return None;
                        }
                        Err(e) => Err(e.into()),
                    },
                    'o' => open(shot, id),
                    'r' => retry(shot, id),
                    'c' => check(shot, id),
                    'x' => drop_or_return(shot, id),
                    _ => return None,
                };
                return self.asked(act);
            }
            _ => {}
        }
        None
    }

    /// Стрелки и `Enter`: раскрыть, свернуть, войти внутрь или выйти к спеке.
    fn fold(&mut self, code: KeyCode, rows: &[list::Row], at: usize) {
        let Some(row) = rows.get(at) else { return };
        let out = matches!(code, KeyCode::Left | KeyCode::Char('h'));
        let flip = |set: &mut HashSet<String>, spec: &String| {
            if !set.remove(spec) {
                set.insert(spec.clone());
            }
        };
        match row {
            list::Row::Spec { id, open, .. } if *open == out => drop(self.view.specs.insert(id.clone(), !out)),
            list::Row::Done { spec, open, .. } if *open == out => flip(&mut self.view.done, spec),
            list::Row::More { spec, open, .. } if *open == out => flip(&mut self.view.more, spec),
            _ if out => {
                let spec = row.key().1;
                let head = rows.iter().position(|r| matches!(r, list::Row::Spec { id, .. } if id == spec));
                if let Some(head) = head.filter(|&head| head != at) {
                    self.go(rows, head);
                }
            }
            list::Row::Task { .. } => {}
            _ if code != KeyCode::Enter => self.go(rows, at + 1),
            _ => {}
        }
    }

    /// Из отметок выпадают исчезнувшие и закрытые. Пока задачи не прочитаны, отметки ждут.
    fn prune(&mut self, shot: &Shot) {
        if let Some(forest) = &shot.forest {
            self.marked.retain(|id| unmarkable(forest, id).is_none());
        }
    }

    /// Пробел: отметить задачу под курсором или снять отметку и перейти к следующей.
    fn mark(&mut self, shot: &Shot, rows: &[list::Row], at: usize) {
        let Some(row) = rows.get(at) else { return };
        match markable(shot, row) {
            Ok(id) => {
                match self.marked.iter().position(|marked| *marked == id) {
                    Some(i) => drop(self.marked.remove(i)),
                    None => self.marked.push(id),
                }
                self.go(rows, at + 1);
            }
            Err(e) => self.flash = Some(e),
        }
    }

    /// Спрашивает имя группы для отмеченных, а без отметок для выбранной.
    fn group(&mut self, shot: &Shot, row: list::Row) {
        let issues =
            if self.marked.is_empty() { markable(shot, &row).map(|id| vec![id]) } else { Ok(self.marked.clone()) };
        match issues {
            Ok(issues) => self.naming = Some((issues, String::new())),
            Err(e) => self.flash = Some(e),
        }
    }

    fn named(&mut self, key: KeyEvent) -> Option<Action> {
        let (_, name) = self.naming.as_mut()?;
        match key.code {
            KeyCode::Esc => self.naming = None,
            KeyCode::Backspace => {
                name.pop();
                self.flash = None;
            }
            KeyCode::Char(c) => {
                name.push(c);
                self.flash = None;
            }
            KeyCode::Enter => {
                let said = name.trim().to_owned();
                if said.is_empty() {
                    self.naming = None;
                } else if let Err(e) = group::check_name(&said) {
                    self.flash = Some(e.to_string());
                } else {
                    let (issues, _) = self.naming.take()?;
                    return Some(Action::Group { name: said, issues });
                }
            }
            _ => {}
        }
        None
    }

    /// Как `start`, но на отмеченных: отметки сменились после вопроса — он задаётся заново.
    fn start_marked(&mut self, shot: &Shot, confirm: Option<String>) -> Option<Action> {
        if let Err(e) = run_marked(shot, &self.marked) {
            self.flash = Some(e);
            return None;
        }
        // Пробелов в ID строк нет, поэтому с вопросом о строке этот не спутать.
        let asked = format!("marked {}", self.marked.join(" "));
        if confirm.as_ref() == Some(&asked) {
            return Some(Action::RunMarked { issues: self.marked.clone() });
        }
        self.flash = Some(words::run_marked_ask(self.marked.len(), shot.key("start")));
        self.confirm = Some(asked);
        None
    }

    /// Первое нажатие спрашивает, второе на той же строке начинает очередь.
    fn start(&mut self, shot: &Shot, row: list::Row, confirm: Option<String>) -> Option<Action> {
        let id = match row {
            list::Row::Spec { id, .. } | list::Row::Task { id, .. } => id,
            _ => return None,
        };
        if confirm.as_ref() == Some(&id) {
            return Some(match group_of(&id) {
                Some(name) => Action::RunGroup { group: name.to_owned() },
                None => Action::Run { epic: id },
            });
        }
        match run(shot, &id) {
            Ok(()) => {
                let on = group_of(&id).map_or_else(|| id.clone(), |name| format!("группе {name}"));
                let s = shot.key("start");
                self.flash = Some(format!(
                    "Начать очередь на {on} с вопросом перед каждой задачей? {s} — да, другая клавиша — нет"
                ));
                self.confirm = Some(id);
            }
            Err(e) => self.flash = Some(e),
        }
        None
    }

    /// Как `start`: первое нажатие спрашивает, второе на той же строке откладывает или возвращает.
    fn defer(&mut self, shot: &Shot, row: &list::Row, confirm: Option<String>) -> Option<Action> {
        let Some(id) = named_task(row) else {
            self.flash = Some(words::DEFER_NOT_A_TASK.into());
            return None;
        };
        match deferral(shot, id) {
            Ok(back) => {
                // Вопрос помнит направление: задачу могли отложить, пока человек думал.
                let asked = format!("{} {id}", if back { "undefer" } else { "defer" });
                if confirm.as_ref() == Some(&asked) {
                    let issue = id.to_owned();
                    return Some(if back { Action::Undefer { issue } } else { Action::Defer { issue } });
                }
                self.flash = Some(words::defer_ask(id, back, shot.key("defer")));
                self.confirm = Some(asked);
            }
            Err(e) => self.flash = Some(e),
        }
        None
    }

    fn copy(&mut self, row: &list::Row) -> Option<Action> {
        match named_task(row) {
            Some(id) if plain_id(id) => return Some(Action::Copy { issue: id.to_owned() }),
            Some(_) => self.flash = Some(words::ODD_ID.into()),
            None => self.flash = Some(words::COPY_NOT_A_TASK.into()),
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

fn ask(shot: &Shot, id: &str) -> Result<(), &'static str> {
    match shot.parked(id).map(|p| &p.why) {
        Some(Why::Question { .. } | Why::Check { .. }) => Ok(()),
        _ => Err("эта задача ни о чём не спрашивает"),
    }
}

fn open(shot: &Shot, id: &str) -> Asked {
    let agent = shot.agent(id).ok_or(Cow::Borrowed("открыть нечего: у задачи сейчас нет работающей сессии"))?;
    Ok(Action::Open { session: agent.id.clone() })
}

fn retry(shot: &Shot, id: &str) -> Asked {
    if shot.group(id) == Group::Yours {
        return Err(YOURS.into());
    }
    match shot.parked(id).map(|p| &p.why) {
        Some(Why::Question { .. }) => Err(format!("задача ждёт ответа: клавиша {}", shot.key("answer")).into()),
        Some(why) if !returns(why) => Ok(Action::Retry { issue: id.to_owned() }),
        _ => Err("возвращать нечего: задача не отложена".into()),
    }
}

fn check(shot: &Shot, id: &str) -> Asked {
    match shot.parked(id).map(|p| &p.why) {
        Some(Why::Question { .. } | Why::Ended | Why::Cost { .. }) => Ok(Action::Check { issue: id.to_owned() }),
        _ => Err("проверять нечего: задача не ждёт ни ответа, ни решения".into()),
    }
}

fn drop_or_return(shot: &Shot, id: &str) -> Asked {
    let q = shot.queue.as_ref().ok_or(Cow::Borrowed("очереди нет: убирать неоткуда"))?;
    if shot.group(id) == Group::Done {
        return Err("задача уже сделана".into());
    }
    if q.job(id).is_some_and(|j| !j.stopped) {
        return Err("её сейчас делает агент".into());
    }
    // В списке весь проект, а очередь может идти по одному эпику или группе.
    let inside = || shot.set().is_some_and(|s| s.0.iter().any(|r| r.id == id));
    if !(shot.led(id) || q.dropped.contains(id) || inside()) {
        return Err("эта задача не из этой очереди".into());
    }
    Ok(Action::Drop { issue: id.to_owned() })
}

/// Задача или эпик строки: не группа, не «Без спеки» и не свёртка.
fn named_task(row: &list::Row) -> Option<&str> {
    match row {
        list::Row::Task { id, .. } => Some(id),
        list::Row::Spec { id, .. } if !id.is_empty() && group_of(id).is_none() => Some(id),
        _ => None,
    }
}

/// ID приходит из bd и уходит в терминал: управляющим знакам там не место.
fn plain_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_alphanumeric() || "-_.".contains(c))
}

/// Вернуть (`true`) или отложить задачу; отказ говорит почему.
fn deferral(shot: &Shot, id: &str) -> Result<bool, String> {
    let forest = shot.forest.as_ref().ok_or(NOT_READ)?;
    let issue = forest.get(id).ok_or_else(|| words::task_missing(id))?;
    // Метки `merging:` стоят только на главной: влитую узнают по ним же.
    let merged = || forest.issues().any(|main| !main.closed() && main.merging().any(|other| other == id));
    // Такую из отложенных по очереди вернёт она сама, не глядя на статус в bd.
    let held = |q: &Queue| q.job(id).is_some() || q.parked(id).is_some_and(|p| p.why.returns() || p.why.open());
    if issue.closed() {
        Err(words::defer_closed(id))
    } else if issue.held() || merged() {
        Err(words::defer_merging(id))
    } else if issue.status == Status::Deferred {
        Ok(true)
    } else if shot.queue.as_ref().is_some_and(held) {
        Err(words::defer_led(id))
    } else {
        Ok(false)
    }
}

/// Почему задачу нельзя отметить; `None` — можно.
fn unmarkable(forest: &Forest, id: &str) -> Option<String> {
    match forest.get(id) {
        None => Some(words::task_missing(id)),
        Some(x) if x.issue_type == "epic" => Some(words::mark_epic(id)),
        Some(x) if x.closed() => Some(words::mark_closed(id)),
        Some(_) => None,
    }
}

/// Задача строки, которую можно отметить.
fn markable(shot: &Shot, row: &list::Row) -> Result<String, String> {
    let id = match row {
        list::Row::Task { id, .. } => id,
        list::Row::Spec { id, .. } if !id.is_empty() && group_of(id).is_none() => id,
        _ => return Err(words::MARK_NOT_A_TASK.into()),
    };
    let forest = shot.forest.as_ref().ok_or(NOT_READ)?;
    unmarkable(forest, id).map_or_else(|| Ok(id.clone()), Err)
}

const NOT_READ: &str = "задачи ещё не прочитаны";
const BUSY: &str = "очередь уже есть: она в этом же списке; новую — после bdvr stop";

/// Отказы те же, что у `bdvr run <ID>…`: экран называет их до запуска.
fn run_marked(shot: &Shot, ids: &[String]) -> Result<(), String> {
    if shot.queue.is_some() {
        return Err(BUSY.into());
    }
    let forest = shot.forest.as_ref().ok_or(NOT_READ)?;
    group::gather(forest, ids).map(drop).map_err(|e| e.to_string())
}

/// Можно ли начать очередь на строке: другой очереди нет, и в ней есть что делать.
fn run(shot: &Shot, id: &str) -> Result<(), String> {
    if shot.queue.is_some() {
        return Err(BUSY.into());
    }
    let forest = shot.forest.as_ref().ok_or(NOT_READ)?;
    let (target, name) = match group_of(id) {
        Some("") => return Err("это не группа: запустите задачу или эпик".into()),
        Some(name) => (Target::Group(name.to_owned()), format!("группе {name}")),
        None if id.is_empty() => return Err("это не спека: запустите задачу или эпик".into()),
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
fn reads_up(shot: &Shot, id: &str) -> bool {
    shot.led(id) && (shot.group(id) == Group::Done || shot.session(id).is_some()) && need(shot, id).is_none()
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
    ui.prune(shot);
    let banner = (ui.tab == Tab::Tasks).then(|| banner(shot, usize::from(f.area().width))).flatten();
    let [top, main, news, keys, status] = Layout::vertical([
        Constraint::Length(u16::from(banner.is_some())),
        Constraint::Fill(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(f.area());
    f.render_widget(status_line(shot), status);
    if ui.tab == Tab::Settings {
        prefs::draw(f, [main, news, keys], shot, &ui.prefs, ui.flash.as_deref());
        return;
    }
    if let Some(banner) = banner {
        f.render_widget(banner, top);
    }
    let rows = ui.rows(shot);
    let row = ui.at(&rows).map(|i| &rows[i]);
    if shot.forest.is_none() {
        draw_empty(f, main, "Читаю задачи…");
    } else {
        let [side, body] = split(main, shot, (main.width / 2).min(60));
        draw_list(f, side, ui, &rows, ui.at(&rows));
        draw_card(f, body, shot, ui, row);
    }
    draw_bottom(f, news, keys, shot, ui, row);
}

/// Верхняя строка: сколько задач ждёт человека, что решить по первой и какой клавишей.
fn banner(shot: &Shot, width: usize) -> Option<Line<'static>> {
    let all = list::yours(shot.forest.as_ref()?, shot.queue.as_ref(), &shot.agents);
    let first = all.first()?;
    let how = format!(" → {}", decide(shot, &first.id));
    let said = format!(" {}: «{}» — {}", words::need_you(all.len()), first.title, first.words);
    // Клавиша видна всегда: режется то, что перед ней.
    let said = cut_words(&said, width.saturating_sub(how.chars().count()));
    Some(Line::from(vec![said.fg(WARN).bold(), how.fg(WARN)]))
}

/// Чем человек решает дело этой задачи.
fn decide(shot: &Shot, id: &str) -> String {
    let key = |name, what: &str| format!("{} {what}", shot.key(name));
    let parked = shot.parked(id).map(|p| &p.why);
    let halted =
        shot.queue.as_ref().is_some_and(|q| q.pause == Some(Pause::Stopped) && q.job(id).is_some_and(|j| j.stopped));
    // Готовая работа ждёт согласия, а не слов агенту.
    if parked.is_some_and(Why::consent) && retry(shot, id).is_ok() {
        key("retry", "согласиться")
    } else if ask(shot, id).is_ok() {
        key("answer", "ответить")
    } else if halted {
        key("pause", "продолжить")
    } else if matches!(parked, None | Some(Why::Dialog)) && open(shot, id).is_ok() {
        key("open", "открыть сессию")
    } else if retry(shot, id).is_ok() {
        key("retry", "вернуть в работу")
    } else {
        format!("bd close {id}")
    }
}

pub(crate) fn frame() -> Block<'static> {
    Block::bordered().border_type(BorderType::Rounded).border_style(Style::new().dim())
}

/// Сколько байт в начале номеров одинаково: имя проекта занимало бы место названия задачи.
fn same_prefix(ids: &[&str]) -> usize {
    let Some(first) = ids.first() else { return 0 };
    let starts = first.rmatch_indices('-').map(|(i, _)| i + 1);
    starts.into_iter().find(|&i| ids.iter().all(|id| id.starts_with(&first[..i]))).unwrap_or(0)
}

/// Значок задачи в карточке: что с ней сейчас для очереди.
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

/// Задача занимает две строки: название и что с ней; спека, «сделано» и «ещё» — одну.
/// Знак отмеченной задачи в списке.
const MARKED: &str = "▣";

fn draw_list(f: &mut Frame, area: Rect, ui: &Ui, rows: &[list::Row], at: Option<usize>) {
    let room = usize::from(area.width).saturating_sub(2);
    let ids = rows.iter().filter(|r| matches!(r, list::Row::Task { .. })).map(|r| r.key().0);
    let same = same_prefix(&ids.collect::<Vec<_>>());
    let fold = |open: bool| if open { '▾' } else { '▸' };
    let mut items = Vec::new();
    for row in rows {
        items.push(match row {
            list::Row::Spec { id, title, open, ready, waiting, closed, .. } => {
                let counts = if *open { String::new() } else { words::spec_counts(*ready, *waiting, *closed) };
                let title = cut_words(title, room.saturating_sub(counts.chars().count() + 3));
                let before = if ui.marked.contains(id) { MARKED.fg(HEAD) } else { " ".into() };
                let fold = format!("{} ", fold(*open)).into();
                ListItem::new(Line::from(vec![before, fold, title.bold(), counts.dim()]))
            }
            list::Row::Task { id, title, mark, words, .. } => {
                let before = if ui.marked.contains(id) {
                    vec![" ".into(), MARKED.fg(HEAD), " ".into()]
                } else {
                    vec!["   ".into()]
                };
                let id = &id[same.min(id.len())..];
                let (sign, said) = match mark {
                    Mark::Yours => ("●".fg(WARN), Style::new().fg(WARN)),
                    Mark::Works => ("●".fg(WORK), Style::new().dim()),
                    Mark::Ready => ("▶".fg(OK), Style::new().dim()),
                    Mark::Waits => ("○".dim(), Style::new().dim()),
                    Mark::Done => ("✓".fg(OK), Style::new().dim()),
                };
                let title = cut_words(title, room.saturating_sub(id.chars().count() + 6));
                let mut head = Line::from(before);
                head.extend([sign, format!(" {id} {title}").into()]);
                let words = cut_words(words, room.saturating_sub(5));
                ListItem::new(vec![head, Line::from(vec!["     ".into(), Span::styled(words, said)])])
            }
            list::Row::Done { count, open, .. } => {
                ListItem::new(Line::from(format!("   {} {}", fold(*open), words::done_count(*count))).dim())
            }
            list::Row::More { count, open, .. } => {
                ListItem::new(Line::from(format!("   {} {}", fold(*open), words::more_count(*count))).dim())
            }
        });
    }
    let view = &ui.view;
    let mut title =
        String::from(if view.groups { " Задачи по группам " } else { " Задачи проекта " });
    if view.ready {
        title.push_str("· только готовые ");
    }
    if view.closed {
        title.push_str("· с закрытыми ");
    }
    if !view.find.is_empty() {
        title.push_str(&format!("· «{}» ", cut(&view.find, 20)));
    }
    let list = List::new(items).block(frame().title(title)).highlight_style(Style::new().reversed());
    f.render_stateful_widget(list, area, &mut ListState::default().with_selected(at));
}

fn draw_card(f: &mut Frame, area: Rect, shot: &Shot, ui: &mut Ui, row: Option<&list::Row>) {
    let Some(forest) = &shot.forest else { return };
    let Some(row) = row else {
        let filtered = ui.view.ready || !ui.view.find.is_empty();
        return draw_empty(f, area, if filtered { "Ничего не найдено." } else { "Открытых задач нет." });
    };
    // У «сделано» и «ещё» своей карточки нет: видна их спека.
    let id = match row {
        list::Row::Task { id, .. } if shot.led(id) => return draw_task(f, area, shot, id, ui),
        list::Row::Task { id, .. } => id.as_str(),
        _ => row.key().1,
    };
    let group = group_of(id);
    let title = match group {
        Some(name) => cut(group_title(name), usize::from(area.width).saturating_sub(4)),
        None if id.is_empty() => words::NO_SPEC.to_owned(),
        None => {
            let room = usize::from(area.width).saturating_sub(id.chars().count() + 6);
            format!("{id} {}", cut(shot.title(id), room))
        }
    };
    let block = frame().title(format!(" {title} "));
    let inside = block.inner(area);
    f.render_widget(block, area);
    let width = usize::from(inside.width);
    let groups = if group.is_some() { forest.groups() } else { Vec::new() };
    let lines = match group {
        Some(name) => about_group(forest, name, group_tasks(&groups, name), width),
        None if id.is_empty() => {
            let loose: Vec<&str> = forest.listed().into_iter().filter(|id| forest.spec(id).is_none()).collect();
            about_group(forest, "", &loose, width)
        }
        None => about(shot, forest, id, width),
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

/// Приоритет, вид, сложность и риск: в списке их нет.
fn labels(is: &Issue) -> Vec<String> {
    let mut out = vec![format!("P{}", is.priority)];
    if !is.issue_type.is_empty() {
        out.push(is.issue_type.clone());
    }
    out.extend(Level::of(is).map(|l| l.label().trim_start_matches("complexity:").to_owned()));
    if rate::risky(is) {
        out.push("рискованная".into());
    }
    out
}

/// Карточка задачи, которую очередь не вела, и эпика: что с ней, сколько стоила, связи и текст.
fn about(shot: &Shot, forest: &Forest, id: &str, width: usize) -> Vec<Line<'static>> {
    let Some(is) = forest.get(id) else { return Vec::new() };
    let hold = forest.hold(id);
    let state = hold.as_ref().map_or_else(|| "готова: очередь её возьмёт".to_owned(), words::hold);
    // Карточка узкая: строки переносятся, а не обрезаются у края.
    let folded = |text: String| {
        let lines = wrap(&text, width.saturating_sub(2));
        lines.into_iter().map(|l| format!("  {l}")).collect::<Vec<_>>()
    };
    let mut out: Vec<Line> =
        folded(format!("{} · {}", capital(&state), labels(is).join(" · "))).into_iter().map(Line::from).collect();
    if let Some(first) = out.first_mut() {
        let said = first.to_string().trim_start().to_owned();
        *first = Line::from(vec![hold_mark(hold.as_ref()), format!(" {said}").into()]);
    }
    if let Some(said) = words::sizing(is) {
        out.extend(folded(capital(&said)).into_iter().map(|l| Line::from(l.trim_start().to_owned()).fg(WARN)));
    }
    if !is.closed() && is.issue_type != "epic" {
        // Идущая очередь помнит, с чем её запустили; без неё — настройки.
        let how = shot.how.as_ref().filter(|_| shot.queue.is_some()).unwrap_or(&shot.settled);
        let asked =
            rate::Asked { model: how.model.as_deref(), effort: how.effort.as_deref(), advisor: how.advisor.as_deref() };
        let plan = words::plan_line(how.picks.plan(asked, Level::of(is)));
        out.extend(folded(plan).into_iter().map(|l| Line::from(l).dim()));
    }
    let mut facts = Vec::new();
    if shot.queue.as_ref().is_some_and(|q| q.dropped.contains(id)) {
        facts.push("убрана из очереди".to_owned());
    }
    if let Some(&m) = shot.spent_by.get(id).filter(|m| **m > 0) {
        facts.push(format!("${:.2} по прайсу API", dollars(m)));
    }
    if let Some(&n) = shot.checks.get(id).filter(|n| **n > 0) {
        facts.push(format!("приёмочных проверок: {n}"));
    }
    if !facts.is_empty() {
        out.extend(folded(facts.join(" · ")).into_iter().map(|l| Line::from(l).dim()));
    }
    out.push(Line::default());
    out.extend(written(shot, forest, id, width));
    out
}

/// Что записано в задаче: связи, описание, критерии, заметки и комментарии.
fn written(shot: &Shot, forest: &Forest, id: &str, width: usize) -> Vec<Line<'static>> {
    let Some(is) = forest.get(id) else { return Vec::new() };
    let mut out = Vec::new();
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
    out.extend(is.blockers().map(|b| link("ждёт     ", b)));
    out.extend(forest.blocks(id).into_iter().map(|b| link("блокирует", b)));
    let kids = forest.children(id);
    if !kids.is_empty() {
        let closed = kids.iter().filter(|k| forest.get(k).is_some_and(Issue::closed)).count();
        out.push(Line::from(format!("внутри {} задач, закрыто {closed}", kids.len())).dim());
    }
    if !out.is_empty() {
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

fn draw_empty(f: &mut Frame, area: Rect, text: &str) {
    f.render_widget(Paragraph::new(text).wrap(Wrap { trim: false }).block(frame()), area);
}

fn draw_task(f: &mut Frame, area: Rect, shot: &Shot, id: &str, ui: &mut Ui) {
    let room = usize::from(area.width).saturating_sub(id.chars().count() + 6);
    let block = frame().title(format!(" {id} {} ", cut(shot.title(id), room)));
    let inside = block.inner(area);
    f.render_widget(block, area);
    let width = usize::from(inside.width);
    let head = card(shot, id, width);
    let height = (head.len() as u16).min(inside.height / 2);
    let [top, _, body] =
        Layout::vertical([Constraint::Length(height), Constraint::Length(1), Constraint::Fill(1)]).areas(inside);
    f.render_widget(Text::from(head), top);
    let up = reads_up(shot, id);
    let text = shot.forest.as_ref().map(|f| written(shot, f, id, width)).unwrap_or_default();
    // Сначала то, ради чего задачу открыли: вопрос читают сверху, ленту — с конца.
    let lines = match need(shot, id) {
        Some(need) => [asked(shot, id, &need, width), vec![Line::default()], text].concat(),
        None if up => [text, vec![Line::default()], timeline(shot, id, width)].concat(),
        None => text,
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

fn need(shot: &Shot, id: &str) -> Option<Need> {
    match shot.parked(id).map(|p| &p.why)? {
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
fn card(shot: &Shot, id: &str, width: usize) -> Vec<Line<'static>> {
    let parked = shot.parked(id).map(|p| &p.why);
    let agent = shot.agent(id);
    let handed = shot.journal(id).is_some_and(Journal::ready);
    let group = shot.group(id);
    let state = match (group, parked) {
        (_, Some(Why::Question { .. })) => "Ждёт ответа".into(),
        (_, Some(why)) => capital(&clean(words::trouble(why).lines().next().unwrap_or_default())),
        (Group::Waits, _) if agent.is_some() => format!("Просит разрешения: откройте сессию — {}", shot.key("open")),
        (Group::Waits, _) if shot.session(id).is_some() => "Агента остановили".into(),
        (Group::Waits, _) => "Ждёт вас".into(),
        (Group::Yours, _) => "Эту задачу делаете вы".into(),
        (Group::Works, _) if shot.session(id).is_none() => "В работе не из этой очереди".into(),
        (Group::Works, _) => match agent.map(Agent::state) {
            Some(State::Working) => {
                shot.silent(id).map_or_else(|| "Работает".into(), |quiet| capital(&words::silent(quiet)))
            }
            _ if handed => "Работа сдана: очередь проверяет её и вливает".into(),
            Some(_) => "Сессия закончила ход".into(),
            None => "Сессия запускается".into(),
        },
        (Group::Open, _) => "Ждёт своей очереди".into(),
        (Group::Dropped, _) => "Убрана из очереди".into(),
        (Group::Done, _) => "Сделана".into(),
    };
    let facts = facts(shot, id, handed).join(" · ");
    let mut out: Vec<Line> = Vec::new();
    let wide = |s: &str| Span::raw(s).width();
    if !facts.is_empty() && 2 + wide(&state) + 3 + wide(&facts) <= width {
        out.push(Line::from(vec![group.mark(), " ".into(), state.bold(), format!(" · {facts}").dim()]));
    } else {
        for (i, text) in wrap(&state, width.saturating_sub(2)).into_iter().enumerate() {
            let mark = if i == 0 { group.mark() } else { " ".into() };
            out.push(Line::from(vec![mark, " ".into(), text.bold()]));
        }
        out.extend(wrap(&facts, width.saturating_sub(2)).into_iter().map(|l| Line::from(format!("  {l}")).dim()));
    }
    if let Some(is) = shot.issue(id) {
        let mut more = labels(is);
        more.extend(shot.checks.get(id).filter(|n| **n > 0).map(|n| format!("приёмочных проверок: {n}")));
        out.extend(
            wrap(&more.join(" · "), width.saturating_sub(2)).into_iter().map(|l| Line::from(format!("  {l}")).dim()),
        );
        out.extend(words::sizing(is).map(|said| Line::from(capital(&said).fg(WARN))));
    }
    let Some(j) = shot.journal(id) else { return out };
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
fn facts(shot: &Shot, id: &str, handed: bool) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(j) = shot.journal(id) {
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
                // Задачу могли делать несколько сессий: идёт она с первой.
                let own = shot.runs.iter().filter(|r| r.issue == id && !r.side());
                let from = own.map(|r| r.started).fold(from, Timestamp::min);
                let asleep = spans::asleep(&shot.sleeps, from, shot.now);
                out.push(format!("идёт {}", words::lasted(shot.now.duration_since(from) - asleep)));
                out.extend(shot.quiet(id).map(words::wrote));
                out.extend((asleep >= SignedDuration::from_mins(1)).then(|| words::slept(asleep)));
            }
        }
        out.extend((!j.model().is_empty()).then(|| short(j.model())));
        if j.compactions() > 0 {
            out.push(format!("сжатий {}", j.compactions()));
        }
        return out;
    }
    let runs: Vec<&Run> = shot.runs.iter().filter(|r| r.issue == id).collect();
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
fn asked(shot: &Shot, id: &str, need: &Need, width: usize) -> Vec<Line<'static>> {
    let bar = || Span::styled("┃ ", Style::new().fg(need.color));
    let inner = width.saturating_sub(2);
    let mut out = vec![Line::from(vec![bar(), need.title.fg(need.color).bold()])];
    let text = if need.question {
        page::lines(&clean(&need.text), inner)
    } else {
        wrap(&clean(&need.text), inner).into_iter().map(Line::from).collect()
    };
    let price = shot.journal(id).and_then(|j| j.wake(shot.now)).filter(|_| need.question);
    let price = price.map(|micros| wrap(&words::wake_price(micros), inner)).unwrap_or_default();
    for line in text.into_iter().chain(price.into_iter().map(|l| Line::from(l).dim())) {
        out.push(Line::from([bar()].into_iter().chain(line.spans).collect::<Vec<_>>()).style(line.style));
    }
    if let Some((at, text)) = last_words(shot, id) {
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
        shot.events.iter().filter(|e| e.issue.as_deref() == Some(id)).map(|e| event(e, width)).collect();
    if !events.is_empty() {
        out.push(Line::default());
        out.extend(events);
    }
    out
}

/// Чем сессия закончила: по журналу, а без него — итог на доске.
fn last_words(shot: &Shot, id: &str) -> Option<(Timestamp, String)> {
    // Отчёт прежней работы у открытой заново задачи — уже не о ней.
    let began = shot.runs.iter().rfind(|r| r.issue == id && !r.side()).map(|r| r.started);
    if let Some(report) = shot.reports.get(id).filter(|r| began.is_none_or(|at| r.at >= at)) {
        return Some((report.at, report.text()));
    }
    if let Some(j) = shot.journal(id) {
        return Some((j.steps().last()?.at, j.report()));
    }
    let run = shot.runs.iter().rfind(|r| r.issue == id && !r.total.report.is_empty())?;
    Some((run.ended.unwrap_or(run.started), run.total.report.clone()))
}

/// Лента задачи: события очереди и слова агента вперемешку, по времени. От события видна одна
/// строка: подробности — в карточке, а подсказки для команд здесь не нужны.
fn timeline(shot: &Shot, id: &str, width: usize) -> Vec<Line<'static>> {
    let mut all: Vec<(Timestamp, Vec<Line>)> =
        shot.events.iter().filter(|e| e.issue.as_deref() == Some(id)).map(|e| (e.at, vec![event(e, width)])).collect();
    if let Some(j) = shot.journal(id) {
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
    } else if let Some((at, text)) = last_words(shot, id) {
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

fn draw_bottom(f: &mut Frame, news: Rect, keys: Rect, shot: &Shot, ui: &Ui, row: Option<&list::Row>) {
    let current = match row {
        Some(list::Row::Task { id, .. }) => Some(id.as_str()),
        _ => None,
    };
    if ui.finding {
        f.render_widget(Line::from(" Поиск по ID и заголовку · Enter — оставить, Esc — сбросить").dim(), news);
        f.render_widget(Line::from(vec![" / ".fg(WARN), ui.view.find.clone().into(), "▏".fg(WARN)]), keys);
        return;
    }
    if let Some((issue, text)) = &ui.input {
        let hint = format!(" Ответ на вопрос {issue} · Enter — отправить, Esc — отмена, PgUp PgDn — листать вопрос");
        f.render_widget(Line::from(hint).dim(), news);
        // Видно конец набранного: там курсор.
        let room = usize::from(keys.width).saturating_sub(4);
        let tail: String = text.chars().skip(text.chars().count().saturating_sub(room)).collect();
        f.render_widget(Line::from(vec![" › ".fg(WARN), tail.into(), "▏".fg(WARN)]), keys);
        return;
    }
    if let Some((issues, name)) = &ui.naming {
        let hint = ui.flash.clone().unwrap_or_else(|| words::group_ask(issues));
        f.render_widget(Line::from(format!(" {hint}")).dim(), news);
        f.render_widget(Line::from(vec![" › ".fg(WARN), name.clone().into(), "▏".fg(WARN)]), keys);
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
    // Предел недели первым: только его человек может поднять.
    let mut delays: Vec<&Delay> = shot.delays().iter().collect();
    delays.sort_by_key(|d| !matches!(d.why, Reason::WeekLimit { .. }));
    let delays = delays.into_iter().map(words::delayed_news);
    let said: Vec<String> = stands.into_iter().chain(delays).collect();
    let stands = (!said.is_empty()).then(|| said.join(" · "));
    // Причина остановки важнее: по ней человек знает, чего от него ждут.
    let stands = match stands {
        Some(why) if shot.outdated => Some(format!("{why} · {}", words::OUTDATED_MARK)),
        None => shot.outdated.then(|| capital(words::OUTDATED)),
        why => why,
    };
    let news_text = ui.flash.clone().or_else(|| shot.troubles.values().next().cloned()).or(stands);
    let text = cut_words(&news_text.unwrap_or_default(), usize::from(news.width).saturating_sub(2));
    f.render_widget(Line::from(format!(" {text}")).fg(WARN), news);

    // Только то, что сейчас сработает; для задачи человека — что делать ему.
    let close =
        current.filter(|id| shot.group(id) == Group::Yours).map(|id| format!("сделайте и закройте: bd close {id}"));
    let hint = |name: &str, what: &str| format!("{} {what}", shot.key(name));
    let mut hints = Vec::new();
    // Отмеченное первым: в узком окне обрезается конец строки.
    if !ui.marked.is_empty() {
        hints.extend([words::marked(ui.marked.len()), "Пробел отметить".into(), "Esc снять".into()]);
        hints.push(hint("group", "в группу"));
        if shot.queue.is_none() {
            hints.push(hint("start", "начать очередь на них"));
        }
    }
    hints.extend(close);
    if let Some(id) = current {
        hints.extend(ask(shot, id).map(|()| hint("answer", "ответить")));
        let opens = if shot.opens_tab() {
            "сессия вкладкой"
        } else {
            "открыть сессию (назад — Ctrl+Z)"
        };
        hints.extend(open(shot, id).map(|_| hint("open", opens)));
        hints.extend(retry(shot, id).map(|_| hint("retry", "вернуть в работу")));
        hints.extend(check(shot, id).map(|_| hint("check", "проверить как есть")));
        let gone = shot.group(id) == Group::Dropped;
        let what = if gone { "вернуть в очередь" } else { "убрать" };
        hints.extend(drop_or_return(shot, id).map(|_| hint("drop", what)));
    }
    let paused = |a| if a == Action::Pause { "пауза" } else { "продолжить очередь" };
    hints.extend(pause(shot).map(|a| hint("pause", paused(a))));
    hints.extend(["↑↓ выбор", "→← раскрыть"].map(str::to_owned));
    if ui.marked.is_empty() && row.is_some_and(|r| markable(shot, r).is_ok()) {
        hints.extend(["Пробел отметить".to_owned(), hint("group", "в группу")]);
    }
    if shot.queue.is_none() && ui.marked.is_empty() {
        hints.push(hint("start", "начать очередь"));
    }
    hints.push(hint("search", "поиск"));
    hints.push(hint("closed", if ui.view.closed { "скрыть закрытые" } else { "закрытые" }));
    hints.push(hint("ready", if ui.view.ready { "все" } else { "только готовые" }));
    hints.push(hint("groups", if ui.view.groups { "по спекам" } else { "по группам" }));
    if let Some(id) = row.and_then(named_task) {
        let what = |back| if back { "вернуть из отложенных" } else { "отложить" };
        hints.extend(deferral(shot, id).map(|back| hint("defer", what(back))));
        if plain_id(id) {
            hints.push(hint("copy", "скопировать ID"));
        }
    }
    hints.extend(["PgUp PgDn текст", "Tab настройки", "q выход"].map(str::to_owned));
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

/// Как `cut`, но по словам; слово длиннее строки всё равно режется.
fn cut_words(text: &str, room: usize) -> String {
    let short = cut(text, room);
    let whole = clean(text).replace('\n', " ");
    if short == whole {
        return short;
    }
    let head: String = whole.chars().take(room).collect();
    match head.rsplit_once(' ') {
        Some((words, _)) if !words.trim().is_empty() => format!("{}…", words.trim_end()),
        _ => short,
    }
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
