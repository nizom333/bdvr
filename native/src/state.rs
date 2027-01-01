//! Что показано и выбрано. О рисовании не знает: части окна читают отсюда и зовут эти методы.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::Instant;

use bdvr::list::Mark;
use bdvr::view::{Card, Land, Row, State as Done, StepName, View};
use bdvr_desk::act::{self, Act};
use bdvr_desk::projects::Project;
use gpui::{AppContext, Context, EventEmitter};
use jiff::Timestamp;

use crate::commands::undo;
use crate::{feed, words};

mod automation;
mod cleaner;
mod diffs;
mod digester;
mod history;
mod queue;
mod room;
mod seen;
mod starting;
mod tour;
mod windows;
mod writing;

pub use automation::{Automation, Held};
pub use cleaner::Cleaner;
pub use diffs::Diffs;
pub use digester::Digester;
use history::History;
pub use queue::Call;
use queue::Wish;
pub use room::Room;
use starting::Starting;
pub use starting::{Foretell, Watched};
pub(crate) use writing::Writing;

/// Каким видом показана очередь.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Pane {
    #[default]
    Scheme,
    Kanban,
    List,
}

impl Pane {
    /// Что уже нарисовано: остальных в переключателе нет. Новый вид добавляет себя сюда.
    const DRAWN: &[Pane] = &[Pane::Scheme, Pane::Kanban, Pane::List];
    /// Имя в файле, где помнится выбор.
    fn name(self) -> &'static str {
        match self {
            Self::Scheme => "scheme",
            Self::Kanban => "kanban",
            Self::List => "list",
        }
    }
}

/// Чья очередь слушает поручения; на снимках макета такой нет.
#[derive(Clone, PartialEq)]
pub struct Place {
    pub home: PathBuf,
    pub project: PathBuf,
}

/// Человек выбрал другой проект: кто читает доску, начинает читать эту.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Switch(pub PathBuf);

/// Что с последним поручением очереди.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Errand {
    Waiting,
    Accepted,
    /// Отказ словами для человека.
    Refused(String),
}

pub use seen::Foresee;
use seen::Seen;
pub use tour::Tour;

#[derive(Default)]
pub struct State {
    view: Option<View>,
    /// Пущенное по шкале время: каким окно было или станет.
    seen: Option<Seen>,
    /// Идёт «Показать путь»: на экране копия снимка.
    tour: Option<Tour>,
    picked: Option<String>,
    /// Виденные карточки: открытая раньше видна сразу.
    cards: HashMap<String, Card>,
    room: Room,
    rooms: &'static [Room],
    pane: Pane,
    panes: &'static [Pane],
    history: History,
    paused: Option<Wish<bool>>,
    called: Option<Wish<Call>>,
    /// Почему очередь отказала кнопке шапки.
    refused: Option<String>,
    order: Option<queue::Order>,
    inspector_hidden: bool,
    /// Рядом инспектору места нет; говорит окно перед кадром.
    tight: bool,
    /// Открыт поверх середины: только пока тесно, не запоминается.
    over: bool,
    /// Растёт с каждой просьбой найти: «Список» по разнице открывает поле.
    finding: u32,
    composing: u32,
    wake: Option<Sender<feed::Wake>>,
    place: Option<Place>,
    projects: Vec<Project>,
    errand: Option<Errand>,
    /// На снимках часы стоят: иначе прогноз и черта «сейчас» зависели бы от дня.
    clock: Option<Timestamp>,
    /// Растёт с каждым снимком: по нему часть окна видит, что пора пересчитать своё.
    shot: u64,
    starting: Starting,
    /// Изменения не из git проекта, а готовые.
    diffs: Option<std::sync::Arc<dyn Diffs>>,
    /// Уборка не этого проекта, а готовая.
    cleaner: Option<std::sync::Arc<dyn Cleaner>>,
    digester: Option<std::sync::Arc<dyn Digester>>,
    digest_week: bool,
    /// Автоматика не этого проекта, а готовая.
    automation: Option<std::sync::Arc<dyn Automation>>,
    /// Сколько раз окно переписывало настройки мимо их экранов.
    writes: u64,
    /// Открытая вкладка «Автоматики».
    auto_tab: usize,
    /// Отдельное окно: выбранная задача не меняется.
    pinned: bool,
    /// Терминалы не из проекта, а свои.
    terminals: Option<std::sync::Arc<dyn crate::session::Source>>,
}

