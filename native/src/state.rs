//! Что показано и выбрано. О рисовании не знает: части окна читают отсюда и зовут эти методы.
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::Instant;

use bdvr::list::Mark;
use bdvr::view::{Card, Row, View};
use bdvr_desk::act::{self, Act};
use bdvr_desk::projects::Project;
use gpui::{AppContext, Context, EventEmitter};
use jiff::Timestamp;

use crate::{feed, words};

/// Что открыто посередине окна.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Pane {
    #[default]
    Scheme,
    Kanban,
    List,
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

#[derive(Default)]
pub struct State {
    view: Option<View>,
    picked: Option<String>,
    /// Виденные карточки: открытая раньше видна сразу.
    cards: HashMap<String, Card>,
    pane: Pane,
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
        Self { wake, place, clock, ..Self::default() }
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
        self.cards.clear();
        self.shot += 1;
    }

    /// Шлёт поручение из фонового потока. Пока прежнее без ответа, новое не уходит: двойное нажатие не должно
    /// передать дважды.
    /// `false` — не ушло: очереди нет или ждём ответа.
    pub fn send(&mut self, act: Act, cx: &mut Context<Self>) -> bool {
        let Some(Place { home, project }) = self.place.clone() else { return false };
        if self.errand == Some(Errand::Waiting) {
            return false;
        }
        self.errand = Some(Errand::Waiting);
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
                state.errand = Some(match done {
                    Ok(()) => Errand::Accepted,
                    Err(refusal) => Errand::Refused(words::refusal(&refusal)),
                });
                if let Some(wake) = &state.wake {
                    let _ = wake.send(feed::Wake::Reread(Instant::now()));
                }
                cx.notify();
            });
        })
        .detach();
        true
    }

    pub fn view(&self) -> Option<&View> {
        self.view.as_ref()
    }

    pub fn shot(&self) -> u64 {
        self.shot
    }

    pub fn pane(&self) -> Pane {
        self.pane
    }

    pub fn open(&mut self, pane: Pane) {
        self.pane = pane;
    }

    pub fn now(&self) -> Timestamp {
        self.clock.unwrap_or_else(Timestamp::now)
    }

    pub fn picked(&self) -> Option<&str> {
        self.picked.as_deref()
    }

    pub fn row(&self) -> Option<&Row> {
        self.view.as_ref()?.queue.iter().find(|r| Some(&r.id) == self.picked.as_ref())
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
                self.pick(id);
            }
        }
        if let Some(card) = &view.card {
            self.know(card.clone());
        }
        self.view = Some(view);
        self.shot += 1;
    }

    pub fn pick(&mut self, id: String) {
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
