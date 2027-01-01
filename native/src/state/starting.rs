//! Начало эпика или группы: что выбрано и что будет. Прогноз считает фоновый поток, и пока он считает, виден прежний.
use std::sync::Arc;

use bdvr::check::Fix;
use bdvr::compose::{Draft, Part, Proposal};
use bdvr::forecast::Forecast;
use bdvr::forest::Target;
use bdvr::view::{Start, Variant, View};
use bdvr_desk::act::{Act, Refusal};
use bdvr_desk::{create, fixes};
use gpui::{AppContext, Context};
use jiff::Timestamp;

use super::{Call, Place, Room, State};
use crate::words;

/// Откуда экран берёт будущее: окно — из снимка очереди, тесты и снимки — из готовых данных.
pub trait Foretell: Send + Sync {
    fn start(&self, target: &Target, at: Option<Timestamp>) -> Option<Start>;
    /// Что дешёвая модель предлагает в критерии задачи.
    fn propose(&self, issue: &str) -> Result<Vec<String>, Refusal>;
    /// Что поправить в задачах, чтобы очередь их взяла.
    fn fixes(&self) -> Result<Vec<Fix>, Refusal>;
    /// Что форме новой задачи нужно от проекта: последняя ошибка журнала и эпики.
    fn form(&self) -> create::Form;
    /// Есть ли похожая задача и когда будет готова эта.
    fn check(&self, draft: &Draft) -> create::Check;
    /// Что дешёвая модель дописала бы черновику.
    fn draft(&self, draft: &Draft) -> Result<Proposal, Refusal>;
    /// На какие задачи она разрезала бы большую работу.
    fn slice(&self, draft: &Draft) -> Result<Vec<Part>, Refusal>;
}

/// Снимок, который держит свежим поток чтения доски.
pub struct Watched {
    pub shot: bdvr::watch::Shared,
    pub place: Place,
}

impl Foretell for Watched {
    fn start(&self, target: &Target, at: Option<Timestamp>) -> Option<Start> {
        let start = bdvr::view::start(&mut bdvr::watch::see(&self.shot), target, at, Timestamp::now())?;
        Some(start.at(&self.place.project))
    }

    fn propose(&self, issue: &str) -> Result<Vec<String>, Refusal> {
        fixes::propose(&self.place.home, &self.place.project, issue)
    }

    fn fixes(&self) -> Result<Vec<Fix>, Refusal> {
        fixes::check(&self.place.home, &self.place.project)
    }

    fn form(&self) -> create::Form {
        create::form(&self.place.project, &self.shot)
    }

    fn check(&self, draft: &Draft) -> create::Check {
        create::check(&self.shot, draft)
    }

    fn draft(&self, draft: &Draft) -> Result<Proposal, Refusal> {
        create::propose(&self.place.home, &self.place.project, draft)
    }

    fn slice(&self, draft: &Draft) -> Result<Vec<Part>, Refusal> {
        create::slice(&self.place.home, &self.place.project, draft)
    }
}

#[derive(Default)]
pub struct Starting {
    source: Option<Arc<dyn Foretell>>,
    target: Option<Target>,
    at: Option<Timestamp>,
    /// По сколько задач и когда звать; `None` — первый прогноз ещё не пришёл.
    how: Option<(u8, Call)>,
    /// «Ночью решать самой»: только этот запуск.
    alone: bool,
    start: Option<Start>,
    /// Будущая очередь с прогнозом выбранного.
    view: Option<View>,
    /// О чём просили расчёт в последний раз.
    asked: Option<(Target, Option<Timestamp>, u64)>,
    busy: bool,
    /// Расчёт пришёл пустым: цели в задачах нет.
    gone: bool,
    refused: Option<String>,
    sending: bool,
    /// Задача и предложенные ей критерии: в задачу их пишут, только когда человек их увидел.
    offered: Option<(String, Vec<String>)>,
    proposing: bool,
    /// Свой у каждой открытой цели: ответ на поручение прежней не берётся, даже если её открыли снова.
    opened: Arc<()>,
}

impl Starting {
    pub fn target(&self) -> Option<&Target> {
        self.target.as_ref()
    }

    pub fn start(&self) -> Option<&Start> {
        self.start.as_ref()
    }

    /// Будущая очередь так, как её рисовать.
    pub fn view(&self) -> Option<&View> {
        self.view.as_ref()
    }

    pub fn at(&self) -> Option<Timestamp> {
        self.at
    }

    pub fn parallel(&self) -> u8 {
        self.how.map_or(1, |how| how.0)
    }

    pub fn level(&self) -> Call {
        self.how.map_or(Call::Important, |how| how.1)
    }

    pub fn alone(&self) -> bool {
        self.alone
    }