impl EventEmitter<Switch> for State {}

impl State {
    pub fn new(wake: Option<Sender<feed::Wake>>, place: Option<Place>, clock: Option<Timestamp>) -> Self {
        let pane = place.as_ref().and_then(|p| remembered(&p.home)).unwrap_or_default();
        Self { wake, place, clock, pane, panes: Pane::DRAWN, rooms: Room::DRAWN, ..Self::default() }
    }

    pub fn errand(&self) -> Option<&Errand> {
        self.errand.as_ref()
    }

    pub fn place(&self) -> Option<&Place> {
        self.place.as_ref()
    }

    pub fn projects(&self) -> &[Project] {
        &self.projects
    }

    /// Проекты, из которых выбирают; список читает фоновый поток.
    pub fn list(&mut self, projects: Vec<Project>) {
        self.projects = projects;
    }

    /// Окно читает другой проект: всё виденное и выбранное — о прежнем.
    pub fn moved(&mut self, wake: Sender<feed::Wake>, place: Place) {
        (self.wake, self.place) = (Some(wake), Some(place));
        (self.view, self.picked, self.errand) = (None, None, None);
        (self.seen, self.tour) = (None, None);
        self.cards.clear();
        // Ответа прежней очереди не будет: нажатое в ней и пройденные задачи остаются там.
        (self.history, self.paused, self.called, self.refused) = Default::default();
        self.order = None;
        self.starting = Starting::default();
        self.room = Room::Queue;
        self.shot += 1;
    }

    /// Шлёт поручение из фонового потока. Пока прежнее без ответа, новое не уходит: двойное нажатие не должно
    /// передать дважды.
    /// `false` — не ушло: очереди нет или ждём ответа.
    #[must_use = "`false` — не ушло, ответа не будет: помечайте отправленным только после `true`"]
    pub fn send(&mut self, act: Act, cx: &mut Context<Self>) -> bool {
        if self.errand == Some(Errand::Waiting) {
            return false;
        }
        let sent = self.perform(act, cx, |state, refusal, _| {
            state.errand = Some(refusal.map_or(Errand::Accepted, Errand::Refused));
        });
        if sent {
            self.errand = Some(Errand::Waiting);
        }
        sent
    }

