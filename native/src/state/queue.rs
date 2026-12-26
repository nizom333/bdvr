//! Кнопки шапки: пауза и «Звать меня». Нажатое видно сразу, отказ возвращает прежнее.
use bdvr::view::View;
use bdvr_desk::act::{self, Act};
use gpui::{AppContext, ClipboardItem, Context};

use super::{Place, State};
use crate::words;

/// «Звать меня».
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Call {
    Trouble,
    Important,
    Always,
}

impl Call {
    fn of(view: &View) -> Self {
        Self::from_flags(view.accept, view.always)
    }

    /// Как «Звать меня» записано в очереди и в поручениях.
    pub(super) fn from_flags(accept: bool, always: bool) -> Self {
        match (always, accept) {
            (true, _) => Self::Always,
            (false, true) => Self::Trouble,
            (false, false) => Self::Important,
        }
    }
}

/// Порядок ждущих, о котором попросили, а снимок его ещё не показывает.
pub(super) struct Order {
    ids: Vec<String>,
    flying: bool,
    /// Переставили ещё раз, пока шло прошлое поручение: два разом могли бы записаться не в том порядке.
    again: bool,
}

/// Нажатое, чего в снимке ещё нет: очередь читает поручение не сразу.
#[derive(Clone, Copy)]
pub(super) struct Wish<T> {
    value: T,
    /// Ответа на поручение ещё нет.
    flying: bool,
}

impl State {
    /// Паузу ставят только идущей очереди, а ждущую «Влить» продолжает только согласие влить: как в старом окне.
    pub(crate) fn pausable(&self) -> bool {
        self.view().is_some_and(|v| v.running && v.land.is_none())
    }

    pub fn paused(&self) -> bool {
        self.paused.map_or_else(|| self.view.as_ref().is_some_and(|v| v.paused), |w| w.value)
    }

    pub fn called(&self) -> Call {
        self.called.map_or_else(|| self.view.as_ref().map_or(Call::Important, Call::of), |w| w.value)
    }

    pub fn refused(&self) -> Option<&str> {
        self.refused.as_deref()
    }

    pub fn order(&self) -> &[String] {
        self.order.as_ref().map_or(&[], |o| &o.ids)
    }

    pub fn reorder(&mut self, ids: Vec<String>, cx: &mut Context<Self>) {
        if let Some(order) = self.order.as_mut().filter(|o| o.flying) {
            (order.ids, order.again) = (ids, true);
            return cx.notify();
        }
        let sent = self.perform(Act::Order { issues: ids.clone() }, cx, |state, refusal, cx| {
            let order = state.order.take();
            if let (Some(order), None) = (order, &refusal) {
                if order.again {
                    state.reorder(order.ids, cx);
                } else {
                    state.order = Some(Order { flying: false, ..order });
                }
            }
            state.refused = refusal;
        });
        if sent {
            (self.order, self.refused) = (Some(Order { ids, flying: true, again: false }), None);
        }
    }

    /// В буфер обмена — команда, которой открывают сессию: своего терминала у окна пока нет.
    pub fn copy_session(&mut self, session: String, cx: &mut Context<Self>) {
        let Some(Place { home, project }) = self.place.clone() else { return };
        // Читает доску проекта: окно этого не ждёт.
        let done = cx.background_spawn(async move { act::command(&home, &project, Some(&session)) });
        cx.spawn(async move |state, cx| match done.await {
            Ok(command) => cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(command))),
            Err(refusal) => {
                let _ = state.update(cx, |state, cx| {
                    state.refused = Some(words::refusal(&refusal));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Причина отказа тому, кто слал своё поручение, а показывает под шапкой.
    pub fn refuse(&mut self, why: Option<String>, cx: &mut Context<Self>) {
        self.refused = why;
        cx.notify();
    }

    /// Поручение о задаче: отказ виден под шапкой.
    pub fn ask(&mut self, act: Act, cx: &mut Context<Self>) {
        if self.perform(act, cx, |state, refusal, _| state.refused = refusal) {
            self.refused = None;
        }
    }

    pub fn pause(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.paused.is_some_and(|w| w.flying) {
            return;
        }
        let act = if on { Act::Pause } else { Act::Resume };
        let sent = self.perform(act, cx, |state, refusal, _| {
            match &refusal {
                Some(_) => state.paused = None,
                None => state.paused.iter_mut().for_each(|w| w.flying = false),
            }
            state.refused = refusal;
        });
        if sent {
            (self.paused, self.refused) = (Some(Wish { value: on, flying: true }), None);
        }
    }

    pub fn call(&mut self, call: Call, cx: &mut Context<Self>) {
        if self.called.is_some_and(|w| w.flying) || call == self.called() {
            return;
        }
        let act = Act::Call { accept: call == Call::Trouble, always: call == Call::Always };
        let sent = self.perform(act, cx, |state, refusal, _| {
            match &refusal {
                Some(_) => state.called = None,
                None => state.called.iter_mut().for_each(|w| w.flying = false),
            }
            state.refused = refusal;
        });
        if sent {
            (self.called, self.refused) = (Some(Wish { value: call, flying: true }), None);
        }
    }

    /// Снимок догнал нажатое, или очередь не идёт и догонять нечего.
    pub(super) fn settle(&mut self, view: &View) {
        self.paused = self.paused.filter(|w| w.flying || (view.running && view.paused != w.value));
        self.called = self.called.filter(|w| w.flying || (view.running && Call::of(view) != w.value));
        let waiting = view.queue.iter().filter(|r| r.step.is_none()).map(|r| &r.id);
        self.order = self.order.take().filter(|o| {
            let asked = o.ids.iter().filter(|id| waiting.clone().any(|w| w == *id));
            let shown = waiting.clone().filter(|id| o.ids.contains(id));
            o.flying || (view.running && !asked.eq(shown))
        });
    }
}