    /// Прогноз при выбранном числе задач сразу и таком «Звать меня».
    pub fn forecast(&self, level: Call) -> Option<&Forecast> {
        self.variant(level, self.alone).or_else(|| self.variant(level, false))
    }

    fn variant(&self, level: Call, alone: bool) -> Option<&Forecast> {
        let variants = &self.start.as_ref()?.variants;
        let mine = |v: &&Variant| {
            v.parallel == self.parallel() && Call::from_flags(v.accept, v.always) == level && v.alone == alone
        };
        variants.iter().find(mine)?.forecast.as_ref()
    }

    /// Остановки на часы без человека при выбранном: сколько их и до какого времени ждёт первая.
    fn nights(&self, alone: bool) -> (usize, Option<Timestamp>) {
        let needs = self.variant(self.level(), alone).into_iter().flat_map(|f| &f.person);
        let waits: Vec<_> = needs.filter_map(|need| need.waits).collect();
        (waits.len(), waits.first().copied())
    }

    /// Что сказать о ночи: сколько остановок останется, до какого времени они ждут и есть ли что снять кнопкой.
    /// `None` — ночью никого не ждут.
    pub fn night(&self) -> Option<(usize, Option<Timestamp>, bool)> {
        let (all, until) = self.nights(false);
        if all == 0 {
            return None;
        }
        let (left, later) = if self.variant(self.level(), true).is_some() { self.nights(true) } else { (all, until) };
        Some(if self.alone { (left, later, true) } else { (all, until, left < all) })
    }

    /// Ровно это уже назначено.
    pub fn planned(&self) -> bool {
        let plan = self.start.as_ref().and_then(|s| s.plan.as_ref());
        plan.is_some_and(|p| {
            p.at == self.at
                && p.parallel == self.parallel()
                && Call::from_flags(p.accept, p.always) == self.level()
                && p.alone == self.alone
        })
    }

    pub fn gone(&self) -> bool {
        self.gone
    }

    pub fn refused(&self) -> Option<&str> {
        self.refused.as_deref()
    }

    /// Поручение ушло, ответа ещё нет.
    pub fn sending(&self) -> bool {
        self.sending
    }

    pub fn offered(&self, issue: &str) -> Option<&[String]> {
        self.offered.as_ref().filter(|o| o.0 == issue).map(|o| o.1.as_slice())
    }

    pub fn proposing(&self) -> bool {
        self.proposing
    }
}

impl State {
    pub fn starting(&self) -> &Starting {
        &self.starting
    }

    pub(crate) fn source(&self) -> Option<Arc<dyn Foretell>> {
        self.starting.source.clone()
    }

    pub fn foresee_by(&mut self, source: Arc<dyn Foretell>) {
        self.starting.source = Some(source);
        self.starting.asked = None;
    }

    /// Ближайшее из «Дальше»: эпик, а нет его — группа.
    pub(crate) fn nearest(&self) -> Option<Target> {
        let next = &self.view.as_ref()?.next;
        let next = next.iter().find(|n| n.epic).or(next.first())?;
        Some(if next.epic { Target::Epic(next.id.clone()) } else { Target::Group(next.id.clone()) })
    }

    /// Открывает «Начать» для эпика или группы.
    pub fn start_of(&mut self, target: Target) {
        if self.rooms.contains(&Room::Start) {
            self.visit(|state| {
                state.room = Room::Start;
                state.aim(target);
            });
        }
    }

    /// Другая цель: всё посчитанное и выбранное было о прежней.
    pub(super) fn aim(&mut self, target: Target) {
        if self.starting.target.as_ref() != Some(&target) {
            let source = self.starting.source.take();
            // Расчёт прежней цели ещё может идти: второй рядом с ним не нужен.
            let busy = self.starting.busy;
            self.starting = Starting { source, busy, target: Some(target), ..Starting::default() };
        }
        self.starting.refused = None;
    }

