//! Экран в терминале: сверху метка, нужен ли человек, и ход очереди, слева список, справа выбранная
//! задача, внизу клавиши и лимит недели. Две вкладки: задачи и настройки.
//!
//! `Shot` — снимок всего, что видно. Рисование и клавиши зависят только от него, поэтому
//! проверяются без терминала. Очередью экран не управляет: он просит о действии, а выполняет
//! его `ui` — поручением на доске.

mod attached;
mod found;
mod kanban;
mod road;
pub(crate) use road::{Kind, lanes};

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style, Stylize};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, BorderType, List, ListItem, ListState, Paragraph, Wrap};

use crate::board::{Delay, Event, Plan, Reason, Run};
use crate::claude::{self, Agent};
use crate::config;
use crate::digest::Past;
use crate::engine::{Parked, Pause, Queue, Raise, State, Why};
use crate::finish::Flaw;
use crate::forecast::Usual;
use crate::forest::{Forest, Hold, Set, Target};
use crate::found::{Entry, Finding, Image};
use crate::group;
use crate::how::How;
use crate::journal::{Call, Journal, Paid, Spend};
use crate::keys;
use crate::list::{self, By, Column, Filter, Fold, Mark, Shelf, group_of};
use crate::model::{HUMAN_LABEL, Issue, Status};
use crate::pace::{Limits, SLACK, Span as Window_};
use crate::page;
use crate::prefs::{self, Prefs};
use crate::rate::{self, Level};
use crate::report::Report;
use crate::settings::{self, Layer, Origin, Value};
use crate::spans::{self, Sleep};
use crate::summary::Typical;
use crate::tasks;
use crate::theme::{self, BAD, HEAD, INK, OK, PALE, PAPER, WARN, WORK};
use crate::words;

pub use attached::Attached;
pub use found::Review;

/// Сколько строк слов агента показывать в ленте. Последние слова видны почти целиком.
const TEXT_LINES: usize = 6;
const LAST_LINES: usize = 80;

/// Ширина времени в ленте: под ним текст не пишется.
const TIME: usize = 7;

/// Сколько последних шагов сессии показывать.
const STEPS: usize = 200;

/// Сколько записей хода видно в карточке рядом со списком.
const LATEST: usize = 5;

const PAGE: u16 = 10;

/// Шире строки карточки не бывают: длиннее глаз теряет начало следующей.
const READABLE: u16 = 100;

/// Всё, что видно сейчас.
#[derive(Default)]
pub struct Shot {
    /// Имя проекта: его папка.
    pub project: String,
    /// Умеет ли терминал экрана открыть вкладку.
    pub tabs: bool,
    /// Рисует ли терминал экрана закругления сам.
    pub draws_round: bool,
    /// С какого времени очередь на паузе или стоит.
    pub stood: Option<Timestamp>,
    pub now: Timestamp,
    /// Начало сегодняшнего дня.
    pub today: Timestamp,
    pub queue: Option<Queue>,
    /// Подъёмы забытой очереди: следующая их унаследует.
    pub raised: BTreeMap<String, Raise>,
    /// [`crate::board::Board::dropped`].
    pub dropped: BTreeSet<String>,
    /// [`crate::board::Board::chain`].
    pub chain: bool,
    /// [`crate::board::Board::plan`].
    pub plan: Option<Plan>,
    /// [`crate::board::Board::base`].
    pub base: Option<Option<String>>,
    /// Что ждёт слова человека перед слиянием.
    pub landing: Option<crate::digest::Landing>,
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
    /// Когда её вели в последний раз.
    pub seen: Option<Timestamp>,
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
    /// Кончившиеся паузы и остановки очереди.
    pub pauses: Vec<Sleep>,
    /// Отметки задач очереди: что с задачей было и с какого времени.
    pub marks: HashMap<String, Vec<spans::Mark>>,
    /// Этапы конца идущего эпика или группы, см. [`spans::stages`].
    pub stages: Vec<(Timestamp, Option<spans::Stage>)>,
    /// Что не прочиталось: откуда и почему.
    pub troubles: BTreeMap<&'static str, String>,
    /// Сколько приёмочных проверок у задачи.
    pub checks: HashMap<String, usize>,
    /// Последний отчёт каждой задачи очереди.
    pub reports: HashMap<String, Report>,
    /// Итог последней очереди с доски.
    pub past: Option<Past>,
    /// Критерий, по которому не проходит задача, — там, где он один: его можно убрать.
    pub unmet: BTreeMap<String, String>,
    /// Сколько обычно стоят влитые задачи каждой сложности.
    pub typical: Vec<Typical>,
    /// Сколько занимало прошлое: из этого считается прогноз.
    pub usual: Usual,
    /// Комментарии задачи, выбранной в списке.
    pub comments: Option<(String, Vec<String>)>,
    /// Какую задачу смотрят в списке: её комментарии и читать.
    pub looking: Option<String>,
    /// Сколько находок ждёт разбора.
    pub found: usize,
    /// Сами находки: черновик показывает их текст.
    pub notes: Vec<Finding>,
    /// Черновик последнего разбора.
    pub draft: Vec<Entry>,
    /// Разбор идёт в фоне, этот экран его начал или нет.
    pub sorting: bool,
    /// Этот экран запустил разбор и ещё не дождался: замок тот берёт не сразу.
    pub sent: bool,
}

