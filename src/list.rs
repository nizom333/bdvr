//! Список задач: по состоянию, по этапам или по группам, в порядке `bdvr next`, ожидание словами. Чистая
//! функция от леса и очереди: экран только рисует её строки.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use jiff::{SignedDuration, Timestamp};

use crate::board::Delay;
use crate::claude::Agent;
use crate::engine::{Pause, Queue, State};
use crate::forest::{Forest, Hold, Target};
use crate::journal::Journal;
use crate::model::{HUMAN_LABEL, Issue, Status};
use crate::sessions::SILENT;
use crate::spans::{self, Mark as Timed, Phase, Sleep};
use crate::words;

/// Сколько незаконченных задач этапа видно сразу: число из критериев bdvr-0bv.1.
const NEAREST: usize = 5;

/// На что разбит список.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum By {
    #[default]
    State,
    Specs,
    Groups,
    /// Колонки вместо списка: строки для них даёт [`board`].
    Board,
}

impl By {
    /// Все по кругу, в порядке слов настройки `ui.view`.
    const EVERY: [(Self, &str); 4] =
        [(Self::State, "state"), (Self::Specs, "specs"), (Self::Groups, "groups"), (Self::Board, "board")];

    /// Вид по слову `ui.view`; незнакомое — по состоянию.
    pub fn named(name: &str) -> Self {
        Self::EVERY.into_iter().find(|(_, n)| *n == name).map(|(by, _)| by).unwrap_or_default()
    }

    /// Слово `ui.view`.
    pub fn name(self) -> &'static str {
        Self::EVERY.into_iter().find(|(by, _)| *by == self).map_or("", |(_, name)| name)
    }

    /// Следующий вид по кругу.
    pub fn next(self) -> Self {
        match self {
            Self::State => Self::Specs,
            Self::Specs => Self::Groups,
            Self::Groups => Self::Board,
            Self::Board => Self::State,
        }
    }
}

/// Что отобрано строкой фильтров над списком.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    /// Всё незакрытое и неотложенное: пять следующих фильтров вместе.
    #[default]
    All,
    Yours,
    Works,
    Waits,
    Ready,
    Own,
    /// Отложенное и убранное из очереди.
    Backlog,
    Done,
}

impl Filter {
    /// Слева направо, как в строке.
    pub const EVERY: [Self; 8] =
        [Self::All, Self::Yours, Self::Works, Self::Waits, Self::Ready, Self::Own, Self::Backlog, Self::Done];

    /// Следующий по кругу, `back` — предыдущий.
    pub fn turn(self, back: bool) -> Self {
        let step = if back { Self::EVERY.len() - 1 } else { 1 };
        let at = Self::EVERY.iter().position(|f| *f == self).unwrap_or_default();
        Self::EVERY[(at + step) % Self::EVERY.len()]
    }

    fn takes(self, home: Mark) -> bool {
        match self {
            Self::All => !matches!(home, Mark::Later | Mark::Done),
            Self::Yours => home == Mark::Yours,
            Self::Works => home == Mark::Works,
            Self::Waits => home == Mark::Waits,
            Self::Ready => home == Mark::Ready,
            Self::Own => home == Mark::Own,
            Self::Backlog => home == Mark::Later,
            Self::Done => home == Mark::Done,
        }
    }
}

/// Раздел бэклога.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shelf {
    Epics,
    Tasks,
    Bugs,
}

impl Shelf {
    pub const ALL: [Self; 3] = [Self::Epics, Self::Tasks, Self::Bugs];

    /// ID строки раздела.
    pub fn id(self) -> &'static str {
        match self {
            Self::Epics => "shelf:epics",
            Self::Tasks => "shelf:tasks",
            Self::Bugs => "shelf:bugs",
        }
    }
}

/// Как смотреть на список: что человек раскрыл и свернул сам и что отобрал.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Fold {
    pub by: By,
    /// Раскрытые и свёрнутые шапки по их ID: у раздела — `Mark::id`, у этапа — ID эпика, пустой —
    /// «Без этапа», у группы — `group:<имя>`. Где шапка не названа, решает сам список.
    pub specs: HashMap<String, bool>,
    /// Раскрытые «ещё».
    pub more: HashSet<String>,
    pub filter: Filter,
    /// Часть ID или заголовка задачи или этапа, без учёта регистра.
    pub find: String,
    /// Выбранная и отмеченные: свёртка их не прячет, и сделанная не уходит из-под курсора.
    pub keep: HashSet<String>,
}

impl Fold {
    /// С отбором видно всё найденное: сворачивать и раскрывать руками нечего.
    pub fn filtering(&self) -> bool {
        self.filter != Filter::All || !self.find.is_empty()
    }

    fn keeps(&self, t: &Task) -> bool {
        self.keep.contains(&t.is.id)
    }
}

/// ID строки группы: префикс метки, поэтому с ID задачи его не спутать.
const GROUP_ROW: &str = "group:";

/// Имя группы, если это ID строки группы; пустое — «без группы».
pub fn group_of(id: &str) -> Option<&str> {
    id.strip_prefix(GROUP_ROW)
}

