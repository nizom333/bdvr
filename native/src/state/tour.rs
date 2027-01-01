//! Показ пути: выбранная задача проходит все свои шаги на копии снимка; настоящий не меняется, поручения не уходят.
use bdvr::list::Mark;
use bdvr::view::{Mode, Row, State as Done, StepName, View};

use super::{Room, State};
use crate::tour::words::{self, Told};

/// Шаги, что задача проходит сама; остальные — вся очередь вместе.
const OWN: [StepName; 4] = [StepName::Code, StepName::Check, StepName::Accept, StepName::Merge];

pub struct Tour {
    pub id: String,
    pub number: String,
    pub steps: Vec<StepName>,
    pub at: usize,
    pub play: bool,
    view: View,
    /// Что было выбрано до показа.
    was: Option<String>,
}

impl Tour {
    pub(super) fn view(&self) -> &View {
        &self.view
    }

    pub fn name(&self) -> StepName {
        self.steps[self.at]
    }

    /// Ждёт ли очередь человека на этом шаге.
    pub fn stops(&self) -> bool {
        let row = self.view.queue.iter().find(|r| r.id == self.id);
        stops(&self.view, row, self.name())
    }
}

fn stops(view: &View, row: Option<&Row>, step: StepName) -> bool {
    view.road.stops.contains(&step) || row.is_some_and(|r| r.stops.contains(&step))
}

/// Задача, чей путь показывать: выбранная, а у неё шагов нет — первая, у которой есть.
fn subject<'a>(view: &'a View, picked: Option<&str>) -> Option<&'a Row> {
    let walks = |r: &&Row| !r.steps.is_empty();
    let chosen = view.queue.iter().filter(walks).find(|r| Some(r.id.as_str()) == picked);
    chosen.or_else(|| view.queue.iter().find(walks))
}

/// Снимок, каким он был бы на шаге `at` задачи `id`.
fn staged(real: &View, id: &str, steps: &[StepName], at: usize) -> View {
    let mut view = real.clone();
    view.land = None;
    let now = steps[at];
    let whole = !OWN.contains(&now);
    let state_of = |name| match steps.iter().position(|s| *s == name) {
        Some(i) if i < at => Done::Done,
        Some(i) if i == at => Done::Now,
        _ => Done::Ahead,
    };
    for i in 0..view.queue.len() {
        let row = &view.queue[i];
        let toured = row.id == id;
        let said = toured.then(|| {
            let told = Told::of(&view, stops(&view, Some(row), now));
            words::first(&words::tell(now, told).0)
        });
        let row = &mut view.queue[i];
        for step in &mut row.steps {
            // Чужие собственные шаги настоящие, пока очередь не дошла до общих.
            if toured || !OWN.contains(&step.name) {
                step.state = state_of(step.name);
            } else if whole {
                step.state = Done::Done;
            }
        }
        let Some(said) = said else { continue };
        let own = OWN.iter().position(|s| *s == now).unwrap_or(OWN.len());
        (row.step, row.mark, row.words) = (Some(own as u8), Mark::Works, said);
        row.program = now != StepName::Code && now != StepName::Review;
        (row.mode, row.asks, row.paused, row.mine) = (Mode::Auto, false, None, None);
        (row.session, row.retry, row.take, row.defer) = (None, None, false, false);
    }
    view
}

impl State {
    pub fn tour(&self) -> Option<&Tour> {
        self.tour.as_ref()
    }

    /// Есть ли чей путь показывать.
    pub fn can_tour(&self) -> bool {
        // В отдельном окне задачи нет ни клавиш показа, ни его колонки: закончить показ там нечем.
        !self.pinned
            && self.room == Room::Queue
            && self.view.as_ref().is_some_and(|v| subject(v, self.picked()).is_some())
    }

    /// `play` — сразу идти самому.
    pub fn start_tour(&mut self, play: bool) {
        if !self.can_tour() || self.tour.is_some() {
            return;
        }
        self.see(None);
        let Some(view) = self.view.as_ref() else { return };
        let Some(row) = subject(view, self.picked()) else { return };
        let steps: Vec<StepName> = row.steps.iter().map(|s| s.name).collect();
        let (id, number) = (row.id.clone(), row.number.clone());
        let view = staged(view, &id, &steps, 0);
        let was = self.picked.replace(id.clone());
        self.tour = Some(Tour { id, number, steps, at: 0, play, view, was });
        self.shot += 1;
    }

    /// На `by` шагов вперёд или назад; с краёв дальше некуда.
    pub fn tour_move(&mut self, by: isize) {
        let at = self.tour.as_ref().map(|t| t.at.saturating_add_signed(by).min(t.steps.len() - 1));
        if let Some(at) = at {
            self.tour_to(at);
        }
    }

    fn tour_to(&mut self, at: usize) {
        let (Some(tour), Some(real)) = (self.tour.as_mut(), self.view.as_ref()) else { return };
        tour.at = at;
        tour.play &= at + 1 < tour.steps.len();
        tour.view = staged(real, &tour.id, &tour.steps, at);
        self.shot += 1;
    }

    /// Пустить или остановить; с конца начинает сначала.
    pub fn tour_play(&mut self, play: bool) {
        let Some(tour) = self.tour.as_mut() else { return };
        tour.play = play;
        if play && tour.at + 1 == tour.steps.len() {
            self.tour_to(0);
        }
    }

    pub fn end_tour(&mut self) {
        if let Some(tour) = self.tour.take() {
            self.picked = tour.was;
            self.shot += 1;
        }
    }

    /// Пришёл свежий снимок: показ строится на нём, а без своей задачи кончается.
    pub(super) fn retour(&mut self, view: &View) {
        let Some(tour) = self.tour.as_mut() else { return };
        if view.queue.iter().any(|r| r.id == tour.id) {
            tour.view = staged(view, &tour.id, &tour.steps, tour.at);
        } else {
            self.end_tour();
        }
    }
}