/// Поле находки. Набранное переживает `Esc`: `n` показывает его снова.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Jot {
    pub open: bool,
    pub text: String,
    /// Сколько записано с этого экрана.
    pub saved: usize,
    /// Приложенные снимки; в тексте это `[снимок 1]`, `[снимок 2]`.
    pub shots: Vec<Image>,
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
    /// Отдать нажатое агенту в окошке.
    Type {
        key: KeyEvent,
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
    /// Отдать не прошедшую проверку задачу модели сильнее.
    Stronger {
        issue: String,
    },
    /// Убрать критерий, по которому задача не проходит.
    Unmet {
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
    /// Вернуть отложенную и начать очередь на ней.
    UndeferRun {
        issue: String,
    },
    /// Закрыть сделанное человеком дело, как `bd close`.
    Close {
        issue: String,
    },
    /// Записать находку, как `bdvr found`.
    Found {
        text: String,
        shots: Vec<Image>,
    },
    /// Сделать набранное срочным багом сразу, без разбора.
    Fix {
        text: String,
        shots: Vec<Image>,
    },
    /// Разобрать находки в фоне, как `bdvr found --sort`.
    Sort,
    /// Записать правку пункта черновика.
    Draft {
        number: usize,
        entry: Entry,
    },
    /// Завести задачи из пунктов черновика в группу `found` и начать на ней очередь.
    Take {
        numbers: Vec<usize>,
    },
    /// Приложить к находке картинку из буфера обмена.
    Picture,
    /// Положить ID в буфер обмена.
    Copy {
        issue: String,
    },
    /// Положить в буфер обмена команду, что открывает сессию в другом терминале.
    CopyCommand {
        session: String,
    },
    /// Запомнить вид: `ui.view` в файле человека.
    View {
        by: By,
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

    /// Отметки задачи; у очереди, что никто не ведёт, время после последнего раза не в счёт.
    pub(crate) fn marks(&self, id: &str) -> Vec<spans::Mark> {
        let mut marks = self.marks.get(id).cloned().unwrap_or_default();
        if let Some(seen) = self.seen.filter(|_| !self.running) {
            spans::left(&mut marks, seen);
        }
        marks
    }

    fn title(&self, id: &str) -> &str {
        self.issue(id).map(|x| x.title.as_str()).unwrap_or_default()
    }

    fn parked(&self, issue: &str) -> Option<&Parked> {
        self.queue.as_ref()?.parked(issue)
    }

    /// То, по чему `list` уточняет слова о задачах.
    pub(crate) fn known(&self) -> list::Known<'_> {
        list::Known {
            queue: self.queue.as_ref(),
            running: self.running,
            agents: &self.agents,
            journals: &self.journals,
            delays: self.delays(),
            sleeps: &self.sleeps,
            now: self.now,
        }
    }

    /// Живая сессия задачи в списке Claude Code.
    fn agent(&self, issue: &str) -> Option<&Agent> {
        self.known().agent(issue)
    }

    fn journal(&self, issue: &str) -> Option<&Journal> {
        self.known().journal(issue)
    }

    /// Откроется ли сессия новой вкладкой.
    pub fn opens_tab(&self) -> bool {
        self.tabs && self.setting("ui.open").text() == Some("tab")
    }

    /// Откроется ли сессия окошком в самом экране.
    pub fn opens_inside(&self) -> bool {
        self.setting("ui.open").text() == Some("inside")
    }

    /// Рисовать ли закругления: `ui.round`.
    pub fn round(&self) -> bool {
        match self.setting("ui.round").text() {
            Some("on") => true,
            Some("off") => false,
            _ => self.draws_round,
        }
    }

    /// Сколько задач очереди в каждой доле полоски, в порядке `PARTS`: готово, не прошло, ждёт вас,
    /// идёт, впереди. Убранных из очереди и личных дел, что ещё открыты, среди них нет.
    pub(crate) fn progress(&self) -> [usize; 5] {
        let mut out = [0; 5];
        let (Some(q), Some(forest), Some(set)) = (&self.queue, &self.forest, self.set()) else { return out };
        for row in set.0.iter().filter(|r| !q.dropped.contains(&r.id)) {
            let Some(is) = forest.get(&row.id) else { continue };
            let part = if row.closed || q.done.contains(&row.id) {
                0
            } else if is.labels.iter().any(|l| l == HUMAN_LABEL) {
                continue;
            } else {
                match list::mark(forest, Some(q), &self.agents, is) {
                    Mark::Yours if q.parked(&row.id).is_some_and(|p| failed(&p.why)) => 1,
                    Mark::Yours => 2,
                    Mark::Works => 3,
                    _ => 4,
                }
            };
            out[part] += 1;
        }
        out
    }

    /// Клавиша действия `keys.<name>`: своя или по умолчанию.
    pub fn key(&self, name: &str) -> char {
        keys::of(&self.files, name)
    }

    /// Действующее значение настройки из файлов человека и проекта.
    pub fn setting(&self, key: &str) -> Value {
        settings::find(key).map_or(Value::Unset, |e| settings::resolve(e, &self.files).0)
    }

    /// Задачи очереди, а без неё — всего проекта.
    pub(crate) fn set(&self) -> Option<Set> {
        let target = self.queue.as_ref().map_or(&Target::Project, |q| &q.target);
        let order = self.queue.as_ref().map_or(&[][..], |q| &q.order);
        Some(self.forest.as_ref()?.set(target)?.ordered(order))
    }

    /// Строки списка; пока задачи не прочитаны, их нет.
    fn list(&self, view: &Fold) -> Vec<list::Row> {
        let Some(forest) = &self.forest else { return Vec::new() };
        let known = self.known();
        let mut rows =
            list::rows(forest, known.queue, known.agents, view, |id, mark, said| known.closer(id, mark, said));
        if self.queue.is_none() && self.past.is_some() && !view.filtering() {
            rows.insert(0, list::Row::Past);
        }
        rows
    }

    /// Строки канбана: см. [`list::board`].
    fn board(&self, view: &Fold) -> Vec<list::Row> {
        let Some(forest) = &self.forest else { return Vec::new() };
        let known = self.known();
        let set = self.set().filter(|_| self.queue.is_some());
        let set: Option<HashSet<String>> = set.map(|s| s.0.into_iter().map(|r| r.id).collect());
        let queued = |id: &str| set.as_ref().is_none_or(|set| set.contains(id));
        let finished = |is: &Issue| {
            self.queue.as_ref().is_some_and(|q| {
                q.done.contains(&is.id) || (queued(&is.id) && is.closed_at.is_some_and(|at| at >= q.started))
            })
        };
        let checking = |id: &str| self.checking(id);
        let stages = list::Stages { queued: &queued, finished: &finished, checking: &checking };
        let closer = |id: &str, mark, said: &str| known.closer(id, mark, said);
        list::board(forest, known.queue, known.agents, view, closer, stages)
    }

    /// Задачу ведёт уже не агент: идут проверки или слияние.
    /// См. [`road::step`].
    pub(crate) fn step(&self, id: &str) -> Option<u8> {
        road::step(self, id)
    }

    pub(crate) fn checking(&self, id: &str) -> bool {
        // Прерванная очередь оставляет и отметку проверок, и сданную работу, но их никто не ведёт.
        if !self.running {
            return false;
        }
        let phase = self.marks(id).last().map(|m| m.phase);
        let checks = |p| matches!(p, spans::Phase::Checks | spans::Phase::Accept | spans::Phase::Merge);
        phase.is_some_and(checks) || self.known().handed(id)
    }

    fn sign(&self, id: &str) -> Span<'static> {
        let mark = |f: &Forest| Some(list::mark(f, self.queue.as_ref(), &self.agents, f.get(id)?));
        self.forest.as_ref().and_then(mark).map(sign).unwrap_or_default()
    }

    /// Очередь идёт и по этой задаче: в списке весь проект, а она может идти по одному эпику или группе.
    fn queued(&self, id: &str) -> bool {
        self.queue.is_some() && self.set().is_some_and(|s| s.0.iter().any(|r| r.id == id))
    }

    /// Убрана из этой очереди или из кончившейся. Из вторых ту, что эта очередь берёт или ведёт, не считают.
    fn removed(&self, id: &str) -> bool {
        let takes = |q: &Queue| self.forest.as_ref().is_some_and(|f| q.takes(id, f));
        self.queue.as_ref().is_some_and(|q| q.dropped.contains(id))
            || (self.dropped.contains(id) && !self.queue.as_ref().is_some_and(takes))
    }

    fn delay(&self, id: &str) -> Option<&Delay> {
        self.known().delay(id)
    }

    /// Сколько назад агент задачи писал в журнал; сон компьютера не в счёт.
    fn quiet(&self, id: &str) -> Option<SignedDuration> {
        self.known().quiet(id)
    }

    /// Занятый агент, который молчит, а работу не сдал.
    fn silent(&self, id: &str) -> Option<SignedDuration> {
        self.known().silent(id)
    }

    /// Задачу ведёт или уже сделала эта очередь: о ней есть сессия, события и вопросы.
    fn led(&self, id: &str) -> bool {
        self.queue.as_ref().is_some_and(|q| q.has(id))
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
        if self.removed(id) {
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

/// Задача не вопрос задала, а не прошла: сама и после ответа не вернётся.
fn failed(why: &Why) -> bool {
    !why.waits() && !matches!(why, Why::HasSession | Why::NoAccess)
}

/// Задача вернётся сама: от человека ничего не нужно.
fn returns(why: &Why) -> bool {
    why.returns()
}

/// `Ui::selected`, когда выбрана вся очередь: строка с её названием над списком.
const QUEUE_ROW: &str = "queue:";

/// Что выбрано и набрано на экране.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Ui {
    /// ID выбранной строки списка.
    pub selected: Option<String>,
    /// Под какой шапкой она выбрана: задача с двумя метками групп стоит под обеими.
    pub under: String,
    /// Ответ, который набирают, и на какую задачу.
    pub input: Option<(String, String)>,
    /// На сколько строк карточка отмотана от своего начала.
    pub back: u16,
    /// Дальше чего мотать некуда при нынешнем размере окна. `back` этим не срезается: окно вернут, и
    /// карточка встанет туда же.
    pub most: Option<u16>,
    /// Итог последнего действия.
    pub flash: Option<String>,
    pub tab: Tab,
    /// Как смотреть на список.
    pub view: Fold,
    /// Набирают, что искать в списке.
    pub finding: bool,
    /// О чём спросило первое нажатие: то же действие вторым нажатием выполнится.
    pub confirm: Option<String>,
    /// Отмеченные задачи в порядке отметки: по первой назовётся группа запуска.
    pub marked: Vec<String>,
    /// Имя группы, которое набирают, и для каких задач.
    pub naming: Option<(Vec<String>, String)>,
    pub jot: Jot,
    /// Открытый черновик разбора.
    pub review: Option<Review>,
    /// Открыт полный список клавиш.
    pub help: bool,
    /// С какой строки виден список клавиш, не уместившийся в окне.
    pub help_from: u16,
    /// Карточка на весь экран: рядом со списком на узком терминале её не прочесть.
    pub whole: bool,
    pub prefs: Prefs,
    /// Ширина окна при последней отрисовке; 0 — ещё не рисовали.
    pub width: u16,
    /// Есть ли очередь, чью строку можно выбрать: по последнему снимку.
    pub queued: bool,
    /// Сессия, открытая окошком.
    pub attached: Option<Attached>,
}

impl Ui {
    /// `opened`, когда доска ещё не читана: сперва кладёт в снимок файлы настроек.
    pub fn at_launch(shot: &mut Shot, home: &Path, project: &Path) -> Self {
        (shot.files, shot.skipped) = config::layers(home, project);
        Self::opened(shot)
    }

    /// Экран, открытый с тем видом, что выбирали в прошлый раз: `ui.view`.
    pub fn opened(shot: &Shot) -> Self {
        let by = By::named(shot.setting("ui.view").text().unwrap_or_default());
        Self { view: Fold { by, ..Fold::default() }, ..Self::default() }
    }

    /// Окно слишком узкое для канбана.
    fn narrow(&self) -> bool {
        self.width != 0 && self.width < STACKED
    }

    /// Видны колонки, а не список: у бэклога их нет, а в узком окне остаётся список.
    fn board(&self) -> bool {
        let beside = self.attached.is_some() && self.width >= BESIDE;
        self.view.by == By::Board && self.view.filter != Filter::Backlog && !self.narrow() && !beside
    }

    /// Строки списка: выбранную и отмеченные задачи свёртка не прячет.
    fn rows(&self, shot: &Shot) -> Vec<list::Row> {
        let mut view = self.view.clone();
        view.keep = self.selected.iter().chain(&self.marked).cloned().collect();
        if self.board() { shot.board(&view) } else { shot.list(&view) }
    }

    /// Где в них выбранная; пропавшую заменяет первая задача, которой нужен человек, или просто первая.
    fn at(&self, rows: &[list::Row]) -> Option<usize> {
        if self.selected.as_deref() == Some(QUEUE_ROW) && self.queued {
            return None;
        }
        let same = |r: &list::Row| Some(r.key().0) == self.selected.as_deref();
        let at = rows.iter().position(|r| same(r) && r.key().1 == self.under);
        at.or_else(|| rows.iter().position(same))
            .or_else(|| rows.iter().position(|r| matches!(r, list::Row::Task { mark: Mark::Yours, .. })))
            .or_else(|| rows.iter().position(|r| *r == list::Row::Past))
            .or_else(|| rows.iter().position(|r| matches!(r, list::Row::Task { .. })))
            .or((!rows.is_empty()).then_some(0))
    }

    fn on_queue(&self) -> bool {
        self.queued && self.selected.as_deref() == Some(QUEUE_ROW)
    }

    /// Вверх отсюда — строка очереди: выше нет ни задачи, ни свёрнутой шапки.
    fn tops(&self, rows: &[list::Row], at: usize) -> bool {
        let open = |r: &list::Row| matches!(r, list::Row::Part { open: true, .. } | list::Row::Spec { open: true, .. });
        let column = |r: &list::Row| Column::of(r.key().1);
        match rows.get(at) {
            Some(here @ list::Row::Task { .. }) if self.board() => {
                !rows[..at].iter().any(|r| matches!(r, list::Row::Task { .. }) && column(r) == column(here))
            }
            Some(list::Row::Task { .. }) => rows[..at].iter().all(open),
            _ => at == 0,
        }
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

    /// Строка — та самая задача, чью карточку читают. Её могли удалить или спрятать отбором.
    fn reads(&self, row: Option<&list::Row>) -> bool {
        matches!(row, Some(row @ (list::Row::Task { .. } | list::Row::Past)) if self.selected.as_deref() == Some(row.key().0))
    }

    /// Соседняя строка; у карточки на весь экран — соседняя задача, мимо шапок.
    fn step(&self, rows: &[list::Row], at: usize, down: bool) -> usize {
        let column = |i: usize| Column::of(rows[i].key().1);
        let stop = |i: &usize| {
            (!self.whole || matches!(rows[*i], list::Row::Task { .. })) && (!self.board() || column(*i) == column(at))
        };
        let next = if down { (at + 1..rows.len()).find(stop) } else { (0..at).rev().find(stop) };
        next.unwrap_or(at)
    }

    /// Соседняя непустая колонка канбана: карточка на той же высоте, а нет такой — последняя.
    fn across(&mut self, rows: &[list::Row], at: usize, right: bool) {
        let inside = |column: Column| (0..rows.len()).filter(move |&i| Column::of(rows[i].key().1) == Some(column));
        let Some(column) = rows.get(at).and_then(|r| Column::of(r.key().1)) else { return };
        let height = inside(column).position(|i| i == at).unwrap_or_default();
        let here = Column::ALL.iter().position(|c| *c == column).unwrap_or_default();
        let mut next: Vec<Column> =
            if right { Column::ALL[here + 1..].into() } else { Column::ALL[..here].iter().rev().copied().collect() };
        next.retain(|&c| inside(c).next().is_some());
        let to = next.first().and_then(|&c| inside(c).take(height + 1).last());
        if let Some(to) = to {
            self.go(rows, to);
        }
    }

    fn go(&mut self, rows: &[list::Row], to: usize) {
        self.pick(rows, to.min(rows.len().saturating_sub(1)));
        self.back = 0;
    }

    /// Находка записана: поле пустое и ждёт следующую.
    pub fn saved(&mut self) {
        self.jot.text.clear();
        self.jot.shots.clear();
        self.jot.saved += 1;
    }

    pub fn add_shot(&mut self, image: Image) {
        self.jot.shots.push(image);
        if self.jot.text.chars().last().is_some_and(|c| !c.is_whitespace()) {
            self.jot.text.push(' ');
        }
        self.jot.text.push_str(&words::shot_mark(self.jot.shots.len()));
    }

    /// Вставка из буфера: в поле ответа — целиком, одной строкой; вне полей — ничего.
    pub fn paste(&mut self, pasted: &str) {
        if self.jot.open {
            self.flash = None;
            if let Some(files) = crate::found::dropped(pasted) {
                for file in files {
                    match crate::found::open(&file) {
                        Ok(image) => self.add_shot(image),
                        Err(e) => self.flash = Some(format!("{e:#}")),
                    }
                }
                return;
            }
            // Переводы строк остаются: секрет вырезается построчно, и склеенная находка пропала бы вся.
            self.jot.text.push_str(&pasted.replace("\r\n", "\n").replace('\r', "\n"));
        } else if let Some((_, text)) = self.input.as_mut() {
            text.push_str(&pasted.split_whitespace().collect::<Vec<_>>().join(" "));
        } else if let Some((_, name)) = self.naming.as_mut() {
            name.push_str(pasted.trim());
        } else if let Some(text) = self.review.as_mut().and_then(|r| r.title.as_mut()) {
            text.push_str(&pasted.split_whitespace().collect::<Vec<_>>().join(" "));
        } else if let Some(text) = self.prefs.typing() {
            text.push_str(pasted.trim());
        }
    }

    /// Разбирает клавишу списка и настроек; окошко сессии — в `attached`.
    fn on_list(&mut self, key: KeyEvent, shot: &Shot) -> Option<Action> {
        self.queued = shot.queue.is_some();
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        if control {
            if self.jot.open && matches!(key.code, KeyCode::Char('v' | 'м')) {
                self.flash = None;
                return Some(Action::Picture);
            }
            if self.jot.open && matches!(key.code, KeyCode::Char('s' | 'ы')) {
                self.flash = None;
                let jot = &self.jot;
                let written = !jot.text.trim().is_empty() || !jot.shots.is_empty();
                return written.then(|| Action::Fix { text: jot.text.clone(), shots: jot.shots.clone() });
            }
            return matches!(key.code, KeyCode::Char('c' | 'с')).then_some(Action::Quit);
        }
        if self.help {
            self.help =
                !matches!(key.code, KeyCode::Esc | KeyCode::Enter | KeyCode::Tab | KeyCode::Char('?' | 'q' | 'й'));
            self.help_from = match key.code {
                KeyCode::Up => self.help_from.saturating_sub(1),
                KeyCode::Down => self.help_from.saturating_add(1),
                KeyCode::PageUp => self.help_from.saturating_sub(HELP_PAGE),
                KeyCode::PageDown => self.help_from.saturating_add(HELP_PAGE),
                _ => self.help_from,
            };
            // Со списка клавиш идут и менять их.
            if key.code != KeyCode::Tab {
                return None;
            }
        }
        self.prune(shot);
        let busy = self.input.is_some()
            || self.naming.is_some()
            || self.jot.open
            || self.finding
            || self.review.as_ref().is_some_and(|r| r.title.is_some())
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
        if self.review.is_some() {
            return self.reviewing(key, shot);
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
        // Пока пишут ответ, вопрос можно листать.
        match key.code {
            KeyCode::PageUp => self.back = self.back.min(self.most.unwrap_or(u16::MAX)).saturating_sub(PAGE),
            KeyCode::PageDown => {
                let end = self.most.unwrap_or(u16::MAX).max(self.back);
                self.back = self.back.saturating_add(PAGE).min(end);
            }
            _ if self.input.is_some() => return self.typed(key),
            _ if self.naming.is_some() => return self.named(key),
            _ if self.jot.open => return self.jotted(key),
            _ => {}
        }
        // Клавиша могла прийти раньше перерисовки: человек ещё читает карточку, а под курсором уже другая
        // задача.
        if self.whole && !self.on_queue() && !self.reads(row.as_ref()) {
            self.whole = false;
            return None;
        }
        let code = keys::pressed(&shot.files, key.code);
        let confirm = self.confirm.take();
        self.flash = None;
        // Выбор держится за задачу, а не за место: очередь переставляет и сворачивает строки.
        // У строки очереди места в списке нет: клавиши задач по ней ничего не находят.
        let at = at.unwrap_or(if self.on_queue() { usize::MAX } else { 0 });
        self.pick(&rows, at);
        // Отбор и вид меняют список: его надо видеть.
        self.whole &= !matches!(code, KeyCode::Char('/' | 'z' | 'g' | 'v' | 'f' | 'F'));
        if self.on_queue() {
            match code {
                KeyCode::Up | KeyCode::Char('k') => return None,
                KeyCode::Down | KeyCode::Char('j') if !self.whole => {
                    self.go(&rows, 0);
                    return None;
                }
                KeyCode::Down | KeyCode::Char('j') => return None,
                KeyCode::Right | KeyCode::Enter | KeyCode::Char('l') => {
                    self.whole = true;
                    return None;
                }
                KeyCode::Left | KeyCode::Char('h') => {
                    self.whole = false;
                    return None;
                }
                _ => {}
            }
        }
        match code {
            // «Нет» на вопрос первого нажатия, а не выход.
            KeyCode::Esc if confirm.is_some() => {}
            KeyCode::Esc if self.whole => self.whole = false,
            KeyCode::Esc if self.attached.as_ref().is_some_and(|a| !a.area.is_empty()) => self.attached = None,
            KeyCode::Esc if !self.marked.is_empty() => self.marked.clear(),
            KeyCode::Esc if !self.view.find.is_empty() => self.view.find.clear(),
            KeyCode::Char('q') | KeyCode::Esc => return Some(Action::Quit),
            KeyCode::Down | KeyCode::Char('j') => self.go(&rows, self.step(&rows, at, true)),
            KeyCode::Up | KeyCode::Char('k') if self.queued && !self.whole && self.tops(&rows, at) => {
                (self.selected, self.under, self.back) = (Some(QUEUE_ROW.into()), String::new(), 0);
            }
            KeyCode::Up | KeyCode::Char('k') => self.go(&rows, self.step(&rows, at, false)),
            KeyCode::Char('/') => self.finding = true,
            KeyCode::Char('?') => (self.help, self.help_from) = (true, 0),
            KeyCode::Char(c @ ('f' | 'F')) => self.sift(shot, self.view.filter.turn(c == 'F')),
            // Второе нажатие возвращает ко всем.
            KeyCode::Char(c @ ('g' | 'z')) => {
                let wanted = if c == 'g' { Filter::Ready } else { Filter::Done };
                self.sift(shot, if self.view.filter == wanted { Filter::All } else { wanted });
            }
            KeyCode::Char('v') => {
                let mut by = self.view.by.next();
                if by == By::Board && self.narrow() {
                    self.flash = Some(words::BOARD_NARROW.into());
                    by = by.next();
                }
                (self.view.by, self.back) = (by, 0);
                return Some(Action::View { by });
            }
            KeyCode::Char('p') => return self.asked(pause(shot)),
            KeyCode::Char('n') => self.jot.open = true,
            KeyCode::Char('N') => return self.sort_or_review(shot, confirm),
            KeyCode::Enter if task.is_some() => return self.main(shot, task?, confirm),
            KeyCode::Right | KeyCode::Char('l') if self.board() && !self.whole => self.across(&rows, at, true),
            KeyCode::Left | KeyCode::Char('h') if self.board() && !self.whole => self.across(&rows, at, false),
            KeyCode::Right | KeyCode::Enter | KeyCode::Left | KeyCode::Char('l' | 'h') => {
                self.fold(code, &rows, at);
            }
            KeyCode::Char(' ') => self.mark(shot, &rows, at),
            KeyCode::Char('t') => self.group(shot, row?),
            KeyCode::Char('s') if !self.marked.is_empty() => return self.start_marked(shot, confirm),
            KeyCode::Char('s') => return self.start(shot, row?, confirm),
            KeyCode::Char('b') => return self.defer(shot, &row?, confirm),
            KeyCode::Char('U') => return self.unmet(shot, task?, confirm),
            KeyCode::Char('y') => return self.copy(&row?),
            KeyCode::Char('O') if shot.opens_inside() => self.expand(),
            KeyCode::Char(c) => {
                let id = task?;
                let act = match c {
                    'a' => match ask(shot, id) {
                        Ok(()) => return self.write(id),
                        Err(e) => Err(e.into()),
                    },
                    'o' => open(shot, id),
                    'Y' => match shot.agent(id) {
                        Some(agent) => Ok(Action::CopyCommand { session: agent.id.clone() }),
                        None => Err(words::NO_COMMAND.into()),
                    },
                    'r' => retry(shot, id),
                    'c' => check(shot, id),
                    'E' => match stronger(shot, id) {
                        Some(_) => Ok(Action::Stronger { issue: id.to_owned() }),
                        None => Err(words::NO_STRONGER.into()),
                    },
                    'x' => drop_or_return(shot, id),
                    '1'..='4' => {
                        let option = options(shot, id).get(c as usize - '1' as usize)?;
                        Ok(Action::Answer { issue: id.to_owned(), text: option.clone() })
                    }
                    _ => return None,
                };
                return self.asked(act);
            }
            _ => {}
        }
        None
    }

    /// Другой фильтр — другой список: курсор встаёт в нём заново.
    fn sift(&mut self, shot: &Shot, filter: Filter) {
        (self.view.filter, self.back) = (filter, 0);
        // Выбранную сделанную «Все» удержали бы на виду и после ухода из «Готово».
        let done = |id: &String| shot.forest.as_ref().and_then(|f| f.get(id)).is_some_and(Issue::closed);
        if self.selected.as_ref().is_some_and(done) {
            self.selected = None;
        }
    }

    /// Открывает поле ответа.
    fn write(&mut self, id: &str) -> Option<Action> {
        self.input = Some((id.to_owned(), String::new()));
        self.back = 0;
        None
    }

    /// `Enter` на задаче. Что нельзя отменить, первое нажатие только называет.
    fn main(&mut self, shot: &Shot, id: &str, confirm: Option<String>) -> Option<Action> {
        let (act, asks) = match main_deed(shot, id) {
            Err(e) => {
                self.flash = Some(e.into_owned());
                return None;
            }
            Ok(Main { deed: Deed::Write, .. }) => return self.write(id),
            Ok(Main { deed: Deed::Now(act), .. }) => return Some(act),
            Ok(Main { deed: Deed::Twice(act, asks), .. }) => (act, asks),
        };
        // Вопрос помнит всё действие: пока человек думал, агент мог предложить другой ответ.
        let asked = format!("enter {act:?}");
        if confirm.as_ref() == Some(&asked) {
            return Some(act);
        }
        (self.flash, self.confirm) = (Some(words::enter_again(&asks)), Some(asked));
        None
    }

    /// Стрелки и `Enter`: раскрыть раздел, свернуть, открыть карточку, выйти к шапке.
    fn fold(&mut self, code: KeyCode, rows: &[list::Row], at: usize) {
        let Some(row) = rows.get(at) else { return };
        let out = matches!(code, KeyCode::Left | KeyCode::Char('h'));
        if self.view.filtering() && !matches!(row, list::Row::Task { .. }) && (out || code == KeyCode::Enter) {
            return;
        }
        let flip = |set: &mut HashSet<String>, under: &String| {
            if !set.remove(under) {
                set.insert(under.clone());
            }
        };
        let turns = |open: bool| code == KeyCode::Enter || open == out;
        match row {
            list::Row::Task { .. } | list::Row::Past if self.whole || !out => self.whole = !out,
            list::Row::Part { open, .. } | list::Row::Spec { open, .. } if turns(*open) => {
                self.view.specs.insert(row.key().0.to_owned(), !open);
            }
            list::Row::More { under, open, .. } if turns(*open) => flip(&mut self.view.more, under),
            _ if out => {
                let head = rows.iter().position(|r| r.head() && r.key().0 == row.key().1);
                if let Some(head) = head.filter(|&head| head != at) {
                    self.go(rows, head);
                }
            }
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
                self.go(rows, self.step(rows, at, true));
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

    /// Текст остаётся в поле, пока не записан: отказ доски его не теряет.
    fn jotted(&mut self, key: KeyEvent) -> Option<Action> {
        self.flash = None;
        match key.code {
            KeyCode::Esc => self.jot.open = false,
            KeyCode::Backspace => {
                // Пометка снимка стирается целиком и уносит снимок: иначе он остался бы приложен незаметно.
                let mark = words::shot_mark(self.jot.shots.len());
                match self.jot.text.strip_suffix(&mark).filter(|_| !self.jot.shots.is_empty()) {
                    Some(before) => {
                        self.jot.text.truncate(before.len());
                        self.jot.shots.pop();
                    }
                    None => drop(self.jot.text.pop()),
                }
            }
            KeyCode::Char(c) => self.jot.text.push(c),
            KeyCode::Enter if !self.jot.text.trim().is_empty() || !self.jot.shots.is_empty() => {
                return Some(Action::Found { text: self.jot.text.clone(), shots: self.jot.shots.clone() });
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
            _ => {
                self.flash = Some(words::START_NOT_A_TASK.into());
                return None;
            }
        };
        if deferral(shot, &id) == Ok(true) {
            return self.start_deferred(shot, id, confirm);
        }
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

    /// `s` в бэклоге: вернуть и начать одним делом, тоже вторым нажатием.
    fn start_deferred(&mut self, shot: &Shot, id: String, confirm: Option<String>) -> Option<Action> {
        if let Err(e) = back_and_run(shot, &id) {
            self.flash = Some(e);
            return None;
        }
        let asked = format!("back {id}");
        if confirm.as_ref() == Some(&asked) {
            return Some(Action::UndeferRun { issue: id });
        }
        self.flash = Some(words::back_start_ask(&id, shot.key("start")));
        self.confirm = Some(asked);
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

    /// Убранный критерий назад не вернуть: только вторым нажатием.
    fn unmet(&mut self, shot: &Shot, id: &str, confirm: Option<String>) -> Option<Action> {
        let Some(what) = shot.unmet.get(id) else {
            self.flash = Some(words::NO_CRITERION.into());
            return None;
        };
        let asked = format!("unmet {id}");
        if confirm.as_ref() == Some(&asked) {
            return Some(Action::Unmet { issue: id.to_owned() });
        }
        self.flash = Some(words::key_again(shot.key("unmet"), &words::unmet_ask(id, what)));
        self.confirm = Some(asked);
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
fn yours() -> &'static str {
    tasks::said(
        "задача для вас: сделайте её и закройте командой bd close",
        "задача для вас: сделайте её и закройте командой bdvr task close",
    )
}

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
        Some(Why::Plan { left, .. }) if *left > 0 => Ok(()),
        Some(Why::Plan { .. }) => Err(words::PLAN_LIMIT),
        _ => Err("эта задача ни о чём не спрашивает"),
    }
}

fn open(shot: &Shot, id: &str) -> Asked {
    let agent = shot.agent(id).ok_or(Cow::Borrowed("открыть нечего: у задачи сейчас нет работающей сессии"))?;
    Ok(Action::Open { session: agent.id.clone() })
}

fn retry(shot: &Shot, id: &str) -> Asked {
    if shot.group(id) == Group::Yours {
        return Err(yours().into());
    }
    match shot.parked(id).map(|p| &p.why) {
        Some(Why::Question { .. }) => Err(format!("задача ждёт ответа: клавиша {}", shot.key("answer")).into()),
        Some(Why::Mine { .. }) => Err(words::RETRY_MINE.into()),
        Some(why) if !returns(why) => Ok(Action::Retry { issue: id.to_owned() }),
        _ => Err("возвращать нечего: задача не отложена".into()),
    }
}

fn check(shot: &Shot, id: &str) -> Asked {
    match shot.parked(id).map(|p| &p.why) {
        Some(Why::Question { .. } | Why::Ended | Why::Cost { .. } | Why::Mine { .. }) => {
            Ok(Action::Check { issue: id.to_owned() })
        }
        _ => Err("проверять нечего: задача не ждёт ни ответа, ни решения".into()),
    }
}

/// На какую модель человек может поднять задачу, что не прошла проверку. `None` — нечего отдавать,
/// сильнее нет или модель он назвал сам.
pub(crate) fn stronger(shot: &Shot, id: &str) -> Option<Level> {
    let parked = shot.parked(id)?;
    let Why::Check { flaw, .. } = &parked.why else { return None };
    let is = shot.forest.as_ref()?.get(id)?;
    let raised = shot.queue.as_ref()?.raised(id);
    let how = shot.how.as_ref().unwrap_or(&shot.settled);
    let asked = rate::pinned(is, rate::MODEL_PIN).filter(|_| raised.is_none()).or(how.model.as_deref());
    let model = how.picks.chosen(asked, Level::of(is).max(raised), ran(shot, id).unwrap_or(""))?;
    let may = flaw.for_agent() && parked.session.is_some();
    rate::next(model, raised).filter(|_| may)
}

/// Сколько токенов обычно уходит на задачу такой сложности.
pub(crate) fn usual_tokens(shot: &Shot, id: &str) -> Option<u64> {
    let level = shot.forest.as_ref().and_then(|f| f.get(id)).and_then(Level::of)?;
    shot.typical.iter().find(|t| t.level == level)?.tokens
}

fn drop_or_return(shot: &Shot, id: &str) -> Asked {
    let removed = shot.removed(id);
    if shot.queue.is_none() && !removed {
        return Err("очереди нет: убирать неоткуда".into());
    }
    if shot.group(id) == Group::Done {
        return Err("задача уже сделана".into());
    }
    if shot.queue.as_ref().and_then(|q| q.job(id)).is_some_and(|j| !j.stopped) {
        return Err("её сейчас делает агент".into());
    }
    if !(shot.led(id) || removed || shot.queued(id)) {
        return Err("эта задача не из этой очереди".into());
    }
    Ok(Action::Drop { issue: id.to_owned() })
}

/// Задача или эпик строки: не раздел, не группа, не «Без этапа» и не свёртка.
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
    } else if issue.held() && issue.splitting() {
        Err(words::defer_splitting(id))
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

/// Отложенную эпиком без задач начинать нечем.
fn childless_epic(forest: &Forest, id: &str) -> bool {
    forest.get(id).is_some_and(|x| x.issue_type == "epic") && !forest.has_children(id)
}

/// Отказы `s` в бэклоге называются до того, как задачу вернут.
fn back_and_run(shot: &Shot, id: &str) -> Result<(), String> {
    let forest = shot.forest.as_ref().ok_or(NOT_READ)?;
    if childless_epic(forest, id) {
        return Err(words::split_first(id));
    }
    if shot.queue.is_some() {
        return Err(BUSY.into());
    }
    let waits = forest.waits_for(id);
    if let Some(first) = waits.first() {
        return Err(format!("{id} {}: очереди здесь нечего делать", words::waits_for(first, waits.len() - 1)));
    }
    // Есть ли что начинать, `run` спросит о задаче, уже возвращённой в работу.
    let back = forest.issues().cloned().map(|mut x| {
        if x.id == id {
            x.status = Status::Open;
        }
        x
    });
    startable(shot, &Forest::new(back.collect()), id)
}

/// Можно ли начать очередь на строке: другой очереди нет, и в ней есть что делать.
fn run(shot: &Shot, id: &str) -> Result<(), String> {
    if shot.queue.is_some() {
        return Err(BUSY.into());
    }
    startable(shot, shot.forest.as_ref().ok_or(NOT_READ)?, id)
}

/// Есть ли в строке, что взять очереди.
fn startable(shot: &Shot, forest: &Forest, id: &str) -> Result<(), String> {
    let (target, name) = match group_of(id) {
        Some("") => return Err("это не группа: запустите задачу или эпик".into()),
        Some(name) => (Target::Group(name.to_owned()), format!("группе {name}")),
        None if id.is_empty() => return Err(words::START_NOT_A_TASK.into()),
        None => {
            match forest.hold(id) {
                Some(Hold::Container) | None => {}
                Some(h) => return Err(format!("{id} {}: очереди здесь нечего делать", words::hold(&h))),
            }
            (Target::Epic(id.to_owned()), id.to_owned())
        }
    };
    // Дела человека в наборе тоже «готовы», но очередь их не берёт.
    let takes = |id: &str| forest.get(id).is_some_and(|x| !x.labels.iter().any(|l| l == HUMAN_LABEL));
    match forest.set(&target) {
        Some(set) if set.0.iter().any(|r| r.ready && takes(&r.id)) => Ok(()),
        _ => Err(format!("в {name} нет готовых задач: {} покажет только готовые", shot.key("ready"))),
    }
}

pub fn draw(f: &mut Frame, shot: &Shot, ui: &mut Ui) {
    paint(f, shot, ui);
    theme::paint(f.buffer_mut(), shot.setting("ui.theme").text().unwrap_or_default(), shot.round());
}

/// С такой ширины список и карточка стоят рядом.
const BESIDE: u16 = 110;
/// С такой карточка ещё стоит под списком, а уже — открывается вместо него.
const STACKED: u16 = 70;
/// Меньше этого — одна строка о состоянии.
const LEAST: (u16, u16) = (40, 10);
/// Ниже этих высот пропадают полоска очереди и строка над ней.
const BAR_FROM: u16 = 16;
const COUNTED_FROM: u16 = 13;

/// Где карточка задачи.
#[derive(Clone, Copy, PartialEq)]
enum Card {
    Right,
    Under,
    /// Вместо списка: по `→`.
    Over,
}

/// Заданные человеком `ui.card` и `ui.list_width` важнее ширины окна.
fn placed(width: u16, shot: &Shot) -> Card {
    let named = settings::find("ui.card").is_ok_and(|e| settings::resolve(e, &shot.files).1 != Origin::Default);
    if shot.setting("ui.card").text() == Some("bottom") {
        Card::Under
    } else if named || shot.setting("ui.list_width").int().is_some() || width >= BESIDE {
        Card::Right
    } else if width >= STACKED {
        Card::Under
    } else {
        Card::Over
    }
}

/// Список и карточка задачи: рядом или друг под другом. Пока ширину не задали, списку рядом — три пятых,
/// а карточке не больше, чем нужно читаемой строке.
fn split(area: Rect, shot: &Shot, card: Card) -> [Rect; 2] {
    if card == Card::Under {
        return Layout::vertical([Constraint::Percentage(40), Constraint::Fill(1)]).areas(area);
    }
    let percent = shot.setting("ui.list_width").int().and_then(|n| u16::try_from(n).ok());
    let side = |p| u16::try_from(u32::from(area.width) * u32::from(p) / 100).unwrap_or(area.width);
    let auto = || side(60).max(area.width.saturating_sub(READABLE + 2));
    Layout::horizontal([Constraint::Length(percent.map_or_else(auto, side)), Constraint::Fill(1)]).areas(area)
}

fn paint(f: &mut Frame, shot: &Shot, ui: &mut Ui) {
    ui.prune(shot);
    ui.width = f.area().width;
    ui.queued = shot.queue.is_some();
    if let Some(a) = ui.attached.as_mut() {
        a.area = Rect::default();
    }
    if ui.covered(f.area().height) {
        return attached::draw(f, f.area(), shot, ui);
    }
    let width = usize::from(f.area().width);
    if f.area().width < LEAST.0 || f.area().height < LEAST.1 {
        return draw_tiny(f, shot);
    }
    let news = news(shot, ui, width);
    // Пустая строка сообщений отдана списку; настройкам она нужна всегда.
    let said = ui.tab == Tab::Settings || news.is_some();
    let top_lines = header(shot, width, f.area().height, ui.tab == Tab::Tasks && ui.on_queue());
    // Строка фильтров видна всегда, пока виден список задач.
    if found::live(shot).is_empty() {
        ui.review = None;
    }
    let chips = u16::from(ui.tab == Tab::Tasks && !ui.help && ui.review.is_none());
    let [top, chips_at, main, news_at, keys] = Layout::vertical([
        Constraint::Length(u16::try_from(top_lines.len()).unwrap_or(1)),
        Constraint::Length(chips),
        Constraint::Fill(1),
        Constraint::Length(u16::from(said)),
        Constraint::Length(1),
    ])
    .areas(f.area());
    f.render_widget(Text::from(top_lines), top);
    if ui.tab == Tab::Settings {
        prefs::draw(f, [main, news_at, keys], shot, &ui.prefs, ui.flash.as_deref());
        return;
    }
    if ui.help {
        let scrolls = draw_keys(f, main, shot, &mut ui.help_from);
        let mut closes = words::HELP_CLOSES.to_owned();
        if scrolls || closes.chars().count() > width {
            closes = words::HELP_CLOSES_SHORT.to_owned() + if scrolls { words::HELP_SCROLLS } else { "" };
        }
        f.render_widget(Line::from(closes).dim(), keys);
        return;
    }
    if ui.review.is_some() {
        found::draw(f, main, shot, ui);
        if let Some(news) = news {
            f.render_widget(news, news_at);
        }
        f.render_widget(keys_line(shot, ui, None, width), keys);
        return;
    }
    f.render_widget(filter_line(shot, ui.view.filter, width), chips_at);
    let rows = ui.rows(shot);
    let at = ui.at(&rows);
    let row = at.map(|i| &rows[i]);
    // Задача могла исчезнуть, пока её читали: тогда снова виден список, а не карточка соседней.
    ui.whole &= ui.on_queue() || ui.reads(row);
    if shot.forest.is_none() {
        draw_empty(f, main, "Читаю задачи…");
    // Отвечают, видя вопрос: где список вместо карточки, на время ответа наоборот.
    } else if ui.whole && !ui.typing() || (placed(f.area().width, shot) == Card::Over && ui.input.is_some()) {
        draw_card(f, main, shot, ui, row);
    } else if ui.attached.is_some() && ui.input.is_none() && f.area().width >= BESIDE && (ui.typing() || !ui.whole) {
        let [side, body] = split(main, shot, Card::Right);
        draw_list(f, side, shot, ui, &rows, at);
        attached::draw(f, body, shot, ui);
    } else if ui.board() {
        let [columns, body] = Layout::vertical([Constraint::Fill(3), Constraint::Fill(2)]).areas(main);
        kanban::draw(f, columns, shot, ui, &rows, at);
        draw_card(f, body, shot, ui, row);
    } else if placed(f.area().width, shot) == Card::Over {
        draw_list(f, main, shot, ui, &rows, at);
    } else {
        let [side, body] = split(main, shot, placed(f.area().width, shot));
        draw_list(f, side, shot, ui, &rows, at);
        draw_card(f, body, shot, ui, row);
    }
    if let Some(news) = news {
        f.render_widget(news, news_at);
    }
    f.render_widget(keys_line(shot, ui, row, width), keys);
}

/// Уже этого в строке фильтров только выбранный.
const CHIPS_FROM: usize = 90;

/// Фильтры с числами. Выбранный в скобках: его видно и без цвета.
fn filter_line(shot: &Shot, chosen: Filter, width: usize) -> Line<'static> {
    let Some(forest) = &shot.forest else { return Line::default() };
    let counts = list::chips(forest, shot.queue.as_ref(), &shot.agents);
    let key = shot.key("filter").to_string();
    let mut line = Line::from(" ");
    let mut short = Line::default();
    for (filter, count) in Filter::EVERY.into_iter().zip(counts) {
        let said = format!("{} {count}", words::chip(filter));
        if filter == chosen {
            short = Line::from(vec![" ".into(), said.clone().bold(), format!(" · {key}").dim()]);
            line.push_span(format!("( {said} )").bold());
        } else {
            line.push_span(format!(" {said} ").dim());
        }
    }
    if width < CHIPS_FROM || line.width() > width {
        return short;
    }
    push_right(&mut line, Line::from(vec![key.bold(), format!(" {}", words::FILTER_HINT).dim()]), width);
    line
}

/// Окно, в котором не уместить даже список: нужен ли человек и где, а иначе что с очередью.
fn draw_tiny(f: &mut Frame, shot: &Shot) {
    let parts = shot.progress();
    let (done, all) = (parts[0], parts.iter().sum());
    let said = if shot.forest.is_none() {
        "Читаю задачи…".to_owned()
    } else {
        let [_, badge, _] = badge(shot, done, all);
        let mut said = badge.content.into_owned();
        let rows = shot.list(&Fold::default());
        let mut yours = rows.iter().filter_map(|r| match r {
            list::Row::Task { number, mark: Mark::Yours, .. } => Some(number),
            _ => None,
        });
        if let (true, Some(number), None) = (said == words::badge_needs(1), yours.next(), yours.next()) {
            said = format!("{said}: {number}");
        }
        let mut rest = said.chars();
        rest.next().into_iter().flat_map(char::to_lowercase).chain(rest).collect()
    };
    f.render_widget(Line::from(cut_words(&said, usize::from(f.area().width))), f.area());
}

/// Верх экрана: метка «нужен ли человек» с проектом, название очереди со счётом и расходом всей
/// очереди, под ними полоска готового.
fn header(shot: &Shot, width: usize, height: u16, chosen: bool) -> Vec<Line<'static>> {
    let parts = shot.progress();
    let (done, all) = (parts[0], parts.iter().sum());
    let mut first = Line::from(" ");
    first.extend(badge(shot, done, all));
    let (key, drafted) = (shot.key("found").to_ascii_uppercase(), found::live(shot).len());
    let waiting = if shot.sorting {
        Some(words::SORTING.to_owned())
    } else if drafted > 0 {
        Some(words::found_sorted(drafted, key))
    } else {
        (shot.found > 0).then(|| words::found_waiting(shot.found, key))
    };
    if let Some(said) = waiting.filter(|said| first.width() + GAP.len() + said.chars().count() < width) {
        first.push_span(GAP);
        first.push_span(said.fg(WARN));
    }
    let room = width.saturating_sub(first.width() + GAP.len() + 1);
    push_right(&mut first, Line::from(cut_words(&cut(&shot.project, 30), room).bold()), width);
    let mut out = vec![first];
    if height < COUNTED_FROM {
        return out;
    }
    let Some(q) = &shot.queue else {
        let counts = shot.forest.as_ref().map(|f| list::counts(f, None, &shot.agents));
        let ready = counts.into_iter().flatten().find(|(mark, _)| *mark == Mark::Ready).map_or(0, |(_, n)| n);
        let said = shot.forest.as_ref().map(|_| format!(" {}", words::ready_to_start(ready)));
        out.push(said.map_or_else(Line::default, Line::from));
        return out;
    };
    let mut line = queue_line(shot, q, (done, all), width);
    if chosen {
        // Знак вместо отступа: выбор виден и без цвета.
        line.spans[0].content = line.spans[0].content.replacen(' ', "▸", 1).into();
        line = line.reversed().bold();
    }
    out.push(line);
    if height >= BAR_FROM && all > 0 {
        out.push(bar(parts, width));
    }
    out
}

/// «Очередь X · 5 из 10 готово», справа расход всей очереди. Тесно — сокращается название, потом
/// пропадают слова «вся очередь», потом и сам расход.
fn queue_line(shot: &Shot, q: &Queue, (done, all): (usize, usize), width: usize) -> Line<'static> {
    let title = queue_title(shot, q);
    let count = if all > 0 { format!(" · {}", words::done_of(done, all)) } else { String::new() };
    let (spend, time) = shot.spent();
    let spent = format!("{} · {} токенов", words::lasted(time), words::tokens(spend.tokens()));
    let whole = words::whole_queue(&spent);
    let fixed = Line::from(format!(" {} {count}", words::QUEUE)).width();
    let title_width = Line::from(title).width();
    let beside = width.saturating_sub(fixed + Line::from(whole.as_str()).width() + 3);
    let room = if beside >= title_width.min(SCRAP) { beside } else { width.saturating_sub(fixed + 1) };
    let mut said = format!(" {}", words::QUEUE);
    if !title.is_empty() {
        said = format!("{said} {}", cut_words(title, room));
    }
    let mut line = Line::from(said + &count);
    let before = line.width();
    push_right(&mut line, Line::from(whole).dim(), width);
    if line.width() == before {
        push_right(&mut line, Line::from(spent).dim(), width);
    }
    line
}

/// Доли полоски: знак и цвет. Знаки разные, чтобы доли читались и без цвета.
const PARTS: [(&str, Style); 5] = [
    ("█", Style::new().fg(OK)),
    ("✗", Style::new().fg(BAD)),
    ("◆", Style::new().fg(WARN)),
    ("▓", Style::new().fg(WORK)),
    ("░", Style::new().add_modifier(Modifier::DIM)),
];

/// Полоска во всю ширину, доли по числу задач. Непустая доля — хотя бы один знак; что прибавило или
/// отняло округление, берёт на себя самая длинная.
fn bar(parts: [usize; 5], width: usize) -> Line<'static> {
    let room = width.saturating_sub(2);
    let all: usize = parts.iter().sum();
    let mut cells = parts.map(|n| if n > 0 { (n * room / all).max(1) } else { 0 });
    let longest = (0..cells.len()).max_by_key(|i| cells[*i]).unwrap_or_default();
    cells[longest] = room.saturating_sub(cells.iter().sum::<usize>() - cells[longest]);
    let mut line = Line::from(" ");
    line.extend(PARTS.iter().zip(cells).map(|((sign, style), n)| Span::styled(sign.repeat(n), *style)));
    line
}

/// Дописывает `right` к правому краю; не помещается — не дописывает.
fn push_right(line: &mut Line<'static>, right: Line<'static>, width: usize) {
    if let Some(gap) = width.checked_sub(line.width() + right.width() + 1).filter(|gap| *gap >= 2) {
        line.push_span(" ".repeat(gap));
        line.extend(right.spans);
    }
}

/// Нужен человек важнее, чем «идёт» и «стоит».
fn badge(shot: &Shot, done: usize, all: usize) -> [Span<'static>; 3] {
    let counts = shot.forest.as_ref().map(|f| list::counts(f, shot.queue.as_ref(), &shot.agents));
    let yours = counts.into_iter().flatten().find(|(mark, _)| *mark == Mark::Yours).map_or(0, |(_, n)| n);
    let pause = shot.queue.as_ref().and_then(|q| q.pause.as_ref());
    // Эти две паузы — вопрос человеку, а задачи, что его задаёт, в разделе «Нужно от вас» нет.
    let asks = yours + usize::from(matches!(pause, Some(Pause::Ask { .. } | Pause::Closed)));
    let (said, fill, ink) = match &shot.queue {
        _ if asks > 0 => (words::badge_needs(asks), WARN, INK),
        None => (words::BADGE_NO_QUEUE.into(), PALE, PAPER),
        // Раньше «Готово»: после последней задачи очередь ещё проверяет целое и может встать.
        Some(q) if !shot.running || (q.pause.is_some() && !q.moving()) => {
            let since = shot.stood.filter(|_| q.pause.is_some()).map(|at| shot.now.duration_since(at));
            (words::badge_stands(since), BAD, INK)
        }
        Some(_) if all > 0 && done == all => (words::badge_done(done, all), OK, INK),
        Some(q) if q.pause.is_some() => (words::BADGE_DRAINS.into(), PALE, PAPER),
        Some(_) => (words::BADGE_ALL_GOES.into(), OK, INK),
    };
    theme::pill(said, fill, ink, shot.round())
}

/// Главное действие задачи.
struct Main {
    deed: Deed,
    /// Подпись в карточке и короткая — внизу экрана.
    said: String,
    short: &'static str,
}

enum Deed {
    /// Открыть поле ответа.
    Write,
    Now(Action),
    /// После второго нажатия; рядом — что назовёт первое.
    Twice(Action, String),
}

/// Что сделает `Enter` на задаче; отказ говорит, почему ничего.
fn main_deed(shot: &Shot, id: &str) -> Result<Main, Cow<'static, str>> {
    let issue = || id.to_owned();
    if matches!(shot.parked(id).map(|p| &p.why), Some(Why::Question { .. })) {
        let Some(first) = options(shot, id).first() else {
            return Ok(Main { deed: Deed::Write, said: words::DEED_ANSWER.into(), short: "ответить" });
        };
        let act = Action::Answer { issue: issue(), text: first.clone() };
        let deed = Deed::Twice(act, words::answer_ask(id, first));
        return Ok(Main { deed, said: words::advised(first), short: "ответить" });
    }
    if matches!(shot.parked(id).map(|p| &p.why), Some(Why::Plan { .. })) {
        let deed = Deed::Twice(Action::Retry { issue: issue() }, words::code_ask(id));
        return Ok(Main { deed, said: words::DEED_CODE.into(), short: "писать код" });
    }
    if matches!(shot.parked(id).map(|p| &p.why), Some(Why::Mine { .. })) {
        let deed = Deed::Twice(Action::Check { issue: issue() }, words::hand_in_ask(id));
        return Ok(Main { deed, said: words::DEED_HAND_IN.into(), short: "сдать на проверку" });
    }
    match shot.group(id) {
        Group::Waits | Group::Works => {
            Ok(Main {
                deed: Deed::Now(open(shot, id)?), said: words::DEED_OPEN.into(), short: "открыть сессию"
            })
        }
        Group::Yours => {
            let deed = Deed::Twice(Action::Close { issue: issue() }, words::close_ask(id, shot.title(id)));
            Ok(Main { deed, said: words::DEED_CLOSE.into(), short: "закрыть" })
        }
        Group::Open if matches!(shot.forest.as_ref().and_then(|f| f.hold(id)), None | Some(Hold::Container)) => {
            run(shot, id)?;
            let deed = Deed::Twice(Action::Run { epic: issue() }, words::start_ask(id));
            Ok(Main { deed, said: words::DEED_START.into(), short: "начать очередь" })
        }
        Group::Dropped => {
            let deed = Deed::Twice(Action::Drop { issue: issue() }, words::back_ask(id));
            Ok(Main { deed, said: words::DEED_UNDROP.into(), short: "вернуть" })
        }
        Group::Open | Group::Done => {
            let forest = shot.forest.as_ref().ok_or(Cow::Borrowed(words::NO_DEED))?;
            match forest.hold(id) {
                Some(put_off @ Hold::Deferred(Some(_))) => Err(words::hold(&put_off).into()),
                Some(Hold::Deferred(None)) if childless_epic(forest, id) => Err(words::split_first(id).into()),
                Some(Hold::Deferred(None)) if deferral(shot, id) == Ok(true) => {
                    let deed = Deed::Twice(Action::Undefer { issue: issue() }, words::back_ask(id));
                    Ok(Main { deed, said: words::DEED_UNDEFER.into(), short: "вернуть" })
                }
                _ => Err(words::NO_DEED.into()),
            }
        }
    }
}

/// Что можно сделать с задачей: клавиша и подпись, первым — главное. На строке эпика (`task` нет)
/// `Enter` занят свёрткой.
fn deeds(shot: &Shot, id: &str, task: bool) -> Vec<(String, String)> {
    let main = if task { main_deed(shot, id).ok() } else { None };
    let writes = main.as_ref().is_some_and(|m| matches!(m.deed, Deed::Write));
    let mut out: Vec<(String, String)> = main.into_iter().map(|m| ("Enter".to_owned(), m.said)).collect();
    let offered = options(shot, id);
    out.extend(offered.iter().enumerate().skip(1).map(|(i, o)| ((i + 1).to_string(), o.clone())));
    let mut own = |name, what: &str| out.push((shot.key(name).to_string(), what.to_owned()));
    if ask(shot, id).is_ok() && !writes {
        own("answer", if offered.is_empty() { words::DEED_ANSWER } else { words::DEED_OWN_WORDS });
    }
    if shot.queue.as_ref().is_some_and(|q| q.pause == Some(Pause::Stopped) && q.job(id).is_some_and(|j| j.stopped)) {
        own("pause", words::DEED_GO_ON);
    }
    // Диалог открыт в самой сессии: возвращать задачу незачем.
    if let Some(why) = shot.parked(id).map(|p| &p.why).filter(|why| **why != Why::Dialog && retry(shot, id).is_ok()) {
        own("retry", if why.consent() { words::DEED_AGREE } else { words::DEED_RETRY });
        if check(shot, id).is_ok() {
            own("check", words::DEED_CHECK);
        }
    }
    if let Some(level) = stronger(shot, id) {
        own("stronger", &words::deed_stronger(level.model(), usual_tokens(shot, id)));
    }
    if let Some(what) = shot.unmet.get(id) {
        own("unmet", &words::deed_unmet(what));
    }
    if shot.group(id) == Group::Dropped {
        own("drop", words::DEED_UNDROP);
    } else if shot.forest.as_ref().and_then(|f| f.hold(id)) == Some(Hold::Deferred(None))
        && deferral(shot, id) == Ok(true)
    {
        own("defer", words::DEED_UNDEFER);
    }
    if !task && run(shot, id).is_ok() {
        own("start", words::DEED_START);
    }
    out
}

/// Клавиша меткой и подпись; длинная переносится под себя же.
fn button(shot: &Shot, key: &str, what: &str, width: usize) -> Vec<Line<'static>> {
    let pill = theme::pill(key.to_owned(), PALE, PAPER, shot.round());
    let indent = Span::raw(key).width() + 3;
    let mut out: Vec<Line> = wrap(&clean(what), width.saturating_sub(indent))
        .into_iter()
        .map(|l| Line::from(vec![" ".repeat(indent).into(), l.into()]))
        .collect();
    if let Some(first) = out.first_mut() {
        first.spans.splice(..1, pill.into_iter().chain([" ".into()]));
    }
    out
}

pub(crate) fn frame() -> Block<'static> {
    Block::bordered().border_type(BorderType::Rounded).border_style(Style::new().dim())
}

/// Знак отмеченной задачи в списке: стоит на месте её знака состояния.
const MARKED: &str = "▣";

/// Знак состояния: один и тот же в списке и в карточке.
fn sign(mark: Mark) -> Span<'static> {
    match mark {
        Mark::Yours => "●".fg(WARN),
        Mark::Works => "●".fg(WORK),
        Mark::Ready => "▶".fg(OK),
        Mark::Waits => "○".dim(),
        Mark::Own => "◇".into(),
        Mark::Later => "‖".dim(),
        Mark::Done => "✓".fg(OK),
    }
}