/// Что с задачей, коротко: по этому считают и красят, подробности — в словах.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    /// Нужен человек.
    Yours,
    Works,
    Ready,
    /// Держит другая задача или что-то ещё: разделом стоит только то, что не под кем поставить.
    Waits,
    /// Дело самого человека: агент его не сделает.
    Own,
    /// Отложена или убрана из очереди: без человека не начнётся.
    Later,
    Done,
}

impl Mark {
    /// Разделы вида по состоянию, сверху вниз.
    pub const ALL: [Self; 7] = [Self::Yours, Self::Works, Self::Ready, Self::Waits, Self::Own, Self::Later, Self::Done];

    /// ID строки раздела.
    pub fn id(self) -> &'static str {
        match self {
            Self::Yours => "state:yours",
            Self::Works => "state:works",
            Self::Ready => "state:ready",
            Self::Waits => "state:waits",
            Self::Own => "state:own",
            Self::Later => "state:later",
            Self::Done => "state:done",
        }
    }

    /// Такую задачу не прячет ни одна свёртка этапа.
    fn pinned(self) -> bool {
        matches!(self, Self::Yours | Self::Works | Self::Own)
    }
}

/// Сколько в этапе задач, кроме тех, что в работе и ждут человека: их видно и в свёрнутом.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Counts {
    pub ready: usize,
    pub waiting: usize,
    pub later: usize,
    pub closed: usize,
}

/// Строка списка; `under` — ID шапки, под которой она стоит.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    /// Итог прошлой очереди: его ставит первым экран.
    Past,
    /// Раздел бэклога.
    Shelf(Shelf),
    /// Раздел вида по состоянию. `why` — причина, одна на все его задачи: в их строках её нет.
    Part {
        mark: Mark,
        count: usize,
        open: bool,
        why: String,
    },
    /// Этап или группа.
    Spec {
        id: String,
        title: String,
        open: bool,
        counts: Counts,
    },
    Task {
        under: String,
        id: String,
        /// Номер без имени проекта, общего для всех.
        number: String,
        title: String,
        mark: Mark,
        /// Что с ней; пусто, если это уже сказала шапка.
        words: String,
        /// Название этапа, когда его не видно по шапке.
        stage: String,
        /// На сколько ступеней она под той, что её держит; 0 — стоит сама.
        depth: usize,
    },
    More {
        under: String,
        count: usize,
        open: bool,
    },
}

impl Row {
    /// Чем строка отличается от других: свой ID и шапка, под которой она стоит.
    pub fn key(&self) -> (&str, &str) {
        match self {
            Self::Past => ("past:", "past:"),
            Self::Shelf(shelf) => (shelf.id(), shelf.id()),
            Self::Part { mark, .. } => (mark.id(), mark.id()),
            Self::Spec { id, .. } => (id, id),
            Self::Task { under, id, .. } => (id, under),
            Self::More { under, .. } => ("more:", under),
        }
    }

    /// Шапка: раздел, этап или группа.
    pub fn head(&self) -> bool {
        matches!(self, Self::Part { .. } | Self::Spec { .. } | Self::Shelf(_))
    }
}

/// Слова о задаче в её строке и в заголовке раздела, когда они одни на всех. Пустые — всё сказало
/// название раздела.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Said {
    row: String,
    head: String,
}

impl<T: Into<String>> From<T> for Said {
    fn from(text: T) -> Self {
        let row = text.into();
        Self { head: row.clone(), row }
    }
}

#[derive(Clone)]
struct Task<'a> {
    is: &'a Issue,
    number: &'a str,
    /// ID и название этапа; пустые — задача сама по себе.
    spec: &'a str,
    stage: &'a str,
    mark: Mark,
    said: Said,
    /// Раздел, где она стоит, когда поставить не под кем.
    home: Mark,
    /// Открытые блокеры, когда из-за них задача и ждёт.
    holds: Vec<&'a str>,
}

impl Task<'_> {
    fn row(&self, under: &str, words: String, stage: &str) -> Row {
        Row::Task {
            under: under.to_owned(),
            id: self.is.id.clone(),
            number: self.number.to_owned(),
            title: own_title(self.is).to_owned(),
            mark: self.mark,
            words,
            stage: stage.to_owned(),
            depth: 0,
        }
    }

    /// Слова в разделе: «сделайте сами» уже сказано его названием.
    fn in_part(&self) -> Said {
        if self.said.row == words::DO_IT { Said::default() } else { self.said.clone() }
    }

    /// Строка под задачей `parent`: справа только те, кто держит её ещё.
    fn under_task(&self, mark: Mark, parent: &str, depth: usize) -> Row {
        let same = &self.is.id[..self.is.id.len() - self.number.len()];
        let others = self.holds.iter().filter(|id| **id != parent);
        let others: Vec<_> = others.map(|id| id.strip_prefix(same).unwrap_or(id)).collect();
        let mut row = self.row(mark.id(), words::also_waits(&others), self.stage);
        if let Row::Task { depth: at, .. } = &mut row {
            *at = depth;
        }
        row
    }

    /// Слова там, где раздела рядом нет: состояние называет сама строка.
    fn alone(&self) -> String {
        match self.mark {
            _ if self.said.row == words::WORKS_ELSEWHERE => words::at_work(&self.said.row),
            Mark::Ready | Mark::Later | Mark::Done if self.said.row.is_empty() => words::state(self.mark).to_owned(),
            _ => self.said.row.clone(),
        }
    }
}

