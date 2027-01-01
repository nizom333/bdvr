//! Нажатия: показать сразу, записать в фоне, отдать шаг в отмену.
use std::sync::Arc;

use bdvr::kinds::Rules;
use bdvr::settings::{self, Origin, Value};
use bdvr_desk::settings::{No, Schedule};
use gpui::{AppContext as _, Context};

use super::{Auto, words};
use crate::commands::undo::{self, Do, Step};
use crate::settings::When;
use crate::state::{Automation, Held};

/// Что ждёт согласия: под каким именем отменять и что записать.
#[derive(Clone)]
pub(super) enum Consent {
    Rules(String, Option<Rules>),
    Set(String, &'static str, Value),
}

impl Auto {
    /// Запись в фоне; после последней всё читается заново, и показанное сходится с настоящим.
    pub(super) fn write<T: Send + 'static>(
        &mut self,
        cx: &mut Context<Self>,
        job: impl FnOnce(Arc<dyn Automation>) -> T + Send + 'static,
        then: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
    ) {
        let Some(source) = self.shared.state.read(cx).automation() else { return };
        self.pending += 1;
        (self.error, self.consent) = (None, None);
        self.told.clear();
        let project = self.project.clone();
        let before = self.writing.take();
        self.writing = Some(cx.spawn(async move |this, cx| {
            if let Some(before) = before {
                before.await;
            }
            let done = cx.background_spawn(async move { job(source) }).await;
            let _ = this.update(cx, |this, cx| {
                if this.project != project {
                    return;
                }
                this.pending -= 1;
                then(this, done, cx);
                if this.pending == 0 {
                    this.load(cx);
                }
                this.shared.state.update(cx, |state, _| state.reread());
                cx.notify();
            });
        }));
        self.recount(cx);
        cx.notify();
    }

    pub(super) fn done(&self, title: String, back: Do, again: Do, cx: &mut Context<Self>) {
        let Some(project) = &self.project else { return };
        undo::done(project, Step { title, back: vec![back], again: vec![again] }, cx);
    }

    /// Меняет выбор человека по видам и записывает его.
    pub(super) fn change(&mut self, title: String, edit: impl FnOnce(&mut Rules), cx: &mut Context<Self>) {
        let Some(seen) = &self.seen else { return };
        let mut next = seen.chosen.clone();
        edit(&mut next);
        if next != seen.chosen {
            self.put(title, Some(next), false, cx);
        }
    }

    /// `sure` — человек уже согласился ослабить проверки.
    pub(super) fn put(&mut self, title: String, chosen: Option<Rules>, sure: bool, cx: &mut Context<Self>) {
        let Some(seen) = &mut self.seen else { return };
        let was = seen.picked.clone();
        // Показываем сразу; отказ вернёт чтение после записи.
        seen.picked = chosen.clone();
        if let Some(chosen) = &chosen {
            seen.rules = chosen.with(&seen.project);
            seen.chosen = chosen.clone();
        }
        let sent = chosen.clone();
        self.write(
            cx,
            move |source| source.choose(sent, sure),
            move |this, done, cx| match done {
                Ok(kept) => {
                    this.told = kept;
                    this.done(title, Do::Rules(was), Do::Rules(chosen), cx);
                }
                Err(No::Weakens) => this.consent = Some(Consent::Rules(title, chosen)),
                Err(No::Refused(why)) => this.error = Some(why),
            },
        );
    }

    /// Записывает предел или выключатель в файл человека. `sure` — ослабить проверки согласились.
    pub(super) fn set(&mut self, key: &'static str, title: String, value: Value, sure: bool, cx: &mut Context<Self>) {
        let Some(seen) = &mut self.seen else { return };
        let Ok(entry) = settings::find(key) else { return };
        let was = settings::written(&seen.layers, Origin::Person, entry);
        // Показываем сразу; отказ вернёт чтение после записи.
        seen.layers = settings::rewritten(&seen.layers, Origin::Person, entry, Some(value.clone()));
        let sent = value.clone();
        self.write(
            cx,
            move |source| source.set(key, Some(sent), sure),
            move |this, done, cx| match done {
                Ok(running) => {
                    if running {
                        this.told = vec![crate::settings::words::when(When::Resume).into()];
                    }
                    let set = |value| Do::Set { key, value, project: false };
                    this.done(title, set(was), set(Some(value)), cx);
                }
                Err(No::Weakens) => this.consent = Some(Consent::Set(title, key, value)),
                Err(No::Refused(why)) => this.error = Some(why),
            },
        );
    }