/// Самый длинный номер, под который отводится столбец: длиннее сдвигает только своё название.
const NUMBER: usize = 10;
/// С такого места под название и причину обрывок причины есть всегда, а уже — название важнее.
const ROOMY: usize = 50;
/// Короче обрывок причины уже ничего не говорит; обрывок этапа — короче `STAGE`.
const SCRAP: usize = 12;
const STAGE: usize = 26;

/// Ниже этого вторая строка под задачей в работе отняла бы место у самого списка.
const TALL: u16 = 30;

/// Строка задачи: знак, номер, название, справа — чего она ждёт или из какого этапа.
/// `named` — этап, названный строкой выше: второй раз его не пишут.
/// Где в строке кончается название, поместившееся целиком.
fn title_end(row: &list::Row, indent: usize, number_room: usize) -> usize {
    let list::Row::Task { number, title, depth, .. } = row else { return 0 };
    let wide = |s: &str| Span::raw(s).width();
    lead(indent, *depth) + wide(number).max(number_room) + 2 + wide(title)
}

/// Конец пути задачи вместе с отступом перед ним и перед пояснением.
const ROAD: usize = 2 + road::WIDE;

/// Помещается ли путь, не обрезая ни названия, ни обрывка причины.
fn road_fits(row: &list::Row, column: usize, room: usize) -> bool {
    let list::Row::Task { words, .. } = row else { return false };
    let kept = if words.is_empty() { 0 } else { Span::raw(words.as_str()).width().min(SCRAP) + 3 };
    column + ROAD + kept <= room
}