/// Этап или группа со своими задачами.
struct Bunch<'a> {
    id: String,
    title: String,
    tasks: Vec<Task<'a>>,
}

/// У кого сейчас задача. Один ответ на всех: путь, карточка, список и `status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stand {
    /// Идущая очередь ждёт проверку безопасности коммита.
    Reviewing,
    /// Идущая очередь проверяет и вливает сданное.
    Checking,
    /// Ход сессии закончен, а проверять некому или нечего.
    Over,
    Open,
}

/// По чему это решается.
#[derive(Debug, Clone, Copy, Default)]
pub struct Signs {
    /// Ведёт ли очередь кто-нибудь: прерванная оставляет в записи и ожидание, и отметки проверок.
    pub running: bool,
    pub reviewing: bool,
    /// Работу за сессию сдал человек. Это ни конец хода, ни причина молчать: занятую сессию очередь ждёт.
    pub by_person: bool,
    /// Конец хода по журналу: слово READY или просто конец.
    pub ready: bool,
    pub ended: bool,
    /// Агент по списку Claude Code занят или ждёт разрешения.
    pub busy: bool,
    /// Идёт то, что сессия сама пустила в фон: без READY она продолжит, когда оно кончится.
    pub background: bool,
    /// Последняя отметка времени.
    pub phase: Option<Phase>,
}

impl Signs {
    /// Собирает признаки для всех, кто спрашивает: список, экран и `status`. Журналу уже сказана
    /// отметка хука ([`Journal::stopped`]).
    pub fn of(
        queue: Option<&Queue>,
        id: &str,
        running: bool,
        journal: Option<&Journal>,
        agent: Option<&Agent>,
        phase: Option<Phase>,
    ) -> Self {
        Self {
            running,
            reviewing: queue.is_some_and(|q| q.reviewing.contains(id)),
            by_person: queue.is_some_and(|q| q.handed.contains(id)),
            ready: journal.is_some_and(Journal::ready),
            ended: journal.is_some_and(Journal::ended),
            busy: matches!(agent.map(Agent::state), Some(State::Working | State::Waiting)),
            // Свои команды сессии умирают вместе с её процессом.
            background: agent.is_some_and(|a| a.pid.is_some()) && journal.is_some_and(Journal::has_background),
            phase,
        }
    }

    pub fn stand(&self) -> Stand {
        let checks = matches!(self.phase, Some(Phase::Checks | Phase::Accept | Phase::Merge));
        if self.running && self.reviewing {
            Stand::Reviewing
        } else if self.running && (checks || self.ready || self.by_person && !self.busy) {
            Stand::Checking
        } else if self.ready || self.ended && !(self.busy && self.background) {
            Stand::Over
        } else {
            Stand::Open
        }
    }
}

/// Что о задачах знают очередь, Claude Code, журналы сессий и доска: по этому слова точнее тех,
/// что видны по beads. Зовут и экран, и `bdvr list`.
#[derive(Clone, Copy)]
pub struct Known<'a> {
    pub queue: Option<&'a Queue>,
    /// Ведёт ли очередь кто-нибудь: прерванная оставляет в записи то, чего ждала.
    pub running: bool,
    pub agents: &'a [Agent],
    /// По сессиям.
    pub journals: &'a HashMap<String, Journal>,
    /// Запись о задержках переживает процесс очереди: пока её никто не ведёт, здесь пусто.
    pub delays: &'a [Delay],
    /// Отметки времени по задачам; без идущей очереди не нужны.
    pub marks: &'a HashMap<String, Vec<Timed>>,
    pub sleeps: &'a [Sleep],
    pub now: Timestamp,
}

impl<'a> Known<'a> {
    pub fn session(&self, id: &str) -> Option<&'a str> {
        let queue = self.queue?;
        let job = queue.job(id).and_then(|j| j.session.as_deref());
        job.or_else(|| queue.parked(id)?.session.as_deref())
    }

    /// Живая сессия задачи в списке Claude Code.
    pub fn agent(&self, id: &str) -> Option<&'a Agent> {
        let session = self.session(id)?;
        self.agents.iter().find(|a| a.id == session)
    }

    pub fn journal(&self, id: &str) -> Option<&'a Journal> {
        self.journals.get(self.session(id)?)
    }

    pub fn delay(&self, id: &str) -> Option<&'a Delay> {
        self.delays.iter().find(|d| d.tasks.iter().any(|t| t == id))
    }

    /// Сколько назад агент задачи писал в журнал; сон компьютера не в счёт.
    pub fn quiet(&self, id: &str) -> Option<SignedDuration> {
        let at = self.journal(id)?.active()?;
        Some(self.now.duration_since(at) - spans::asleep(self.sleeps, at, self.now))
    }

    pub fn stand(&self, id: &str) -> Stand {
        let phase = self.marks.get(id).and_then(|m| m.last()).map(|m| m.phase);
        Signs::of(self.queue, id, self.running, self.journal(id), self.agent(id), phase).stand()
    }

    /// Занятый агент, который молчит, а хода не кончил.
    pub fn silent(&self, id: &str) -> Option<SignedDuration> {
        let busy = self.agent(id).is_some_and(|a| a.state() == State::Working);
        self.quiet(id).filter(|quiet| busy && self.stand(id) == Stand::Open && *quiet >= SILENT)
    }

    /// Слова точнее `said`: сдана, молчит, ждёт лимита или места.
    pub fn closer(&self, id: &str, mark: Mark, said: &str) -> Option<String> {
        // Сданный ход список сессий показывает занятым ещё минуту и дольше, а законченную и пропавшую
        // из него сессию зовёт запускающейся.
        let stale = said == words::AGENT_WORKS || said == words::SESSION_STARTS;
        match self.stand(id) {
            Stand::Reviewing => Some(words::REVIEWING.into()),
            Stand::Checking if stale || said == words::TURN_OVER => Some(words::QUEUE_CHECKS.into()),
            Stand::Over if stale => Some(words::TURN_OVER.into()),
            _ if said == words::AGENT_WORKS => self.silent(id).map(words::silent),
            _ if mark == Mark::Ready => self.delay(id).map(|d| words::delayed_task(&d.why)),
            _ => None,
        }
    }
}

