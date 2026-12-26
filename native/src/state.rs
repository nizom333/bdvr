//! Что показано и выбрано. О рисовании не знает: части окна читают отсюда и зовут эти методы.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::Instant;

use bdvr::list::Mark;
use bdvr::view::{Card, Row, View};
use bdvr_desk::act::{self, Act};
use bdvr_desk::projects::Project;
use gpui::{AppContext, Context, EventEmitter};
use jiff::Timestamp;

use crate::{feed, words};

mod history;
mod queue;
mod seen;

use history::History;
pub use queue::Call;
use queue::Wish;

/// Что открыто посередине окна.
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
#[derive(Clone)]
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

#[derive(Default)]
pub struct State {
    view: Option<View>,
    /// Пущенное по шкале время: каким окно было или станет.
    seen: Option<Seen>,
    picked: Option<String>,
    /// Виденные карточки: открытая раньше видна сразу.
    cards: HashMap<String, Card>,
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
    wake: Option<Sender<feed::Wake>>,
    place: Option<Place>,
    projects: Vec<Project>,
    errand: Option<Errand>,
    /// На снимках часы стоят: иначе прогноз и черта «сейчас» зависели бы от дня.
    clock: Option<Timestamp>,
    /// Растёт с каждым снимком: по нему часть окна видит, что пора пересчитать своё.
    shot: u64,
}

impl EventEmitter<Switch> for State {}

impl State {
    pub fn new(wake: Option<Sender<feed::Wake>>, place: Option<Place>, clock: Option<Timestamp>) -> Self {
        let pane = place.as_ref().and_then(|p| remembered(&p.home)).unwrap_or_default();
        Self { wake, place, clock, pane, panes: Pane::DRAWN, ..Self::default() }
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
        self.seen = None;
        self.cards.clear();
        // Ответа прежней очереди не будет: нажатое в ней и пройденные задачи остаются там.
        (self.history, self.paused, self.called, self.refused) = Default::default();
        self.order = None;
        self.shot += 1;
    }

    /// Шлёт поручение из фонового потока. Пока прежнее без ответа, новое не уходит: двойное нажатие не должно
    /// передать дважды.
    /// `false` — не ушло: очереди нет или ждём ответа.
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

    /// `then` получает отказ словами; `false` — посылать некуда.
    fn perform(
        &mut self,
        act: Act,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Option<String>, &mut Context<Self>) + 'static,
    ) -> bool {
        // Под пущенным временем на экране не настоящее: поручать по нему нечего.
        let Some(Place { home, project }) = self.place.clone().filter(|_| self.seen.is_none()) else { return false };
        cx.notify();
        // Поручение читает доску, задачи и git: окно этого не ждёт.
        let asked = project.clone();
        let done = cx.background_spawn(async move { act::perform(&home, &project, act) });
        cx.spawn(async move |state, cx| {
            let done = done.await;
            // Окно уже закрыто — ответ показывать некому.
            let _ = state.update(cx, |state, cx| {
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

    /// Что показывать: настоящий снимок или тот, до которого пущено время.
    pub fn view(&self) -> Option<&View> {
        self.seen.as_ref().map(|s| &s.view).or(self.view.as_ref())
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
        self.visit(|state| state.pane = pane);
        if let Some(Place { home, .. }) = &self.place {
            remember(home, pane);
        }
    }

    pub fn inspector_hidden(&self) -> bool {
        self.inspector_hidden
    }

    pub fn toggle_inspector(&mut self) {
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
        let closed = !tight && self.over;
        self.over &= tight;
        closed
    }

    pub fn picked(&self) -> Option<&str> {
        self.picked.as_deref()
    }

    pub fn row(&self) -> Option<&Row> {
        self.view()?.queue.iter().find(|r| Some(&r.id) == self.picked.as_ref())
    }

    /// Карточка выбранной задачи, если её уже читали.
    pub fn card(&self) -> Option<&Card> {
        self.cards.get(self.picked.as_ref()?)
    }

    /// Карточка, прочитанная раньше, чем её попросили.
    pub fn know(&mut self, card: Card) {
        self.cards.insert(card.id.clone(), card);
    }

    /// Новый снимок. Выбор остаётся; пропала задача — выбирается та, что ждёт человека, идёт или готова.
    pub fn show(&mut self, view: View) {
        let there =
            |id: &String| view.queue.iter().any(|r| r.id == *id) || view.land.as_ref().is_some_and(|l| l.id == *id);
        if self.picked.as_ref().is_none_or(|id| !there(id)) {
            let first =
                [Mark::Yours, Mark::Works, Mark::Ready].iter().find_map(|m| view.queue.iter().find(|r| r.mark == *m));
            if let Some(id) = first.or(view.queue.first()).map(|r| r.id.clone()) {
                self.look(id);
            }
        }
        self.settle(&view);
        if let Some(card) = &view.card {
            self.know(card.clone());
        }
        self.resee(&view);
        self.view = Some(view);
        self.shot += 1;
    }

    /// Человек выбрал задачу: прежнее место остаётся позади.
    pub fn pick(&mut self, id: String) {
        self.visit(|state| state.look(id));
    }

    fn look(&mut self, id: String) {
        if let Some(wake) = &self.wake {
            // Слежка кончилась вместе с окном: спрашивать уже некого.
            let _ = wake.send(feed::Wake::Look(id.clone()));
        }
        self.picked = Some(id);
    }

    /// Соседняя задача списка.
    pub fn step(&mut self, by: isize) {
        let Some(view) = &self.view else { return };
        let now = view.queue.iter().position(|r| Some(&r.id) == self.picked.as_ref()).unwrap_or(0) as isize;
        let to = (now + by).clamp(0, view.queue.len() as isize - 1) as usize;
        if let Some(id) = view.queue.get(to).map(|r| r.id.clone()) {
            self.pick(id);
        }
    }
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