fn task_line(
    row: &list::Row,
    marked: bool,
    indent: usize,
    number_room: usize,
    room: usize,
    named: &mut String,
    road: Option<(usize, Vec<Span<'static>>)>,
) -> Line<'static> {
    let list::Row::Task { number, title, mark, words, stage, depth, .. } = row else { return Line::default() };
    let wide = |s: &str| Span::raw(s).width();
    let number = format!("{number}{}", " ".repeat(number_room.saturating_sub(wide(number))));
    let lead = lead(indent, *depth);
    let left = room.saturating_sub(lead + wide(&number) + 2);
    let kept = if words.is_empty() || left < ROOMY { 0 } else { (wide(words) + 1).min(SCRAP) + 1 };
    let title = cut_words(title, if road.is_some() { left } else { left.saturating_sub(kept) });
    // Путь стоит общим столбцом, пояснение — сразу за ним.
    let pad = road.as_ref().map_or(0, |(column, _)| column.saturating_sub(lead + wide(&number) + 2 + wide(&title)) + 2);
    let taken = if road.is_some() { pad + road::WIDE + 1 } else { 0 };
    let rest = left.saturating_sub(wide(&title) + taken + 2);
    let (note, least) = if words.is_empty() { (stage, STAGE) } else { (words, SCRAP) };
    let again = words.is_empty() && stage == named;
    let note = if !again && (wide(note) <= rest || rest >= least) { cut_words(note, rest) } else { String::new() };
    if words.is_empty() && !note.is_empty() {
        named.clone_from(stage);
    } else if stage != named {
        // Пустое место читалось бы как этап строки выше.
        named.clear();
    }
    let gap = match &road {
        Some(_) if note.is_empty() => String::new(),
        Some(_) => "   ".to_owned(),
        None => " ".repeat(left.saturating_sub(wide(&title) + wide(&note))),
    };
    let note = if words.is_empty() || *mark != Mark::Yours { note.dim() } else { note.fg(WARN) };
    let marked = marked.then(|| MARKED.fg(HEAD));
    // Под держащей знак «ждёт» повторил бы уголок.
    let mut spans = if *depth == 0 {
        vec![" ".repeat(indent).into(), marked.unwrap_or_else(|| sign(*mark)), " ".into()]
    } else {
        let step = " ".repeat(lead.saturating_sub(3));
        let corner = match marked {
            Some(marked) => vec!["╰".dim(), marked],
            None => vec!["╰─".dim()],
        };
        [vec![step.into()], corner, vec![" ".into()]].concat()
    };
    spans.push(format!("{number}  {title}").into());
    if let Some((_, road)) = road {
        spans.push(" ".repeat(pad).into());
        spans.extend(road);
    }
    spans.extend([gap.into(), note]);
    Line::from(spans)
}