/// Незакрытая задача без разделов и свёрток.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub id: String,
    pub title: String,
    pub priority: i64,
    /// Отложенную и убранную из очереди отличает [`Mark::Later`].
    pub mark: Mark,
    /// Раздел, где она стоит, когда поставить не под кем.
    pub home: Mark,
    pub words: String,
    /// Открытые блокеры, свои и того, в чём она лежит; только когда из-за них задача и ждёт.
    pub waits_for: Vec<String>,
}

/// Все незакрытые задачи списка, каждая по разу, в порядке `bdvr next`.
pub fn flat(forest: &Forest, known: &Known) -> Vec<Line> {
    let all = tasks(forest, known.queue, known.agents, |id, mark, said| known.closer(id, mark, said));
    let line = |t: Task| Line {
        id: t.is.id.clone(),
        title: t.is.title.clone(),
        priority: t.is.priority,
        mark: t.mark,
        words: t.alone(),
        home: t.home,
        waits_for: t.holds.iter().map(|&id| id.to_owned()).collect(),
    };
    all.into_iter().filter(|t| t.mark != Mark::Done).map(line).collect()
}

/// Строки списка. `closer` — слова о задаче точнее здешних: журналы сессий и доску знает только экран.
pub fn rows(
    forest: &Forest,
    queue: Option<&Queue>,
    agents: &[Agent],
    view: &Fold,
    closer: impl Fn(&str, Mark, &str) -> Option<String>,
) -> Vec<Row> {
    let tasks = sifted(tasks(forest, queue, agents, closer), view, false);
    if view.filter == Filter::Backlog {
        let find = view.find.to_lowercase();
        return backlog(forest, tasks, |text: &str| text.to_lowercase().contains(&find));
    }
    match view.by {
        By::State | By::Board => by_state(&tasks, view),
        By::Specs => by_bunch(by_spec(forest, tasks), view),
        By::Groups => by_bunch(by_group(forest, &tasks), view),
    }
}

/// То, что прошло фильтр и поиск. В бэклоге эпики ищут отдельно, поэтому поиск там свой.
fn sifted<'a>(mut tasks: Vec<Task<'a>>, view: &Fold, columns: bool) -> Vec<Task<'a>> {
    // Выбранная, пока на неё смотрят, доделалась: из-под курсора не уходит.
    // Под другим фильтром сделанной не место.
    let finished = |t: &Task| t.home == Mark::Done && view.filter == Filter::All && view.keeps(t);
    // У колонок есть своя «Готово». Вид `board` в узком окне рисуется списком, и там её нет.
    let column = |t: &Task| columns && t.home == Mark::Done && view.filter == Filter::All;
    tasks.retain(|t| view.filter.takes(t.home) || finished(t) || column(t));
    let find = view.find.to_lowercase();
    let has = |text: &str| text.to_lowercase().contains(&find);
    if !find.is_empty() && view.filter != Filter::Backlog {
        // Найденный по названию этап показывает все свои задачи.
        let whole = |t: &Task| !t.spec.is_empty() && (has(t.spec) || has(t.stage));
        tasks.retain(|t| has(&t.is.id) || has(&t.is.title) || whole(t));
    }
    tasks
}

/// Колонка канбана, слева направо.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Column {
    Yours,
    Next,
    Works,
    Checks,
    Done,
}

impl Column {
    pub const ALL: [Self; 5] = [Self::Yours, Self::Next, Self::Works, Self::Checks, Self::Done];

    /// Колонка строки по её `under`: сама колонка или часть внутри неё.
    pub fn of(under: &str) -> Option<Self> {
        match under {
            YOURS | OWN => Some(Self::Yours),
            NEXT | OUTSIDE => Some(Self::Next),
            WORKS => Some(Self::Works),
            CHECKS => Some(Self::Checks),
            DONE | EARLIER => Some(Self::Done),
            _ => None,
        }
    }
}