    /// Поручение мимо `send`: отказ получает тот, кто просил, и сам решает, где его показать.
    /// `then` получает отказ словами; `false` — посылать некуда.
    #[must_use = "`false` — не ушло, ответа не будет: помечайте отправленным только после `true`"]
    pub(crate) fn perform(
        &mut self,
        act: Act,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Option<String>, &mut Context<Self>) + 'static,
    ) -> bool {
        self.perform_heard(act, cx, |_, _| {}, then)
    }

    /// То же, но `heard` узнаёт, принято ли, и тогда, когда пока ждали выбрали другой проект: его зовут перед `then`.
    #[must_use = "`false` — не ушло, ответа не будет: помечайте отправленным только после `true`"]
    pub(crate) fn perform_heard(
        &mut self,
        act: Act,
        cx: &mut Context<Self>,
        heard: impl FnOnce(bool, &mut Context<Self>) + 'static,
        then: impl FnOnce(&mut Self, Option<String>, &mut Context<Self>) + 'static,
    ) -> bool {
        // Под пущенным временем и в показе на экране не настоящее: поручать по нему нечего.
        let real = self.seen.is_none() && self.tour.is_none();
        let Some(Place { home, project }) = self.place.clone().filter(|_| real) else { return false };
        cx.notify();
        // Чем его вернуть, видно только сейчас: в следующем снимке прежнего уже нет.
        let undo = undo::inverse(&act, self);
        // Поручение читает доску, задачи и git: окно этого не ждёт.
        let asked = project.clone();
        let done = cx.background_spawn(async move { act::perform(&home, &project, act) });
        cx.spawn(async move |state, cx| {
            let done = done.await;
            // Окно уже закрыто — ответ показывать некому.
            let _ = state.update(cx, |state, cx| {
                heard(done.is_ok(), cx);
                if let Some(step) = undo.filter(|_| done.is_ok()) {
                    undo::done(&asked, step, cx);
                }
                // Пока ждали, выбрали другой проект: ответ не о нём.
                if state.place.as_ref().is_none_or(|p| p.project != asked) {
                    return;
                }
                then(state, done.err().map(|refusal| words::refusal(&refusal)), cx);
                if let Some(wake) = &state.wake {
                    let _ = wake.send(feed::Wake::Reread(Instant::now()));
                }
                cx.notify();
            });
        })
        .detach();
        true
    }

    /// Записанное мимо `perform`: очереди пора перечитать доску.
    pub(crate) fn reread(&self) {
        if let Some(wake) = &self.wake {
            let _ = wake.send(feed::Wake::Reread(Instant::now()));
        }
    }

    /// Что показывать: настоящий снимок или тот, до которого пущено время.
    pub fn view(&self) -> Option<&View> {
        let toured = self.tour.as_ref().map(Tour::view);
        toured.or(self.seen.as_ref().map(|s| &s.view)).or(self.view.as_ref())
    }

    pub fn shot(&self) -> u64 {
        self.shot
    }

    /// Открытый вид; запомненный, которого ещё нет, — «Схема».
    pub fn pane(&self) -> Pane {
        if self.panes.contains(&self.pane) { self.pane } else { Pane::Scheme }
    }

    pub fn panes(&self) -> &'static [Pane] {
        self.panes
    }

    /// Какие виды есть в окне.
    pub fn draw(&mut self, panes: &'static [Pane]) {
        self.panes = panes;
    }

    pub fn open(&mut self, pane: Pane) {
        if !self.panes.contains(&pane) {
            return;
        }
        self.visit(|state| (state.room, state.pane) = (Room::Queue, pane));
        if let Some(Place { home, .. }) = &self.place {
            remember(home, pane);
        }
    }

    pub fn inspector_hidden(&self) -> bool {
        self.inspector_hidden
    }

    /// Запомненное с прошлого раза: ставится до первого снимка.
    pub(crate) fn keep_inspector_hidden(&mut self) {
        self.inspector_hidden = true;
    }

    pub fn toggle_inspector(&mut self) {
        // Без задачи его нет в окне: невидимое переключение всплыло бы потом.
        if !self.inspectable() {
            return;
        }
        if self.tight {
            self.over = !self.over;
        } else {
            self.inspector_hidden = !self.inspector_hidden;
        }
    }

    pub fn inspector_over(&self) -> bool {
        self.over
    }

    pub fn close_over(&mut self) {
        self.over = false;
    }

    /// `true` — в окне стало иначе и его пора нарисовать заново.
    pub fn squeeze(&mut self, tight: bool) -> bool {
        self.tight = tight;
        let stays = tight && self.inspectable();
        let closed = !stays && self.over;
        self.over &= stays;
        closed
    }

    pub fn picked(&self) -> Option<&str> {
        self.picked.as_deref()
    }

    /// Очередь на экране: на «Начать» — будущая.
    pub fn shown(&self) -> Option<&View> {
        if self.room == Room::Start { self.starting.view() } else { self.view() }
    }

    pub fn row(&self) -> Option<&Row> {
        let view = self.shown()?;
        let picked = |r: &&Row| Some(&r.id) == self.picked.as_ref();
        // В «Задачах» выбирают и то, чего нет в очереди.
        view.queue.iter().find(picked).or_else(|| (self.room == Room::Tasks).then(|| listed(view).find(picked))?)
    }

    /// Выбрано влитие эпика или группы: в очереди такой задачи нет.
    pub fn land(&self) -> Option<&Land> {
        let land = self.view()?.land.as_ref()?;
        (Some(&land.id) == self.picked.as_ref() && self.row().is_none()).then_some(land)
    }

    /// Чей путь по веткам показать: у влития эпика он тот же, что у любой задачи, ждущей вместе с ним.
    pub fn path_row(&self) -> Option<&Row> {
        self.row().or_else(|| {
            self.land()?;
            let waits = |r: &&Row| r.steps.iter().any(|s| s.name == StepName::Base && s.state == Done::You);
            self.view()?.queue.iter().find(waits)
        })
    }

    /// Карточка выбранной задачи, если её уже читали.
    pub fn card(&self) -> Option<&Card> {
        self.cards.get(self.picked.as_ref().filter(|_| self.tour.is_none())?)
    }

    /// Карточка, прочитанная раньше, чем её попросили.
    pub fn know(&mut self, card: Card) {
        self.cards.insert(card.id.clone(), card);
    }

    fn previewed(&self, id: &str) -> bool {
        self.room == Room::Start && self.row().is_some_and(|r| r.id == id)
    }

    fn browsed(&self, view: &View, id: &str) -> bool {
        self.room == Room::Tasks && listed(view).any(|r| r.id == id)
    }

    /// Новый снимок. Выбор остаётся; пропала задача — выбирается та, что ждёт человека, идёт или готова.
    pub fn show(&mut self, view: View) {
        // Выбранную на «Начать» снимок идущей очереди не сбивает.
        let lost = !self.pinned
            && self
                .picked
                .as_ref()
                .is_none_or(|id| !there(&view, id) && !self.previewed(id) && !self.browsed(&view, id));
        if let Some(id) = lost.then(|| first(&view)).flatten() {
            self.look(id);
        }
        self.settle(&view);
        if let Some(card) = &view.card {
            self.know(card.clone());
        }
        self.resee(&view);
        self.retour(&view);
        self.view = Some(view);
        self.shot += 1;
    }

    /// Человек выбрал задачу: прежнее место остаётся позади.
    pub fn pick(&mut self, id: String) {
        // Открыли задачу, пусть и ту, чей путь показывают: нужна она сама, с вопросом и карточкой.
        self.end_tour();
        self.visit(|state| state.look(id));
    }

    fn look(&mut self, id: String) {
        // Выбрали другую задачу: показ был не о ней.
        if self.tour.as_ref().is_some_and(|t| t.id != id) {
            self.end_tour();
            self.picked = None;
        }
        if let Some(wake) = &self.wake {
            // Слежка кончилась вместе с окном: спрашивать уже некого.
            let _ = wake.send(feed::Wake::Look(id.clone()));
        }
        self.picked = Some(id);
    }

    /// Соседняя задача списка.
    pub fn step(&mut self, by: isize) {
        let Some(view) = &self.view else { return };
        // Влитие эпика стоит в «Сейчас» перед задачами: его место — перед первой.
        let land = view.land.as_ref().map(|l| l.id.clone());
        let first = if land.is_some() { -1 } else { 0 };
        let at = view.queue.iter().position(|r| Some(&r.id) == self.picked.as_ref());
        let now = at.map_or(if land == self.picked { first } else { 0 }, |at| at as isize);
        let to = (now + by).min(view.queue.len() as isize - 1).max(first);
        let id = usize::try_from(to).map_or(land, |to| view.queue.get(to).map(|r| r.id.clone()));
        if let Some(id) = id {
            self.pick(id);
        }
    }
}