    /// Несколько ключей одним действием, с одной отменой; согласия такие не просят.
    pub(super) fn set_all(
        &mut self,
        title: String,
        changes: Vec<(&'static str, Option<Value>)>,
        cx: &mut Context<Self>,
    ) {
        let Some(seen) = &mut self.seen else { return };
        let (mut back, mut again) = (Vec::new(), Vec::new());
        for (key, value) in &changes {
            let Ok(entry) = settings::find(key) else { return };
            let was = settings::written(&seen.layers, Origin::Person, entry);
            back.push(Do::Set { key, value: was, project: false });
            again.push(Do::Set { key, value: value.clone(), project: false });
            seen.layers = settings::rewritten(&seen.layers, Origin::Person, entry, value.clone());
        }
        self.write(
            cx,
            move |source| {
                let mut running = false;
                for (key, value) in changes {
                    running |= source.set(key, value, false).map_err(|no| match no {
                        No::Refused(why) => why,
                        No::Weakens => crate::commands::words::WEAKENS.into(),
                    })?;
                }
                Ok::<_, String>(running)
            },
            move |this, done, cx| match done {
                Ok(running) => {
                    if running {
                        this.told = vec![crate::settings::words::when(When::Resume).into()];
                    }
                    let Some(project) = &this.project else { return };
                    undo::done(project, Step { title, back, again }, cx);
                }
                Err(why) => this.error = Some(why),
            },
        );
    }

    /// «Раз в N эпиков»: пишется на доску проекта.
    pub(super) fn every(&mut self, at: usize, title: String, every: u32, cx: &mut Context<Self>) {
        let Some(seen) = &mut self.seen else { return };
        let was = std::mem::replace(&mut seen.every[at], every);
        if was == every {
            return;
        }
        let what = [Schedule::Tidy, Schedule::Arch][at];
        self.write(
            cx,
            move |source| source.schedule(what, every),
            move |this, done, cx| match done {
                Ok(()) => {
                    this.done(title, Do::Every { what, every: was }, Do::Every { what, every }, cx);
                }
                Err(why) => this.error = Some(why),
            },
        );
    }

    /// Человек согласился ослабить проверки.
    pub(super) fn agree(&mut self, asked: Consent, cx: &mut Context<Self>) {
        match asked {
            Consent::Rules(title, chosen) => self.put(title, chosen, true, cx),
            Consent::Set(title, key, value) => self.set(key, title, value, true, cx),
        }
    }

    pub(super) fn call(&mut self, level: usize, cx: &mut Context<Self>) {
        let Some(seen) = &mut self.seen else { return };
        let was = (seen.accept, seen.always);
        let now = (level == 0, level == 2);
        if was == now {
            return;
        }
        (seen.accept, seen.always) = now;
        let title = words::undo_level(words::LEVELS[level].0);
        self.write(
            cx,
            move |source| source.call(now.0, now.1),
            move |this, done, cx| match done {
                Ok(None) => {
                    let level = |(accept, always)| Do::Level { accept, always };
                    this.done(title, level(was), level(now), cx);
                }
                Ok(Some(why)) => this.error = Some(crate::words::uncalled(why)),
                Err(why) => this.error = Some(why),
            },
        );
    }

    pub(super) fn hold(&mut self, on: bool, cx: &mut Context<Self>) {
        let Some(seen) = &mut self.seen else { return };
        seen.hold = on;
        let (title, base) = (words::undo_land(on, &seen.base), seen.base.clone());
        self.write(
            cx,
            move |source| source.hold(on),
            move |this, done, cx| match done {
                Ok(held) if held.holds != on => this.error = Some(words::land_kept(&base)),
                Ok(Held { was, running, .. }) => {
                    this.told = vec![words::LAND_EVERYWHERE.into()];
                    if running {
                        this.told.push(crate::settings::words::when(When::Resume).into());
                    }
                    let land = |value| Do::Set { key: "git.land", value, project: false };
                    let value = bdvr::settings::Value::Text(if on { "ask" } else { "auto" }.into());
                    this.done(title, land(was), land(Some(value)), cx);
                }
                Err(why) => this.error = Some(why),
            },
        );
    }
}