const YOURS: &str = "column:yours";
/// Нижняя часть «Нужны вы»: дела самого человека.
pub const OWN: &str = "column:own";
const NEXT: &str = "column:next";
/// Нижняя часть «Дальше»: задачи не этой очереди.
pub const OUTSIDE: &str = "column:outside";
const WORKS: &str = "column:works";
const CHECKS: &str = "column:checks";
const DONE: &str = "column:done";
/// Сделанное раньше этой очереди: свёрнуто под «раньше N».
const EARLIER: &str = "column:earlier";

/// Что о задачах знает только экран.
pub struct Stages<'a> {
    /// Задача этой очереди; без очереди — любая.
    pub queued: &'a dyn Fn(&str) -> bool,
    /// Сделана этой очередью.
    pub finished: &'a dyn Fn(&Issue) -> bool,
    /// Работу проверяют или вливают.
    pub checking: &'a dyn Fn(&str) -> bool,
}

/// Строки канбана по колонкам сверху вниз: те же задачи, что в списке, и сделанные. Шапок в них нет:
/// колонку и часть в ней называет `under`.
pub fn board(
    forest: &Forest,
    queue: Option<&Queue>,
    agents: &[Agent],
    view: &Fold,
    closer: impl Fn(&str, Mark, &str) -> Option<String>,
    stages: Stages,
) -> Vec<Row> {
    let tasks = sifted(tasks(forest, queue, agents, closer), view, true);
    let place = |t: &Task| match t.home {
        Mark::Yours => YOURS,
        Mark::Own => OWN,
        Mark::Ready | Mark::Waits if (stages.queued)(&t.is.id) => NEXT,
        Mark::Ready | Mark::Waits => OUTSIDE,
        Mark::Works if (stages.checking)(&t.is.id) => CHECKS,
        Mark::Works => WORKS,
        Mark::Done if (stages.finished)(t.is) => DONE,
        Mark::Done => EARLIER,
        // Отложенные живут в бэклоге.
        Mark::Later => "",
    };
    // Справа в карточке: вопрос, шаг или то, чего задача ждёт, — без названия раздела рядом.
    let row = |t: &Task, under: &str| {
        let words = match t.home {
            Mark::Waits | Mark::Own if !t.holds.is_empty() => {
                let same = &t.is.id[..t.is.id.len() - t.number.len()];
                let first = t.holds[0].strip_prefix(same).unwrap_or(t.holds[0]);
                words::after(first, t.holds.len() - 1)
            }
            _ => t.alone(),
        };
        t.row(under, words, "")
    };
    let mut out = Vec::new();
    for part in [YOURS, OWN, NEXT, OUTSIDE, WORKS, CHECKS, DONE, EARLIER] {
        let mut inside: Vec<&Task> = tasks.iter().filter(|t| place(t) == part).collect();
        if matches!(part, DONE | EARLIER) {
            inside.sort_by_key(|t| Reverse(t.is.closed_at));
        }
        if part != EARLIER {
            out.extend(inside.into_iter().map(|t| row(t, part)));
        } else if !inside.is_empty() {
            let open = view.filtering() || view.more.contains(DONE);
            if !view.filtering() {
                out.push(Row::More { under: DONE.to_owned(), count: inside.len(), open });
            }
            out.extend(inside.into_iter().filter(|t| open || view.keeps(t)).map(|t| row(t, part)));
        }
    }
    out
}

/// Бэклог: отложенные эпики с числом задач внутри, затем отложенные задачи и баги вне их. `has` — поиск.
fn backlog(forest: &Forest, tasks: Vec<Task>, has: impl Fn(&str) -> bool) -> Vec<Row> {
    let listed = forest.listed();
    let same = prefix(&listed);
    let epics = forest.shelved_epics();
    let inside: Vec<Vec<&str>> = epics.iter().map(|&id| forest.inside(id)).collect();
    let found = |id: &str| has(id) || forest.get(id).is_some_and(|x| has(&x.title));
    let shown: Vec<usize> =
        (0..epics.len()).filter(|&i| found(epics[i]) || inside[i].iter().any(|id| found(id))).collect();
    let keys: Vec<_> = shown.iter().map(|&i| (epics[i], Mark::Later, forest.waits_for(epics[i]))).collect();
    let mut out = Vec::new();
    for place in arrange(&keys) {
        let i = shown[place.at];
        let Some(is) = forest.get(epics[i]) else { continue };
        let count =
            inside[i].iter().filter(|id| forest.is_task(id)).filter(|id| forest.get(id).is_some_and(|x| !x.closed()));
        out.push(Row::Task {
            under: Shelf::Epics.id().to_owned(),
            id: is.id.clone(),
            number: is.id.strip_prefix(same).unwrap_or(&is.id).to_owned(),
            title: own_title(is).to_owned(),
            mark: Mark::Later,
            words: words::inside(count.count()),
            stage: String::new(),
            depth: place.depth,
        });
    }
    if !out.is_empty() {
        out.insert(0, Row::Shelf(Shelf::Epics));
    }

    let held: HashSet<&str> = epics.iter().copied().chain(inside.iter().flatten().copied()).collect();
    let loose = tasks.iter().filter(|t| !held.contains(t.is.id.as_str()));
    let loose = loose.filter(|t| has(&t.is.id) || has(&t.is.title) || has(t.stage));
    let (bugs, rest): (Vec<_>, Vec<_>) = loose.partition(|t| t.is.issue_type == "bug");
    for (shelf, tasks) in [(Shelf::Tasks, rest), (Shelf::Bugs, bugs)] {
        if !tasks.is_empty() {
            out.push(Row::Shelf(shelf));
        }
        // «отложена» уже сказано тем, что это бэклог; убранную из очереди называют.
        out.extend(tasks.into_iter().map(|t| t.row(shelf.id(), t.said.row.clone(), t.stage)));
    }
    out
}