    /// Просит прогноз, если о таком ещё не просили. Идёт один расчёт: пришёл — зовут снова.
    pub(crate) fn foretell(&mut self, cx: &mut Context<Self>) {
        let starting = &mut self.starting;
        if self.room != Room::Start || starting.busy {
            return;
        }
        let (Some(source), Some(target)) = (starting.source.clone(), starting.target.clone()) else { return };
        let key = (target.clone(), starting.at, self.shot);
        if starting.asked.as_ref() == Some(&key) {
            return;
        }
        (starting.asked, starting.busy) = (Some(key), true);
        let (at, asked) = (starting.at, target.clone());
        let done = cx.background_spawn(async move { source.start(&asked, at) });
        cx.spawn(async move |state, cx| {
            let done = done.await;
            // Окно уже закрыто — показывать некому.
            let _ = state.update(cx, |state, cx| {
                state.starting.busy = false;
                if state.starting.target.as_ref() == Some(&target) {
                    state.arrive(done);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn arrive(&mut self, start: Option<Start>) {
        let first = self.starting.how.is_none();
        let mut picked = None;
        if let Some(start) = start.as_ref().filter(|_| first) {
            let plan = start.plan.as_ref();
            let parallel = plan.map_or(start.parallel, |p| p.parallel);
            let level = plan
                .map_or_else(|| Call::from_flags(start.accept, start.always), |p| Call::from_flags(p.accept, p.always));
            (self.starting.at, self.starting.how) = (plan.and_then(|p| p.at), Some((parallel, level)));
            self.starting.alone = plan.is_some_and(|p| p.alone);
            picked = start.unclear.first().cloned().or_else(|| start.view.queue.first().map(|r| r.id.clone()));
        }
        self.starting.gone = start.is_none();
        self.starting.start = start;
        self.compose();
        if let Some(id) = picked {
            self.look(id);
        }
    }

    fn compose(&mut self) {
        let now = self.now();
        let forecast = self.starting.forecast(self.starting.level()).cloned();
        self.starting.view = self.starting.start.as_ref().map(|start| {
            let mut view = start.view.clone();
            view.queue = crate::start::said(start, forecast.as_ref(), now);
            view.forecast = forecast;
            view
        });
    }

    pub fn choose_at(&mut self, at: Option<Timestamp>) {
        self.starting.at = at;
        self.starting.refused = None;
    }

    pub fn choose(&mut self, parallel: u8, level: Call) {
        self.starting.how = Some((parallel, level));
        self.starting.refused = None;
        self.compose();
    }

    pub fn decide_alone(&mut self, alone: bool) {
        self.starting.alone = alone;
        self.starting.refused = None;
        self.compose();
    }

    /// Главная кнопка: назначенное отменяет, остальное начинает.
    pub fn begin(&mut self, cx: &mut Context<Self>) {
        let Some(target) = self.starting.target.clone() else { return };
        if self.starting.sending || self.starting.start.is_none() {
            return;
        }
        let (at, parallel, level) = (self.starting.at, self.starting.parallel(), self.starting.level());
        let alone = self.starting.alone;
        let act = match self.starting.planned() {
            true => Act::Unstart { target },
            false => {
                let (accept, always) = (level == Call::Trouble, level == Call::Always);
                Act::Start { target, at, parallel, accept, always, alone }
            }
        };
        self.order_start(act, cx);
    }

    /// «Начать очередь» первого запуска: ближайшее из очереди, сразу и по одной задаче, как предлагает «Начать».
    pub(crate) fn begin_nearest(
        &mut self,
        level: Call,
        cx: &mut Context<Self>,
        then: impl FnOnce(Option<String>, &mut Context<Self>) + 'static,
    ) -> bool {
        let Some(target) = self.nearest() else { return false };
        let (accept, always) = (level == Call::Trouble, level == Call::Always);
        let act = Act::Start { target, at: None, parallel: 1, accept, always, alone: false };
        self.perform(act, cx, move |_, refusal, cx| then(refusal, cx))
    }

    fn order_start(&mut self, act: Act, cx: &mut Context<Self>) {
        self.starting.refused = None;
        let opened = self.starting.opened.clone();
        self.starting.sending = self.perform(act, cx, move |state, refusal, _| {
            let starting = &mut state.starting;
            if Arc::ptr_eq(&starting.opened, &opened) {
                (starting.sending, starting.refused) = (false, refusal);
            }
            // Назначенное и критерии видно только в новом расчёте.
            starting.asked = None;
        });
    }

    /// «Взять предложенные», а когда они уже на виду — «Записать эти».
    pub fn criteria(&mut self, issue: String, cx: &mut Context<Self>) {
        if let Some(criteria) = self.starting.offered(&issue).map(<[String]>::to_vec) {
            if !self.starting.sending {
                self.order_start(Act::Criteria { issue, criteria }, cx);
            }
            return;
        }
        let Some(source) = self.starting.source.clone().filter(|_| !self.starting.proposing) else { return };
        (self.starting.proposing, self.starting.refused) = (true, None);
        let (target, asked) = (self.starting.target.clone(), issue.clone());
        let done = cx.background_spawn(async move { source.propose(&asked) });
        cx.spawn(async move |state, cx| {
            let done = done.await;
            // Окно уже закрыто — показывать некому.
            let _ = state.update(cx, |state, cx| {
                if state.starting.target != target {
                    return;
                }
                state.starting.proposing = false;
                match done {
                    Ok(criteria) => state.starting.offered = Some((issue, criteria)),
                    Err(refusal) => state.starting.refused = Some(words::refusal(&refusal)),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