/// Сколько занято до номера: отступ и знак, а под держащей — уголок на ступень глубже.
fn lead(indent: usize, depth: usize) -> usize {
    indent + if depth == 0 { 2 } else { 1 + 3 * depth }
}

/// Шапка этапа или группы: название важнее чисел, а число, которому не хватило места, пропадает целиком.
fn spec_line(title: &str, open: bool, counts: list::Counts, marked: bool, room: usize) -> Line<'static> {
    let counts = if open { Vec::new() } else { words::spec_counts(counts) };
    let all: usize = counts.iter().map(|c| c.chars().count()).sum();
    let left = room.saturating_sub(2);
    let title = cut_words(title, left.saturating_sub(all).max(left * 3 / 5));
    let mut rest = left.saturating_sub(title.chars().count());
    let fits = counts.into_iter().take_while(|c| {
        let fits = c.chars().count() <= rest;
        rest = rest.saturating_sub(c.chars().count());
        fits
    });
    let fold = if marked { MARKED.fg(HEAD) } else { fold(open).into() };
    Line::from(vec![fold, " ".into(), title.bold(), fits.collect::<String>().dim()])
}

fn fold(open: bool) -> &'static str {
    if open { "▾" } else { "▸" }
}

/// Заголовок раздела: сколько в нём и причина, если у всех она одна.
fn part_line(mark: Mark, count: usize, open: bool, why: &str, room: usize) -> Line<'static> {
    let name = words::part(mark);
    let name = match mark {
        Mark::Yours => name.fg(WARN).bold(),
        Mark::Works => name.fg(WORK).bold(),
        Mark::Ready => name.fg(OK).bold(),
        _ => name.bold(),
    };
    // Раскрытый раздел — обычный вид, стрелка нужна свёрнутому.
    let mut line = Line::from(if open { vec![name] } else { vec![fold(open).into(), " ".into(), name] });
    line.push_span(format!(" · {count}"));
    if !why.is_empty() {
        let why = cut_words(why, room.saturating_sub(line.width() + 3));
        line.push_span(format!(" — {why}").dim());
    }
    line
}

fn draw_list(f: &mut Frame, area: Rect, shot: &Shot, ui: &Ui, rows: &[list::Row], at: Option<usize>) {
    // Рамка с двух сторон, столбец курсора и правый край закруглённой строки.
    let room = usize::from(area.width).saturating_sub(3 + usize::from(shot.round()));
    let numbers = rows.iter().filter_map(|r| match r {
        list::Row::Task { number, .. } => Some(Span::raw(number.as_str()).width()),
        _ => None,
    });
    let number_room = numbers.filter(|n| *n <= NUMBER).max().unwrap_or(0);
    let heading = |r: &list::Row| matches!(r, list::Row::Part { .. } | list::Row::Shelf(_));
    let parts = rows.iter().filter(|r| heading(r)).count();
    // Что сейчас делает агент задачи в работе, а в бэклоге — что с эпиком.
    let tall = f.area().height >= TALL;
    let shelved = ui.view.filter == Filter::Backlog;
    let latest: Vec<Option<&str>> = rows
        .iter()
        .map(|row| match row {
            list::Row::Task { id, depth, .. } if shelved => epic_note(shot, id, *depth),
            list::Row::Task { id, mark: Mark::Works, .. } if tall => {
                shot.journal(id).map(Journal::latest).filter(|said| !said.is_empty())
            }
            _ => None,
        })
        .collect();
    // Пустая строка между разделами — только пока из-за неё не приходится листать.
    let lines = rows.len() + latest.iter().flatten().count();
    let apart = lines + parts.saturating_sub(1) <= usize::from(area.height).saturating_sub(2);
    // Бэклог стоит одинаково во всех видах.
    // Канбан, не уместившийся в окно, виден списком по состоянию.
    let by = if ui.view.by == By::Board { By::State } else { ui.view.by };
    let flat = shelved || by == By::State;
    let mut items = Vec::new();
    let mut chosen = None;
    let mut named = String::new();
    let indent = if flat { 0 } else { 2 };
    let mut roads: Vec<Option<(usize, Vec<Span>)>> = rows
        .iter()
        .map(|row| {
            let list::Row::Task { id, .. } = row else { return None };
            let end = title_end(row, indent, number_room);
            road::path(shot, id).filter(|_| road_fits(row, end, room)).map(|path| (end, path))
        })
        .collect();
    let column = roads.iter().flatten().map(|(end, _)| *end).max().unwrap_or(0);
    for (row, road) in rows.iter().zip(&mut roads) {
        // Длинному пояснению общий столбец тесен: путь встаёт сразу за названием.
        if let Some((end, _)) = road.as_mut().filter(|_| road_fits(row, column, room)) {
            *end = column;
        }
    }
    for (i, (row, road)) in rows.iter().zip(roads).enumerate() {
        if apart && i > 0 && heading(row) {
            items.push(ListItem::new(""));
        }
        if at == Some(i) {
            chosen = Some(items.len());
        }
        if !matches!(row, list::Row::Task { .. }) {
            named.clear();
        }
        let line = match row {
            list::Row::Past => Line::from(words::PAST_QUEUE.bold()),
            list::Row::Shelf(shelf) => Line::from(words::shelf(*shelf).bold()),
            list::Row::Part { mark, count, open, why } => part_line(*mark, *count, *open, why, room),
            list::Row::Spec { id, title, open, counts } => {
                spec_line(title, *open, *counts, ui.marked.contains(id), room)
            }
            list::Row::Task { id, .. } => {
                task_line(row, ui.marked.contains(id), indent, number_room, room, &mut named, road)
            }
            list::Row::More { count, open, .. } => {
                Line::from(format!("  {} {}", fold(*open), words::more_count(*count))).dim()
            }
        };
        let mut item = vec![line];
        if let (Some(said), list::Row::Task { number, depth, .. }) = (latest[i], row) {
            // Вровень с названием.
            let number = Span::raw(number.as_str()).width().max(number_room);
            let lead = lead(indent, *depth) + number + 2;
            let said = cut_words(said, room.saturating_sub(lead));
            item.push(Line::from(format!("{}{said}", " ".repeat(lead))).dim());
        }
        items.push(ListItem::new(item));
    }
    let view = &ui.view;
    let name = if shelved { words::chip(Filter::Backlog) } else { words::view(by) };
    let mut title = format!(" {name} ");
    if !view.find.is_empty() {
        title.push_str(&format!("· «{}» ", cut(&view.find, 20)));
    }
    let title = cut_words(title.trim(), usize::from(area.width).saturating_sub(4));
    let block = frame().title(format!(" {title} "));
    if rows.is_empty() {
        return f.render_widget(Paragraph::new(nothing(view)).wrap(Wrap { trim: false }).block(block), area);
    }
    let list = theme::chosen(List::new(items).block(block));
    f.render_stateful_widget(list, area, &mut ListState::default().with_selected(chosen));
}