/// Место задачи в виде по состоянию.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    /// Номер задачи в переданном списке.
    pub at: usize,
    /// Раздел: её собственный или той, под которой она стоит.
    pub part: Mark,
    pub depth: usize,
    /// Номер той, под которой она стоит.
    pub under: Option<usize>,
}

/// Расставляет задачи по разделам: удержанная другой встаёт под ней, держат несколько — под той, что
/// раньше на экране. На входе ID, раздел и блокеры, в порядке `bdvr next`; так же ставит и `bdvr list`.
pub fn arrange(tasks: &[(&str, Mark, Vec<&str>)]) -> Vec<Place> {
    let place: HashMap<&str, usize> = tasks.iter().enumerate().map(|(i, t)| (t.0, i)).collect();
    let mut held: Vec<Vec<usize>> = vec![Vec::new(); tasks.len()];
    let mut root = vec![true; tasks.len()];
    for (i, (_, _, blockers)) in tasks.iter().enumerate() {
        for &b in blockers.iter().filter_map(|b| place.get(b)) {
            held[b].push(i);
            root[i] = false;
        }
    }
    // Задачи, что держат друг друга по кругу, ни под кем не окажутся: первая из них встаёт сама.
    let mut seen = vec![false; tasks.len()];
    let mut queue: Vec<usize> = (0..tasks.len()).filter(|&i| root[i]).collect();
    loop {
        while let Some(i) = queue.pop() {
            if !std::mem::replace(&mut seen[i], true) {
                queue.extend(&held[i]);
            }
        }
        let Some(lost) = seen.iter().position(|seen| !seen) else { break };
        root[lost] = true;
        queue.push(lost);
    }

    fn put(out: &mut Vec<Place>, taken: &mut [bool], held: &[Vec<usize>], place: Place) {
        out.push(place);
        let mine: Vec<usize> =
            held[place.at].iter().copied().filter(|&i| !std::mem::replace(&mut taken[i], true)).collect();
        for at in mine {
            put(out, taken, held, Place { at, depth: place.depth + 1, under: Some(place.at), ..place });
        }
    }
    let mut out = Vec::new();
    let mut taken = root.clone();
    for part in Mark::ALL {
        for at in (0..tasks.len()).filter(|&i| root[i] && tasks[i].1 == part) {
            put(&mut out, &mut taken, &held, Place { at, part, depth: 0, under: None });
        }
    }
    out
}

/// Разделы по состоянию; пустых нет. Свёрнуто только сделанное, пока его не попросят.
fn by_state(tasks: &[Task], view: &Fold) -> Vec<Row> {
    let keys: Vec<_> = tasks.iter().map(|t| (t.is.id.as_str(), t.home, t.holds.clone())).collect();
    let places = arrange(&keys);
    let mut out = Vec::new();
    for mark in Mark::ALL {
        let mut inside: Vec<Place> = places.iter().filter(|p| p.part == mark).copied().collect();
        // Число и общие слова — о тех, кто сам в этом разделе, а не стоит под ними.
        let own: Vec<Said> = inside.iter().filter(|p| p.depth == 0).map(|p| tasks[p.at].in_part()).collect();
        let Some(first) = own.first() else { continue };
        let why = if own.iter().all(|said| said == first) { first.head.clone() } else { String::new() };
        let shared = !why.is_empty();
        let usual = mark != Mark::Done;
        let open = view.filtering() || view.specs.get(mark.id()).copied().unwrap_or(usual);
        out.push(Row::Part { mark, count: own.len(), open, why });
        if mark == Mark::Done {
            // Среди сделанного ищут недавнее, а не место в очереди.
            inside.sort_by_key(|p| Reverse(tasks[p.at].is.closed_at));
        }
        for p in inside {
            let t = &tasks[p.at];
            if !open && !view.keeps(t) {
                continue;
            }
            // В свёрнутом разделе той, что держит, не видно: строка говорит за себя.
            out.push(match p.under.filter(|_| open) {
                Some(parent) => t.under_task(mark, &tasks[parent].is.id, p.depth),
                None => {
                    let words = if shared && p.depth == 0 { String::new() } else { t.in_part().row };
                    t.row(mark.id(), words, t.stage)
                }
            });
        }
    }
    out
}

fn by_bunch(mut bunches: Vec<Bunch>, view: &Fold) -> Vec<Row> {
    bunches.retain(|b| !b.tasks.is_empty());
    let busy = |tasks: &[Task]| tasks.iter().any(|t| t.mark.pinned());
    let first = if bunches.iter().any(|b| busy(&b.tasks)) {
        None
    } else {
        bunches.iter().find(|b| b.tasks.iter().any(|t| t.mark == Mark::Ready)).map(|b| b.id.clone())
    };
    let mut out = Vec::new();
    for b in bunches {
        let open = view.filtering()
            || view.specs.get(&b.id).copied().unwrap_or_else(|| busy(&b.tasks) || first.as_ref() == Some(&b.id));
        put(&mut out, view, open, b);
    }
    out
}

