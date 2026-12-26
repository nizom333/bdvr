//! Кнопки шапки: пауза и «Звать меня». Нажатое видно сразу, отказ возвращает прежнее.
use bdvr::view::View;
use bdvr_desk::act::Act;
use gpui::Context;

use super::State;

/// «Звать меня».
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Call {
    Trouble,
    Important,
    Always,
}

impl Call {
    fn of(view: &View) -> Self {
        match (view.always, view.accept) {
            (true, _) => Self::Always,
            (false, true) => Self::Trouble,
            (false, false) => Self::Important,
        }
    }
}

/// Нажатое, чего в снимке ещё нет: очередь читает поручение не сразу.
#[derive(Clone, Copy)]
pub(super) struct Wish<T> {
    value: T,
    /// Ответа на поручение ещё нет.
    flying: bool,
}

impl State {
    pub fn paused(&self) -> bool {
        self.paused.map_or_else(|| self.view.as_ref().is_some_and(|v| v.paused), |w| w.value)
    }

    pub fn called(&self) -> Call {
        self.called.map_or_else(|| self.view.as_ref().map_or(Call::Important, Call::of), |w| w.value)
    }

    pub fn refused(&self) -> Option<&str> {
        self.refused.as_deref()
    }

    pub fn pause(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.paused.is_some_and(|w| w.flying) {
            return;
        }
        let act = if on { Act::Pause } else { Act::Resume };
        let sent = self.perform(act, cx, |state, refusal| {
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
        let sent = self.perform(act, cx, |state, refusal| {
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
    }
}