/// Что сказать вместо пустого списка.
fn nothing(view: &Fold) -> &'static str {
    match view.filter {
        _ if !view.find.is_empty() => "Ничего не найдено.",
        Filter::All => "Открытых задач нет.",
        _ => words::FILTER_EMPTY,
    }
}

/// Вторая строка отложенного эпика. Стоящему под тем, кого он ждёт, сказать нечего.
fn epic_note(shot: &Shot, id: &str, depth: usize) -> Option<&'static str> {
    let forest = shot.forest.as_ref()?;
    forest.get(id).filter(|x| x.issue_type == "epic")?;
    if !forest.has_children(id) {
        return Some(words::SPLIT_FIRST);
    }
    let work = |inside: &&str| forest.is_task(inside) && forest.get(inside).is_some_and(|x| !x.closed());
    (depth == 0 && forest.waits_for(id).is_empty() && forest.inside(id).iter().any(work)).then_some(words::EPIC_FREE)
}

fn draw_card(f: &mut Frame, area: Rect, shot: &Shot, ui: &mut Ui, row: Option<&list::Row>) {
    let Some(forest) = &shot.forest else { return };
    if let Some(q) = shot.queue.as_ref().filter(|_| ui.on_queue()) {
        return draw_queue(f, area, shot, ui, q);
    }
    let Some(row) = row else {
        return draw_empty(f, area, nothing(&ui.view));
    };
    if *row == list::Row::Past {
        return draw_past(f, area, shot, ui);
    }
    // У «сделано» и «ещё» своей карточки нет: видна их шапка.
    let id = match row {
        list::Row::Task { id, .. } => id.as_str(),
        _ => row.key().1,
    };
    // Строка «раньше N» канбана: своей задачи у неё нет.
    if let Some(column) = Column::of(id) {
        let block = frame().title(format!(" {} ", words::column(column)));
        let width = usize::from(block.inner(area).width.min(READABLE));
        let lines: Vec<Line> = wrap(words::BOARD_EARLIER, width).into_iter().map(Line::from).collect();
        return f.render_widget(Paragraph::new(lines).block(block), area);
    }
    let part = Mark::ALL.into_iter().find(|mark| mark.id() == id);
    let group = group_of(id);
    let shelf = Shelf::ALL.into_iter().find(|shelf| shelf.id() == id);
    let title = match (part, group) {
        _ if shelf.is_some() => shelf.map_or("", words::shelf),
        (Some(mark), _) => words::part(mark),
        (_, Some(name)) => group_title(name),
        _ if id.is_empty() => words::NO_SPEC,
        _ => id,
    };
    let block = frame().title(format!(" {} ", cut_words(title, usize::from(area.width).saturating_sub(4))));
    let inside = block.inner(area);
    f.render_widget(block, area);
    let width = usize::from(inside.width.min(READABLE));
    let groups = if group.is_some() { forest.groups() } else { Vec::new() };
    let lines = match (part, group) {
        _ if shelf.is_some() => wrap(shelf.map_or("", words::shelf_help), width).into_iter().map(Line::from).collect(),
        (Some(mark), _) => wrap(words::part_help(mark), width).into_iter().map(Line::from).collect(),
        (_, Some(name)) => about_group(shot, forest, name, group_tasks(&groups, name), width),
        _ if id.is_empty() => {
            let loose = forest.listed().into_iter().filter(|id| forest.spec(id).is_none());
            let empty = forest.empty_epics().into_iter().filter(|id| forest.spec(id) == Some(id));
            let loose: Vec<&str> = loose.chain(empty).collect();
            about_group(shot, forest, "", &loose, width)
        }
        _ => {
            // Пустой эпик стоит строкой задачи, а клавиши и карточка у него эпика.
            let epic = forest.get(id).is_some_and(|x| x.issue_type == "epic");
            let task = matches!(row, list::Row::Task { .. }) && !epic;
            about(shot, forest, id, width, task, ui.whole)
        }
    };
    let most = (lines.len() as u16).saturating_sub(inside.height);
    ui.most = Some(most);
    f.render_widget(Paragraph::new(lines).scroll((ui.back.min(most), 0)), inside);
}

/// Название очереди: эпика, группы или всего проекта.
fn queue_title<'a>(shot: &'a Shot, q: &'a Queue) -> &'a str {
    match &q.target {
        Target::Epic(id) => shot.title(id),
        Target::Group(name) => name,
        Target::Project => "",
    }
}

/// Карточка всей очереди: шкала времени и последние события.
fn draw_queue(f: &mut Frame, area: Rect, shot: &Shot, ui: &mut Ui, q: &Queue) {
    let title = format!("{} {}", words::QUEUE, queue_title(shot, q));
    let title = cut_words(title.trim(), usize::from(area.width).saturating_sub(4));
    let block = frame().title(format!(" {title} "));
    let inside = block.inner(area);
    f.render_widget(block, area);
    let width = usize::from(inside.width.min(READABLE));
    let mut lines = road::scale(shot, q, width);
    let events = road::latest(shot, q, width);
    if !lines.is_empty() && !events.is_empty() {
        lines.push(Line::default());
    }
    lines.extend(events);
    let most = (lines.len() as u16).saturating_sub(inside.height);
    ui.most = Some(most);
    f.render_widget(Paragraph::new(lines).scroll((ui.back.min(most), 0)), inside);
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
fn about_group(shot: &Shot, forest: &Forest, name: &str, tasks: &[&str], width: usize) -> Vec<Line<'static>> {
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
            shot.sign(id),
            format!(" {id}").into(),
            format!(" {}", cut_words(title, width.saturating_sub(id.chars().count() + 4))).dim(),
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

/// Карточка «Итог очереди».
fn draw_past(f: &mut Frame, area: Rect, shot: &Shot, ui: &mut Ui) {
    let Some(past) = &shot.past else { return };
    let block = frame().title(format!(" {} ", words::PAST_QUEUE));
    let inside = block.inner(area);
    f.render_widget(block, area);
    let width = usize::from(inside.width.min(READABLE));
    let folded = |text: &str, indent: usize| {
        let lines = wrap(&clean(text), width.saturating_sub(indent));
        lines.into_iter().map(move |l| Line::from(format!("{}{l}", " ".repeat(indent)))).collect::<Vec<_>>()
    };
    // Эпик, чьё название не успели записать, называют по списку задач.
    let title = if past.title.is_empty() { shot.title(&past.name) } else { &past.title };
    let name = match (title, past.name.as_str()) {
        ("", "") => words::WHOLE_PROJECT,
        ("", name) => name,
        (title, _) => title,
    };
    let mut out: Vec<Line> = folded(name, 0).into_iter().map(Line::bold).collect();
    out.extend(folded(&words::past_tasks(past.tasks, past.first_try), 0));
    out.extend(folded(&words::past_tokens(past.tokens), 0));
    if let Some(into) = &past.into {
        out.extend(folded(&words::past_into(into), 0));
    }
    if !past.steps.is_empty() {
        out.extend([Line::default(), Line::from(words::PAST_STEPS.bold())]);
        for &(phase, secs) in &past.steps {
            out.extend(folded(&words::past_step(phase, secs), 2));
        }
    }
    if !past.read.is_empty() {
        out.extend([Line::default(), Line::from(words::PAST_READ.bold())]);
        for read in &past.read {
            let places = if read.files.is_empty() { read.issue.clone() } else { read.files.join(", ") };
            out.extend(folded(&places, 2));
            out.extend(folded(&read.why, 4).into_iter().map(Line::dim));
        }
    }
    let most = (out.len() as u16).saturating_sub(inside.height);
    ui.most = Some(most);
    f.render_widget(Paragraph::new(out).scroll((ui.back.min(most), 0)), inside);
}

/// Название целиком: в списке оно могло не поместиться.
fn whole_title(shot: &Shot, id: &str, width: usize) -> Vec<Line<'static>> {
    let title = shot.issue(id).map_or("", list::own_title);
    wrap(&clean(title), width).into_iter().map(|l| Line::from(l).bold()).collect()
}

/// Одна фраза: что с задачей, которую очередь не вела.
fn fate(shot: &Shot, forest: &Forest, is: &Issue) -> String {
    if !is.closed() && shot.removed(&is.id) {
        return words::DROPPED.into();
    }
    let human = is.labels.iter().any(|l| l == HUMAN_LABEL);
    match &forest.hold(&is.id) {
        None => match shot.delay(&is.id) {
            Some(d) => format!("готова, но подождёт: {}", words::delayed_task(&d.why)),
            None if shot.queue.is_none() => words::READY.into(),
            None if shot.queued(&is.id) => words::QUEUE_TAKES.into(),
            None => words::QUEUE_PASSES.into(),
        },
        Some(Hold::Human) => words::DO_IT.into(),
        Some(Hold::Working) if human => words::YOU_DO_IT.into(),
        // Очередь может идти по самому эпику, а «не из этой очереди» — о задачах.
        Some(Hold::Working) if is.issue_type != "epic" => words::at_work(words::WORKS_ELSEWHERE),
        Some(waits @ (Hold::Waits(_) | Hold::ParentWaits(..))) => {
            let others = forest.waits_for(&is.id).len().saturating_sub(1);
            words::waiting(waits, others, shot.queued(&is.id) && !human)
        }
        // Клавиша вернула бы только саму задачу.
        Some(put_off @ Hold::Deferred(Some(top))) => format!("{} → верните {top}", words::hold(put_off)),
        Some(hold) => words::hold(hold),
    }
}

/// Карточка задачи или эпика (`task` нет): дело, что можно сделать, объяснение, ход, сама задача и
/// последней строкой — приоритет, сложность и модель. `whole` — на весь экран: ход виден целиком.
fn about(shot: &Shot, forest: &Forest, id: &str, width: usize, task: bool, whole: bool) -> Vec<Line<'static>> {
    let Some(is) = forest.get(id) else { return Vec::new() };
    let keys = deeds(shot, id, task).iter().flat_map(|(key, what)| button(shot, key, what, width)).collect();
    // Дело задачи, которой занят агент, — его вопрос или слова; тогда название стоит у описания.
    let mut text = if busy(shot, id) { whole_title(shot, id, width) } else { Vec::new() };
    let own = written(shot, forest, id, width);
    if !text.is_empty() && !own.is_empty() {
        text.push(Line::default());
    }
    text.extend(own);
    let last = wrap(&passport(shot, is).join(" · "), width).into_iter().map(|l| Line::from(l).dim()).collect();
    let parts: [Vec<Line>; 7] = [
        case(shot, forest, is, width),
        keys,
        explained(shot, forest, is, width),
        steps(shot, id, width),
        timeline(shot, id, width, whole),
        text,
        last,
    ];
    let mut out = Vec::new();
    for part in parts.into_iter().filter(|p| !p.is_empty()) {
        if !out.is_empty() {
            out.push(Line::default());
        }
        out.extend(part);
    }
    out
}

/// Задачу ведёт очередь, и она ещё не сделана.
fn busy(shot: &Shot, id: &str) -> bool {
    shot.led(id) && shot.group(id) != Group::Done
}

/// Дело: вопрос агента, причина остановки или что агент делает; у остальных — сама задача и что с ней.
fn case(shot: &Shot, forest: &Forest, is: &Issue, width: usize) -> Vec<Line<'static>> {
    let id = is.id.as_str();
    let inner = width.saturating_sub(2);
    let parked = shot.parked(id).map(|p| &p.why);
    let (mut out, state) = match parked {
        Some(Why::Question { .. }) => (Vec::new(), page::lines(&question(shot, id).0, inner)),
        _ if busy(shot, id) => (Vec::new(), wrap(&stage(shot, id), inner).into_iter().map(Line::from).collect()),
        _ => {
            let said = if shot.led(id) { words::DONE.to_owned() } else { fate(shot, forest, is) };
            let said = wrap(&capital(&said), inner).into_iter().map(Line::from).collect();
            (whole_title(shot, id, width), said)
        }
    };
    for (i, line) in state.into_iter().enumerate() {
        let mark = if i == 0 { shot.sign(id) } else { " ".into() };
        let spans = [mark, " ".into()].into_iter().chain(line.spans.into_iter().map(Stylize::bold));
        out.push(Line::from(spans.collect::<Vec<_>>()).style(line.style));
    }
    // Команда читается из журнала при показе: на доске ей не место, в ней может быть ключ.
    let dialog = match parked {
        Some(why) => *why == Why::Dialog,
        None => shot.group(id) == Group::Waits && shot.agent(id).is_some_and(|a| a.state() == State::Waiting),
    };
    if let Some(call) = shot.journal(id).filter(|_| dialog).and_then(Journal::asking) {
        out.extend(wrap(&words::asking(call), inner).into_iter().map(|l| Line::from(format!("  {l}")).fg(WARN)));
    }
    out
}