/// Числа строки фильтров по порядку [`Filter::EVERY`]; свёртка и поиск на них не влияют.
pub fn chips(forest: &Forest, queue: Option<&Queue>, agents: &[Agent]) -> [usize; 8] {
    let tasks = tasks(forest, queue, agents, |_, _, _| None);
    Filter::EVERY.map(|filter| tasks.iter().filter(|t| filter.takes(t.home)).count())
}

/// Сколько задач в каждом непустом разделе: свёртка и отбор на это не влияют.
pub fn counts(forest: &Forest, queue: Option<&Queue>, agents: &[Agent]) -> Vec<(Mark, usize)> {
    let tasks = tasks(forest, queue, agents, |_, _, _| None);
    let count = |mark| (mark, tasks.iter().filter(|t| t.mark == mark).count());
    Mark::ALL.map(count).into_iter().filter(|(_, n)| *n > 0).collect()
}

/// Состояние одной задачи или этапа: карточка показывает тот же знак, что и строка.
pub fn mark(forest: &Forest, queue: Option<&Queue>, agents: &[Agent], is: &Issue) -> Mark {
    state(forest, queue, agents, is, |id| id).0
}

/// Начало номеров, одинаковое у всех: имя проекта занимало бы место названия задачи.
pub(crate) fn prefix<'a>(ids: &[&'a str]) -> &'a str {
    let Some(first) = ids.first() else { return "" };
    let starts = first.rmatch_indices('-').map(|(i, _)| &first[..=i]);
    starts.into_iter().find(|start| ids.iter().all(|id| id.starts_with(start))).unwrap_or_default()
}

/// Название без номера в начале («49. Заявка» у задачи 49): номер стоит рядом.
pub fn own_title(is: &Issue) -> &str {
    let number = is.id.rsplit('-').next().unwrap_or_default();
    let rest = is.title.strip_prefix(number).and_then(|rest| rest.strip_prefix(['.', ')', ':']));
    rest.and_then(|rest| rest.strip_prefix(' ')).filter(|rest| !rest.trim().is_empty()).unwrap_or(&is.title)
}

/// Всё, что стоит в списке, по порядку выполнения.
fn tasks<'a>(
    forest: &'a Forest,
    queue: Option<&Queue>,
    agents: &[Agent],
    closer: impl Fn(&str, Mark, &str) -> Option<String>,
) -> Vec<Task<'a>> {
    // Порядок `bdvr next`; отложенных в наборе нет, они встают после него.
    let order = forest.set(&Target::Project).unwrap_or_default().0;
    let place: HashMap<&str, usize> = order.iter().enumerate().map(|(i, r)| (r.id.as_str(), i)).collect();
    let mut all = forest.listed();
    let same = prefix(&all);
    let empty = forest.empty_epics();
    all.extend(&empty);
    all.sort_by_key(|id| place.get(id).copied().unwrap_or(usize::MAX));

    let mut out = Vec::new();
    for id in all {
        let Some(is) = forest.get(id) else { continue };
        let led = queue.is_some_and(|q| q.job(id).is_some() || q.parked(id).is_some());
        // Задачу с подзадачами очередь сама не берёт, но начатую прятать нельзя.
        if !forest.is_task(id) && !empty.contains(&id) && (is.closed() || !(led || is.status == Status::InProgress)) {
            continue;
        }
        let short = |id: &'a str| id.strip_prefix(same).unwrap_or(id);
        let (mark, said) = state(forest, queue, agents, is, short);
        let said = if empty.contains(&id) && matches!(forest.hold(id), Some(Hold::Container | Hold::Deferred(_))) {
            Said::from(words::EMPTY_EPIC)
        } else {
            said
        };
        let said = closer(id, mark, &said.row).map_or(said, Said::from);
        // Пустой эпик верхнего уровня — не этап самому себе: шапка повторила бы его строку.
        let spec = forest.spec(id).filter(|top| *top != id || !empty.contains(&id)).unwrap_or_default();
        let stage = forest.get(spec).filter(|top| top.id != is.id).map_or("", own_title);
        // У спрятанной на время merge или split свои слова с командой: блокеры их не заменяют.
        let holds = match forest.hold(id) {
            Some(Hold::Waits(_) | Hold::ParentWaits(..)) if mark == Mark::Waits => forest.waits_for(id),
            _ => Vec::new(),
        };
        let human = is.labels.iter().any(|l| l == HUMAN_LABEL);
        let home = if mark == Mark::Waits && human { Mark::Own } else { mark };
        out.push(Task { is, number: short(id), spec, stage, mark, said, home, holds });
    }
    out
}