/// Строки таблицы «Задач»: разделы и сделанное.
fn listed(view: &View) -> impl Iterator<Item = &Row> {
    view.sections.iter().flat_map(|s| &s.rows).chain(&view.done)
}

/// Есть ли что выбрать под этим именем: задача очереди или влитие эпика.
fn there(view: &View, id: &str) -> bool {
    view.queue.iter().any(|r| r.id == id) || view.land.as_ref().is_some_and(|l| l.id == id)
}

/// Выбранный вид помнится между запусками, один на человека.
fn pane_file(home: &Path) -> PathBuf {
    home.join(".config/bdvr/native-view")
}

fn remembered(home: &Path) -> Option<Pane> {
    let name = std::fs::read_to_string(pane_file(home)).ok()?;
    [Pane::Scheme, Pane::Kanban, Pane::List].into_iter().find(|p| p.name() == name)
}

fn remember(home: &Path, pane: Pane) {
    let file = pane_file(home);
    // Не записалось — в следующий раз откроется прежний вид, и только.
    let _ = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(file, pane.name()));
}

/// Кого выбрать, когда выбирать не из чего: ждущую человека, идущую или готовую.
fn first(view: &View) -> Option<String> {
    let marked = [Mark::Yours, Mark::Works, Mark::Ready].iter().find_map(|m| view.queue.iter().find(|r| r.mark == *m));
    marked.or(view.queue.first()).map(|r| r.id.clone())
}