/// Что с задачей, которую ведёт очередь, одной фразой.
fn stage(shot: &Shot, id: &str) -> String {
    if let Some(why) = shot.parked(id).map(|p| &p.why) {
        return capital(&clean(words::trouble(why).lines().next().unwrap_or_default()));
    }
    let agent = shot.agent(id).map(Agent::state);
    if shot.group(id) == Group::Waits {
        return if agent == Some(State::Waiting) {
            "Просит разрешения"
        } else {
            "Агента остановили"
        }
        .into();
    }
    if shot.known().handed(id) {
        let said = if shot.running {
            "Работа сдана: очередь проверяет её и вливает"
        } else {
            "Сессия закончила ход"
        };
        return said.into();
    }
    match agent {
        Some(State::Working) => {
            let state = shot.silent(id).map_or_else(|| "Работает".into(), |quiet| capital(&words::silent(quiet)));
            match shot.journal(id).map(|j| clean(j.latest())).filter(|said| !said.trim().is_empty()) {
                Some(said) => format!("{state}: {}", said.trim()),
                None => state,
            }
        }
        Some(_) => "Сессия закончила ход".into(),
        None => "Сессия запускается".into(),
    }
}

/// Вопрос агента: сам он и остальной его текст, без вариантов — они стоят клавишами. Сам вопрос —
/// строки первого абзаца по ту, что кончается «?», а нет её — весь абзац.
pub(crate) fn question(shot: &Shot, id: &str) -> (String, String) {
    let Some(Why::Question { text }) = shot.parked(id).map(|p| &p.why) else { return Default::default() };
    let own = shot.reports.get(id).filter(|_| !options(shot, id).is_empty()).map(|r| r.question.as_str());
    let text = clean(own.unwrap_or(text));
    let lines: Vec<&str> = text.trim().lines().collect();
    let paragraph = lines.iter().position(|l| l.trim().is_empty()).unwrap_or(lines.len());
    let asks = lines[..paragraph].iter().position(|l| l.trim_end().ends_with('?')).map_or(paragraph, |i| i + 1);
    (lines[..asks].join("\n"), lines[asks..].join("\n"))
}

/// Модель, с которой работала сессия задачи очереди: точнее той, с которой задачу запустили бы сейчас.
pub(crate) fn ran<'a>(shot: &'a Shot, id: &str) -> Option<&'a str> {
    let raise = shot.queue.as_ref().map_or(&shot.raised, |q| &q.raised).get(id);
    // Прежняя сессия поднятой задачи — на модели, что уже не справилась: новую ею не называем.
    let former = |session: &str| raise.is_some_and(|r| r.from == session);
    let ran = shot.runs.iter().rfind(|r| r.issue == id && !r.side()).filter(|r| !former(&r.session));
    let ran = ran.map(|r| r.total.model.as_str());
    let journal = shot.known().session(id).filter(|s| !former(s)).and_then(|s| shot.journals.get(s));
    let ran = journal.map(Journal::model).filter(|m| !m.is_empty()).or(ran);
    ran.filter(|m| !m.is_empty() && shot.led(id))
}

/// Приоритет, вид, сложность, модель и усилие: последняя строка карточки.
fn passport(shot: &Shot, is: &Issue) -> Vec<String> {
    let mut out = labels(is);
    let raise = shot.queue.as_ref().map_or(&shot.raised, |q| &q.raised).get(&is.id);
    if let Some(model) = ran(shot, &is.id) {
        out.push(format!("модель {}", short(model)));
    }
    let (own, raised) = (Level::of(is), raise.map(|r| r.level));
    let level = own.max(raised);
    // Без оценки сложности ни модель, ни усилие ещё не известны: говорить не о чем.
    if !is.closed() && is.issue_type != "epic" && level.is_some() {
        // Идущая очередь помнит, с чем её запустили; без неё — настройки.
        let how = shot.how.as_ref().filter(|_| shot.queue.is_some()).unwrap_or(&shot.settled);
        let asked =
            rate::Asked { model: how.model.as_deref(), effort: how.effort.as_deref(), advisor: how.advisor.as_deref() };
        let plan = how.picks.planned(asked, own, raised);
        out.push(if out.iter().any(|said| said.starts_with("модель ")) {
            words::plan_effort(plan)
        } else {
            words::plan_line(plan)
        });
    }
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
            format!(" {}", cut_words(shot.title(other), width.saturating_sub(other.len() + 16))).dim(),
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

/// Готовые ответы на вопрос, на котором задача стоит.
pub(crate) fn options<'a>(shot: &'a Shot, id: &str) -> &'a [String] {
    let Some(Why::Question { text }) = shot.parked(id).map(|p| &p.why) else { return &[] };
    shot.reports.get(id).map_or(&[], |r| r.options_for(text))
}

/// Объяснение под делом: почему агент спрашивает или что не так, его последнее сообщение, время с
/// токенами и предупреждения о самой задаче.
fn explained(shot: &Shot, forest: &Forest, is: &Issue, width: usize) -> Vec<Line<'static>> {
    let id = is.id.as_str();
    let mut out = Vec::new();
    let said = |text: &str| wrap(text, width).into_iter().map(Line::from).collect::<Vec<_>>();
    let need = shot.parked(id).map(|p| &p.why).filter(|why| !returns(why));
    let asks = matches!(need, Some(Why::Question { .. }));
    if let Some(why) = need {
        let (title, color, text) = if asks {
            (words::WHY_ASKS, WARN, page::lines(&question(shot, id).1, width))
        } else {
            let all = clean(&words::trouble(why));
            let rest = match check_end(why, width) {
                Some(end) => end.into_iter().map(Line::from).collect(),
                None => all.split_once('\n').map(|(_, rest)| said(rest)).unwrap_or_default(),
            };
            (words::DETAILS, BAD, rest)
        };
        if !text.is_empty() {
            out.push(Line::from(title.fg(color).bold()));
            out.extend(text);
        }
    }
    if let Some((at, text)) = need.and_then(|_| last_words(shot, id)) {
        // Раздел «нужно решение» повторил бы вопрос, показанный выше.
        let text = if asks { page::without(&text, "Needs a decision") } else { text };
        let lines = page::lines(&clean(spoken(&text)), width);
        if !lines.is_empty() {
            if !out.is_empty() {
                out.push(Line::default());
            }
            out.push(Line::from(format!("Последнее сообщение сессии, {}", clock(at))).dim());
            out.extend(lines);
        }
    }
    let mut rest = Vec::new();
    if let Some(micros) = shot.journal(id).filter(|_| asks).and_then(|j| j.wake(shot.now)) {
        rest.extend(said(&words::wake_price(micros, shot.key("check"))).into_iter().map(Line::dim));
    }
    if shot.led(id) {
        let handed = shot.journal(id).is_some_and(Journal::ready);
        rest.extend(said(&facts(shot, id, handed).join(" · ")).into_iter().map(Line::dim));
        rest.extend(shot.journal(id).filter(|j| !j.calls().is_empty()).map(|j| calls(j, width)));
    }
    if let Some(level) = shot.queue.as_ref().and_then(|q| q.raised(id)) {
        rest.extend(said(&words::gave_up(level)).into_iter().map(|l| l.fg(WARN)));
    }
    if let Some(big) = words::sizing(is) {
        rest.extend(said(&capital(&big)).into_iter().map(|l| l.fg(WARN)));
    }
    let ready = !shot.led(id) && fate(shot, forest, is) != words::DROPPED && forest.hold(id).is_none();
    if let Some(like) = shot.typical.iter().find(|t| Some(t.level) == Level::of(is)).filter(|_| ready) {
        rest.extend(said(&words::typical(like)).into_iter().map(Line::dim));
    }
    if let Some(n) = shot.checks.get(id).filter(|n| **n > 0) {
        rest.extend(said(&format!("приёмочных проверок: {n}")).into_iter().map(Line::dim));
    }
    if !out.is_empty() && !rest.is_empty() {
        out.push(Line::default());
    }
    out.extend(rest);
    out
}

/// Последние вызовы сессии квадратиками.
fn calls(j: &Journal, width: usize) -> Line<'static> {
    let shown = j.calls().len().saturating_sub(width);
    let bar = j.calls()[shown..].iter().map(|c| match c {
        Call::Ok => "▪".fg(OK),
        Call::Failed => "▪".fg(BAD),
        Call::Running => "▪".fg(WORK),
    });
    Line::from_iter(bar)
}

/// Время и токены — по журналу идущей сессии, а без него — по итогам на доске.
fn facts(shot: &Shot, id: &str, handed: bool) -> Vec<String> {
    let mut out = Vec::new();
    // Пока задача идёт, цена только отвлекает: деньги показывает `bdvr spend`.
    let going = shot.queue.as_ref().is_some_and(|q| q.job(id).is_some());
    let volume = |s: &Spend| words::volume(&if going { Spend { paid: Paid::default(), ..*s } } else { *s });
    if let Some(j) = shot.journal(id) {
        if let (Some(from), Some(last)) = (j.started(), j.last()) {
            if handed {
                out.push(format!("работала {}", ago(last, from)));
            } else {
                // Задачу могли делать несколько сессий: идёт она с первой.
                let own = shot.runs.iter().filter(|r| r.issue == id && !r.side());
                let from = own.map(|r| r.started).fold(from, Timestamp::min);
                let asleep = spans::asleep(&shot.sleeps, from, shot.now);
                let closed = spans::split(&shot.marks(id), &shot.sleeps, from, shot.now).closed;
                out.push(format!("идёт {}", words::lasted(shot.now.duration_since(from) - asleep - closed)));
                out.extend(shot.quiet(id).map(words::wrote));
                out.extend((asleep >= SignedDuration::from_mins(1)).then(|| words::slept(asleep)));
            }
        }
        let spend = j.spend();
        out.extend((spend != Spend::default()).then(|| volume(&spend)));
        out.push(format!("вызовов {}", j.calls().len()));
        if j.failed() > 0 {
            out.push(format!("с ошибкой {}", j.failed()));
        }
        if j.compactions() > 0 {
            out.push(format!("сжатий {}", j.compactions()));
        }
        return out;
    }
    let runs: Vec<&Run> = shot.runs.iter().filter(|r| r.issue == id).collect();
    if runs.iter().any(|r| !r.side()) {
        let mut spend = Spend::default();
        runs.iter().for_each(|r| spend += r.total.spend);
        out.extend((spend.input + spend.output + spend.written + spend.read > 0).then(|| volume(&spend)));
        out.push(format!("вызовов {}", runs.iter().map(|r| r.total.calls).sum::<usize>()));
    }
    out
}

/// Чем сессия закончила: по журналу, а без него — итог на доске.
pub(crate) fn last_words(shot: &Shot, id: &str) -> Option<(Timestamp, String)> {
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

/// Конец вывода упавшей проверки: не больше трёх строк, у приёмки — под названием первой упавшей.
fn check_end(why: &Why, width: usize) -> Option<Vec<String>> {
    let Why::Check { flaw, .. } = why else { return None };
    let (name, output) = match flaw {
        Flaw::Check { tail, .. } => (None, tail.clone()),
        Flaw::Accept { what, .. } | Flaw::AcceptBroken { what } => {
            let (name, rest) = what.split_once('\n').unwrap_or((what, ""));
            let own: Vec<&str> = rest.lines().take_while(|l| !l.starts_with("- ")).collect();
            (Some(name.trim_start_matches("- ")), own.join("\n"))
        }
        _ => return None,
    };
    // `\r` переписывает строку на месте: видно только то, что осталось после него.
    let lines = output.lines().map(|l| claude::strip_ansi(l.trim_end().rsplit('\r').next().unwrap_or_default()));
    let lines: Vec<String> = lines.filter(|l| !l.trim().is_empty()).collect();
    let end = lines[lines.len().saturating_sub(3)..].iter().map(|l| cut(l, width));
    Some(name.map(|n| cut(n, width)).into_iter().chain(end).collect())
}

/// Сколько заняли шаги: линия — доля от их суммы. Без отметок на доске строк нет.
fn steps(shot: &Shot, id: &str, width: usize) -> Vec<Line<'static>> {
    let marks = shot.marks(id);
    if !shot.led(id) || marks.is_empty() {
        return Vec::new();
    }
    let own = shot.runs.iter().filter(|r| r.issue == id && !r.side()).map(|r| r.started).min();
    let job = shot.queue.as_ref().and_then(|q| q.job(id)).map(|j| j.since);
    let from = own.or(job).unwrap_or(marks[0].at);
    let split = spans::split(&marks, &shot.sleeps, from, shot.now);
    let times = [split.works + split.silent, split.checks, split.merge, split.human];
    let all: i64 = times.iter().map(|d| d.as_secs()).sum();
    // Название шага и время по краям, линии — что осталось.
    let room = width.saturating_sub(22).min(30);
    let rows = words::STEP_NAMES.into_iter().zip(times).filter(|(_, d)| d.as_secs() > 0);
    rows.map(|(name, time)| {
        let long = usize::try_from(time.as_secs() * room as i64 / all).unwrap_or_default().max(1).min(room);
        let color = if name == words::STEP_NAMES[3] { WARN } else { WORK };
        Line::from(vec![
            format!("{name:<10} ").into(),
            "─".repeat(long).fg(color),
            format!("{:<pad$} {}", "", words::lasted(time), pad = room - long).dim(),
        ])
    })
    .collect()
}

/// Ход задачи: события очереди и слова агента вперемешку, новое сверху. От события видна одна
/// строка: подробности — в объяснении, а подсказки для команд здесь не нужны. Рядом со списком
/// (`whole` нет) — только последнее: иначе до описания не долистать.
fn timeline(shot: &Shot, id: &str, width: usize, whole: bool) -> Vec<Line<'static>> {
    if !shot.led(id) {
        return Vec::new();
    }
    let mut all: Vec<(Timestamp, Vec<Line>)> =
        shot.events.iter().filter(|e| e.issue.as_deref() == Some(id)).map(|e| (e.at, vec![event(e, width)])).collect();
    // Последнее сообщение ждущей человека задачи уже стоит в объяснении.
    let told = shot.parked(id).is_some_and(|p| !returns(&p.why));
    if let Some(j) = shot.journal(id).filter(|_| !told) {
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
    } else if let Some((at, text)) = last_words(shot, id).filter(|_| !told) {
        // Журнал законченной сессии не читаем: её последние слова есть на доске.
        all.push((at, said(at, &text, LAST_LINES, width)));
    }
    if all.is_empty() {
        return Vec::new();
    }
    all.sort_by_key(|(at, _)| *at);
    let hidden = if whole { 0 } else { all.len().saturating_sub(LATEST) };
    let mut out = vec![Line::from(words::COURSE.fg(HEAD).bold())];
    out.extend(all.into_iter().skip(hidden).rev().flat_map(|(_, l)| l));
    if hidden > 0 {
        out.extend(wrap(&words::earlier(hidden), width).into_iter().map(|l| Line::from(l).dim()));
    }
    out
}