/// Этапы по порядку ID, «Без этапа» — последними.
fn by_spec<'a>(forest: &'a Forest, tasks: Vec<Task<'a>>) -> Vec<Bunch<'a>> {
    let mut inside: HashMap<&str, Vec<Task>> = HashMap::new();
    for t in tasks {
        inside.entry(t.spec).or_default().push(t);
    }
    let mut ids: Vec<&str> = forest.roots_and_epics();
    ids.retain(|id| forest.spec(id) == Some(id));
    ids.push("");
    ids.into_iter()
        .filter_map(|id| {
            let tasks = inside.remove(id)?;
            let spec = forest.get(id);
            let title = spec.map_or(words::NO_SPEC, own_title).to_owned();
            Some(Bunch { id: id.to_owned(), title, tasks })
        })
        .collect()
}

/// Группы по именам, «Без группы» — последней; задача с двумя метками стоит под обеими.
fn by_group<'a>(forest: &Forest, tasks: &[Task<'a>]) -> Vec<Bunch<'a>> {
    let bunch = |(name, ids): (&str, Vec<&str>)| {
        let inside: HashSet<&str> = ids.into_iter().collect();
        let title = if name.is_empty() { words::NO_GROUP } else { name };
        let tasks = tasks.iter().filter(|t| inside.contains(t.is.id.as_str())).cloned().collect();
        Bunch { id: format!("{GROUP_ROW}{name}"), title: title.to_owned(), tasks }
    };
    forest.groups().into_iter().map(bunch).collect()
}

fn put(out: &mut Vec<Row>, view: &Fold, open: bool, bunch: Bunch) {
    let Bunch { id: under, title, tasks } = bunch;
    let count = |mark| tasks.iter().filter(|t| t.mark == mark).count();
    let counts = Counts {
        ready: count(Mark::Ready),
        waiting: count(Mark::Waits),
        later: count(Mark::Later),
        closed: count(Mark::Done),
    };
    out.push(Row::Spec { id: under.clone(), title, open, counts });

    let row = |t: Task| t.row(&under, t.alone(), "");
    let pinned = |t: &Task| t.mark.pinned() || view.keeps(t);
    // Найденное и отобранное идёт подряд, без «ещё».
    if view.filtering() {
        out.extend(tasks.into_iter().map(row));
        return;
    }
    if !open {
        out.extend(tasks.into_iter().filter(pinned).map(row));
        return;
    }
    let all = view.more.contains(&under);
    let mut hidden = 0;
    for (i, t) in tasks.into_iter().enumerate() {
        let far = i >= NEAREST && !pinned(&t);
        hidden += usize::from(far);
        if all || !far {
            out.push(row(t));
        }
    }
    if hidden > 0 {
        out.push(Row::More { under: under.clone(), count: hidden, open: all });
    }
}

/// Что с задачей сейчас: сначала то, что знает о ней очередь, потом то, что видно по bd.
fn state<'a>(
    forest: &'a Forest,
    queue: Option<&Queue>,
    agents: &[Agent],
    is: &Issue,
    short: impl Fn(&'a str) -> &'a str,
) -> (Mark, Said) {
    let say = |mark, words: &str| (mark, Said::from(words));
    if is.closed() {
        return (Mark::Done, Said::default());
    }
    if let Some(p) = queue.and_then(|q| q.parked(&is.id)) {
        let mark = if p.why.returns() { Mark::Works } else { Mark::Yours };
        return (mark, words::parked_task(&p.why).into());
    }
    if let Some((q, job)) = queue.and_then(|q| Some((q, q.job(&is.id)?))) {
        let agent = job.session.as_ref().and_then(|s| agents.iter().find(|a| &a.id == s));
        return match agent.map(Agent::state) {
            Some(State::Waiting) => say(Mark::Yours, words::ASKS_PERMISSION),
            _ if job.stopped && q.pause == Some(Pause::Stopped) => say(Mark::Yours, words::HALTED_BY_YOU),
            Some(State::Working) => say(Mark::Works, words::AGENT_WORKS),
            Some(_) => say(Mark::Works, words::TURN_OVER),
            None => say(Mark::Works, words::SESSION_STARTS),
        };
    }
    // Раньше статуса: сессию убранной остановили, а отметка «в работе» в bd могла остаться.
    if queue.is_some_and(|q| q.dropped.contains(&is.id)) {
        return say(Mark::Later, words::DROPPED);
    }
    let human = is.labels.iter().any(|l| l == HUMAN_LABEL);
    if is.status == Status::InProgress {
        return if human { say(Mark::Own, words::YOU_DO_IT) } else { say(Mark::Works, words::WORKS_ELSEWHERE) };
    }
    match forest.hold(&is.id) {
        None => (Mark::Ready, Said::default()),
        Some(Hold::Human) => say(Mark::Own, words::DO_IT),
        Some(Hold::Waits(_) | Hold::ParentWaits(..)) => {
            let all = forest.waits_for(&is.id);
            let first = short(all.first().copied().unwrap_or_default());
            let others = all.len().saturating_sub(1);
            (Mark::Waits, Said { row: words::waits_for(first, others), head: words::until_closed(first, others) })
        }
        Some(Hold::Deferred(_)) => (Mark::Later, Said::default()),
        Some(Hold::Status) => say(Mark::Waits, words::not_open()),
        Some(hold) => (Mark::Waits, words::hold(&hold).into()),
    }
}