/// Что от события видно: первая строка, а вопрос агента — без самого вопроса.
pub(crate) fn headline(text: &str) -> &str {
    let first = text.lines().next().unwrap_or_default();
    if first.strip_prefix(words::ASKS).is_some_and(|r| r.starts_with(':')) { words::ASKS } else { first }
}

/// Событие очереди одной серой строкой. Вопрос целиком виден выше: здесь хватит «спрашивает».
fn event(e: &Event, width: usize) -> Line<'static> {
    let first = headline(&e.text);
    Line::from(vec![format!("{:TIME$}", clock(e.at)).into(), cut_words(first, width.saturating_sub(TIME)).into()]).dim()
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

/// Строка под списком: что набирают, ответ на клавишу, сбой чтения, почему очередь стоит и чего ждут
/// задачи. Сказать нечего — `None`.
fn news(shot: &Shot, ui: &Ui, width: usize) -> Option<Line<'static>> {
    let hint = |text: String| Some(Line::from(format!(" {}", cut_words(&text, width.saturating_sub(2)))).dim());
    if ui.finding {
        return hint("Поиск по ID и заголовку · Enter — оставить, Esc — сбросить".into());
    }
    if let Some((issue, _)) = &ui.input {
        return hint(format!("Ответ на вопрос {issue} · Enter — отправить, Esc — отмена, PgUp PgDn — листать вопрос"));
    }
    if let Some((issues, _)) = &ui.naming {
        return hint(ui.flash.clone().unwrap_or_else(|| words::group_ask(issues)));
    }
    if ui.jot.open {
        return hint(ui.flash.clone().unwrap_or_else(|| words::found_hint(ui.jot.saved)));
    }
    if let Some(review) = &ui.review {
        if review.title.is_some() {
            return hint(words::TITLE_HINT.into());
        }
        let late = found::late(shot);
        let late = (late > 0).then(|| words::found_late_again(late, shot.key("found").to_ascii_uppercase()));
        let text = ui.flash.clone().or_else(|| shot.troubles.values().next().cloned()).or(late)?;
        return Some(Line::from(format!(" {}", cut_words(&text, width.saturating_sub(2)))).fg(WARN));
    }
    let stands = shot.queue.as_ref().and_then(|q| match &q.pause {
        _ if !shot.running && q.moving() => Some("Очередь никто не ведёт".to_owned()),
        Some(why) if q.moving() => Some(format!("Новых задач не берёт, начатые доводит: {}", words::stands(why))),
        Some(why) => Some(format!("Очередь стоит: {}", words::stands(why))),
        None if !shot.running => Some("Очередь никто не ведёт".into()),
        None => None,
    });
    // Предел недели первым: только его человек может поднять.
    // Общий файл — обычный порядок, а не помеха: о нём говорит строка задачи.
    let trouble = |d: &&Delay| !matches!(d.why, Reason::File { .. });
    let mut delays: Vec<&Delay> = shot.delays().iter().filter(trouble).collect();
    delays.sort_by_key(|d| !matches!(d.why, Reason::WeekLimit { .. }));
    let delays = delays.into_iter().map(words::delayed_news);
    let said: Vec<String> = stands.into_iter().chain(delays).collect();
    let stands = (!said.is_empty()).then(|| said.join(" · "));
    // Причина остановки важнее: по ней человек знает, чего от него ждут.
    let outdated = shot.outdated && shot.queue.is_some();
    let stands = match stands {
        Some(why) if outdated => Some(format!("{why} · {}", words::OUTDATED_MARK)),
        None => outdated.then(|| capital(words::OUTDATED)),
        why => why,
    };
    let text = ui.flash.clone().or_else(|| shot.troubles.values().next().cloned()).or(stands)?;
    Some(Line::from(format!(" {}", cut_words(&text, width.saturating_sub(2)))).fg(WARN))
}

/// Клавиш при отметках; остальные — по `?`.
const KEYS: usize = 6;
/// Между частями верхней строки и между набираемым и краем.
const GAP: &str = "   ";

/// Показание лимита старше этого названо старым.
const OLD: SignedDuration = SignedDuration::from_hours(1);

/// Нижняя строка: набираемый текст или клавиши, которые сработают для выбранной строки, и лимит недели.
fn keys_line(shot: &Shot, ui: &Ui, row: Option<&list::Row>, width: usize) -> Line<'static> {
    let typed = |sign: &'static str, text: &str| {
        // Видно конец набранного: там курсор.
        let room = width.saturating_sub(sign.chars().count() + 1);
        let tail: String = text.chars().skip(text.chars().count().saturating_sub(room)).collect();
        Line::from(vec![sign.fg(WARN), tail.into(), "▏".fg(WARN)])
    };
    if ui.finding {
        return typed(" / ", &ui.view.find);
    }
    let answer = ui.input.as_ref().map(|(_, text)| text);
    if let Some(text) = answer.or(ui.naming.as_ref().map(|(_, name)| name)) {
        return typed(" › ", text);
    }
    if let Some(title) = ui.review.as_ref().and_then(|r| r.title.as_ref()) {
        return typed(words::TITLE_FIELD, title);
    }
    if ui.jot.open {
        return typed(words::FOUND_FIELD, &ui.jot.text.replace('\n', "⏎"));
    }
    if ui.typing() {
        return Line::from(format!(" {}", words::TYPING_AGENT)).fg(WARN);
    }
    let part = |key: &str, what: &str| {
        let mut out = Line::default();
        if !key.is_empty() {
            out.extend(theme::pill(key.to_owned(), PALE, PAPER, shot.round()));
            out.push_span(" ");
        }
        out.push_span(what.to_owned().dim());
        out
    };
    let last = part(words::HELP_KEY.0, words::HELP_KEY.1);
    let mut all: Vec<_> = hints(shot, ui, row, width).into_iter().enumerate().collect();
    // Берём по важности, а показываем в прежнем порядке.
    all.sort_by_key(|(_, (weight, ..))| *weight);
    let mut room = width.saturating_sub(1 + last.width());
    let mut taken = Vec::new();
    // Клавиши черновика нигде больше не подсказаны: берутся все, что уместились.
    let most = if ui.review.is_some() { usize::MAX } else { KEYS };
    for (place, (_, key, what)) in all {
        let one = part(&key, &what);
        if taken.len() + 1 < most && one.width() + 2 <= room {
            room -= one.width() + 2;
            taken.push((place, one));
        }
    }
    taken.sort_by_key(|(place, _)| *place);
    let mut line = Line::from(" ");
    for (_, one) in taken {
        line.extend(one.spans);
        line.push_span("  ");
    }
    line.extend(last.spans);
    if let Some(week) = week(shot, width.saturating_sub(line.width() + 3)) {
        push_right(&mut line, week, width);
    }
    line
}

/// Недельный лимит и день сброса; тесно — без дня.
fn week(shot: &Shot, room: usize) -> Option<Line<'static>> {
    let (at, limits) = shot.limits.as_ref()?;
    let week = limits.0.iter().filter(|w| w.span == Window_::Week && w.resets > shot.now);
    let week = week.min_by_key(|w| w.model.is_some())?;
    let used = format!("{:.0}%", week.used);
    let over = week.used > week.line(shot.now) + SLACK;
    let age = shot.now.duration_since(*at);
    let old = (age > OLD).then(|| words::week_old(&words::long_ago(age)));
    let day = week.resets.to_zoned_datetime(TimeZone::system());
    let said = |reset: bool, old: Option<String>| {
        let name = week.model.as_ref().map_or_else(|| words::WEEK.to_owned(), |_| format!("{} ", week.name()));
        let mut line = Line::from(name.dim());
        line.push_span(if over { used.clone().fg(BAD) } else { used.clone().dim() });
        if reset {
            line.push_span(words::week_reset(day.day(), day.month()).dim());
        }
        line.extend(old.map(|old| old.fg(WARN)));
        line
    };
    // Что показание старое, не пропадает никогда: сначала уходит день сброса, потом возраст.
    let brief = old.as_ref().map(|_| words::WEEK_OLD.to_owned());
    [said(true, old.clone()), said(false, old), said(false, brief)].into_iter().find(|line| line.width() <= room)
}

/// Что можно нажать сейчас, слева направо: важность (меньше — нужнее), клавиша и подпись.
fn hints(shot: &Shot, ui: &Ui, row: Option<&list::Row>, width: usize) -> Vec<(u8, String, String)> {
    let hint = |weight, key: &str, what: &str| (weight, key.to_owned(), what.to_owned());
    let own = |weight, name: &str, what: &str| hint(weight, &shot.key(name).to_string(), what);
    if ui.review.is_some() {
        return ui.review_hints(shot);
    }
    if !ui.marked.is_empty() {
        let start = shot.queue.is_none().then(|| own(1, "start", "начать очередь на них"));
        let mut out = vec![hint(0, "", &words::marked(ui.marked.len()))];
        out.extend(start);
        out.extend([own(2, "group", "в группу"), hint(4, "Пробел", "отметить"), hint(3, "Esc", "снять")]);
        return out;
    }
    let board = ui.board() && !ui.whole;
    let mut out = vec![hint(2, if board { "←↑↓→" } else { "↑↓" }, "выбор")];
    // Карточки рядом нет: без подсказки про неё не узнать.
    let hidden = !ui.whole && u16::try_from(width).is_ok_and(|w| placed(w, shot) == Card::Over);
    match row {
        None if ui.on_queue() => {
            out[0] = hint(2, "↓", words::DOWN_TO_TASKS);
            if hidden {
                out.push(hint(1, "→", "карточка"));
            }
            if ui.whole {
                out = vec![hint(1, "←", "к списку")];
            }
        }
        Some(list::Row::Task { id, .. }) => {
            match main_deed(shot, id) {
                Ok(main) => out.push(hint(1, "Enter", main.short)),
                Err(_) if !ui.whole && !hidden && !board => out.push(hint(1, "→", "карточка")),
                Err(_) => {}
            }
            if hidden {
                out.push(hint(1, "→", "карточка"));
            }
            if ui.whole {
                out.push(hint(1, "←", "к списку"));
            }
        }
        Some(list::Row::Past) if ui.whole => out.push(hint(1, "←", "к списку")),
        Some(list::Row::Past) if hidden => out.push(hint(1, "→", "карточка")),
        Some(list::Row::Part { open, .. } | list::Row::Spec { open, .. } | list::Row::More { open, .. })
            if !ui.view.filtering() =>
        {
            out.push(hint(1, "Enter", if *open { "свернуть" } else { "раскрыть" }));
        }
        _ => {}
    }
    if ui.attached.as_ref().is_some_and(|a| !a.area.is_empty()) {
        out.push(hint(1, &attached::expands(shot).to_string(), "весь экран"));
        out.push(hint(2, "Esc", "закрыть окошко"));
    }
    out.push(own(3, "search", "поиск"));
    out
}

/// Строк за одно нажатие PgUp и PgDn в списке клавиш.
const HELP_PAGE: u16 = 10;
/// Ширина клавиши с отступами.
const KEY_WIDTH: usize = 13;

/// Полный список клавиш: служебные и действия — со своими клавишами человека. Двумя колонками, пока обе
/// вмещают подписи, иначе одной с переносом. `true` — не уместился по высоте и листается.
fn draw_keys(f: &mut Frame, area: Rect, shot: &Shot, from: &mut u16) -> bool {
    let block = frame().title(words::HELP_TITLE);
    let inside = block.inner(area);
    f.render_widget(block, area);
    let own = keys::actions().filter_map(|e| Some((shot.key(e.key.strip_prefix("keys.")?), e.key)));
    let title = |name: &str| match name {
        "keys.open" if shot.opens_tab() => words::OPENS_TAB,
        "keys.open" if shot.opens_inside() => words::OPENS_INSIDE,
        "keys.open" => words::OPENS_HERE,
        _ => words::setting_title(name),
    };
    let own: Vec<(String, &str)> = own.map(|(key, name)| (key.to_string(), title(name))).collect();
    let mut service: Vec<(String, &str)> = words::SERVICE_KEYS.map(|(key, what)| (key.to_owned(), what)).into();
    if shot.opens_inside() {
        service.push((attached::expands(shot).to_string(), words::EXPANDS));
    }
    let longest = service.iter().chain(&own).map(|(_, what)| what.chars().count()).max().unwrap_or_default();
    let column = usize::from(inside.width / 2);
    let two = column >= KEY_WIDTH + longest;
    let width = if two { column } else { usize::from(inside.width) };
    let lines = |keys: &[(String, &str)]| -> Vec<Line> {
        let room = width.saturating_sub(KEY_WIDTH).max(1);
        let lines = keys.iter().flat_map(|(key, what)| {
            let pad = " ".repeat((KEY_WIDTH - 2).saturating_sub(key.chars().count()));
            let parts = wrap(what, room).into_iter().enumerate();
            parts.map(move |(i, part)| {
                let key = if i == 0 { format!(" {key}{pad} ").bold() } else { " ".repeat(KEY_WIDTH).into() };
                Line::from(vec![key, part.into()])
            })
        });
        lines.collect()
    };
    let (mut left, mut right) = (lines(&service), lines(&own));
    if !two {
        left.append(&mut right);
    } else {
        // Не вместившееся справа занимает пустые строки слева.
        let rows = usize::from(inside.height);
        let over = right.len().saturating_sub(rows).min(rows.saturating_sub(left.len()));
        left.extend(right.split_off(right.len() - over));
    }
    let most = u16::try_from(left.len().max(right.len())).unwrap_or(u16::MAX).saturating_sub(inside.height);
    *from = (*from).min(most);
    let [first, second] =
        Layout::horizontal([Constraint::Percentage(if two { 50 } else { 100 }), Constraint::Fill(1)]).areas(inside);
    f.render_widget(Paragraph::new(left).scroll((*from, 0)), first);
    f.render_widget(Paragraph::new(right).scroll((*from, 0)), second);
    most > 0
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
    let words = head.rsplit_once(' ').map_or("", |(words, _)| words.trim_end());
    // Длинное слово, выброшенное целиком, оставило бы от названия обрывок: режем внутри него.
    if words.chars().count() >= room / 2 {
        return format!("{words}…");
    }
    let joint = head.rfind(['_', '/', '.']).map(|at| &head[..at]).filter(|cut| cut.chars().count() >= room / 2);
    joint.map_or(short, |cut| format!("{cut}…"))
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
