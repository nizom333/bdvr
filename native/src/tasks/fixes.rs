//! «Поправить до очереди»: находки и то, что с ними делают. Живёт, пока открыто окно: за критерии уже заплачено.
use std::collections::{HashMap, VecDeque};

use bdvr::check::Fix;
use bdvr::stale::Sign;
use bdvr_desk::act::Act;
use gpui::{AppContext, Context};

use super::Tasks;
use crate::popped::{Kind, Popout};
use crate::state::Room;

/// Ключ занятости, пока идёт «Исправить всё».
pub(super) const ALL: &str = "all";

#[derive(Default)]
pub(super) struct Fixing {
    pub found: Option<Vec<Fix>>,
    pub proposed: HashMap<String, Vec<String>>,
    /// Какая находка сейчас делается.
    pub busy: Option<String>,
    /// Что ещё осталось от «Исправить всё».
    rest: VecDeque<Fix>,
    pub trouble: Option<String>,
    /// Для какой правки задач уже проверено.
    checked: Option<u32>,
    /// Растёт с каждой проверкой и проектом: ответ на прежний вопрос не нужен.
    asked: u64,
}

impl Fixing {
    /// Другой проект: всё найденное было о прежнем.
    pub fn anew(&mut self) {
        *self = Self { asked: self.asked + 1, ..Self::default() };
    }
}

pub(super) fn key_of(fix: &Fix) -> String {
    match fix {
        Fix::Merge { keep, other, .. } => format!("merge {keep} {other}"),
        Fix::Path { id, from, .. } => format!("path {id} {from}"),
        Fix::Criteria { id } => format!("criteria {id}"),
        Fix::Stale { id, .. } => format!("stale {id}"),
    }
}

impl Tasks {
    /// Проверяет, когда задачи изменились: снимок приходит каждые две секунды.
    pub(super) fn check(&mut self, cx: &mut Context<Self>) {
        let state = self.shared.state.read(cx);
        let Some(view) = state.view().filter(|v| !v.reading && state.room() == Room::Tasks) else { return };
        let edited = view.edited;
        let Some(source) = state.source().filter(|_| self.fixing.checked != Some(edited)) else { return };
        self.fixing.checked = Some(edited);
        self.fixing.asked += 1;
        let asked = self.fixing.asked;
        let done = cx.background_spawn(async move { source.fixes() });
        cx.spawn(async move |this, cx| {
            let done = done.await;
            // Окно уже закрыто — показывать некому.
            let _ = this.update(cx, |this, cx| {
                if this.fixing.asked != asked {
                    return;
                }
                match done {
                    Ok(found) => this.fixing.found = Some(found),
                    Err(refusal) => this.fixing.trouble = Some(crate::words::refusal(&refusal)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Кнопка находки.
    pub fn fix(&mut self, fix: Fix, cx: &mut Context<Self>) {
        if self.fixing.busy.is_some() {
            return;
        }
        (self.fixing.busy, self.fixing.trouble) = (Some(key_of(&fix)), None);
        self.apply(fix, cx);
    }

    /// Критерии только предлагаются: записать их человек жмёт сам, увидев текст.
    pub fn fix_all(&mut self, cx: &mut Context<Self>) {
        if self.fixing.busy.is_some() {
            return;
        }
        self.fixing.rest = self.fixing.found.iter().flatten().filter(|f| self.fixable(f)).cloned().collect();
        (self.fixing.busy, self.fixing.trouble) = (Some(ALL.into()), None);
        self.fixed(None, cx);
    }

    /// Нужна ли задача ещё, решает человек на её карточке: «Исправить всё» её не трогает.
    pub(super) fn fixable(&self, fix: &Fix) -> bool {
        match fix {
            Fix::Criteria { id } => !self.fixing.proposed.contains_key(id),
            Fix::Stale { .. } => false,
            Fix::Merge { .. } | Fix::Path { .. } => true,
        }
    }

    /// «Открыть обе»: задача и те, что названы рядом, каждая в своём окне.
    pub fn open_stale(&mut self, id: &str, signs: &[Sign], cx: &mut Context<Self>) {
        let mut ids = vec![id.to_owned()];
        ids.extend(signs.iter().filter_map(Sign::other).map(str::to_owned));
        ids.dedup();
        self.shared.state.update(cx, |_, cx| ids.into_iter().for_each(|id| cx.emit(Popout(id, Kind::Task))));
    }

    /// «Закрыть как дубль» задачи `of`; `⌘Z` открывает снова.
    pub fn close_stale(&mut self, id: String, of: String, deferred: bool, cx: &mut Context<Self>) {
        let act = Act::Duplicate { issue: id.clone(), of, deferred };
        self.write_stale(&id, act, cx);
    }

    /// «Оставить».
    pub fn keep_stale(&mut self, id: String, signs: &[Sign], cx: &mut Context<Self>) {
        let act = Act::Keep { issue: id.clone(), signs: signs.iter().map(Sign::key).collect() };
        self.write_stale(&id, act, cx);
    }

    fn write_stale(&mut self, id: &str, act: Act, cx: &mut Context<Self>) {
        if self.fixing.busy.is_some() {
            return;
        }
        let key = format!("stale {id}");
        (self.fixing.busy, self.fixing.trouble) = (Some(key.clone()), None);
        self.write_fix(act, key, cx);
    }

    /// Предложенные критерии — в задачу.
    pub fn save(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(criteria) = self.fixing.proposed.get(&id).cloned() else { return };
        if self.fixing.busy.is_some() {
            return;
        }
        let key = key_of(&Fix::Criteria { id: id.clone() });
        (self.fixing.busy, self.fixing.trouble) = (Some(key.clone()), None);
        self.write_fix(Act::Criteria { issue: id, criteria }, key, cx);
    }

    pub(super) fn dismiss(&mut self, id: &str, cx: &mut Context<Self>) {
        self.fixing.proposed.remove(id);
        cx.notify();
    }

    fn apply(&mut self, fix: Fix, cx: &mut Context<Self>) {
        let key = key_of(&fix);
        match fix {
            Fix::Criteria { id } => self.propose(id, cx),
            Fix::Merge { keep, other, .. } => self.write_fix(Act::Merge { issues: vec![keep, other] }, key, cx),
            Fix::Path { id, from, .. } => self.write_fix(Act::Path { issue: id, from }, key, cx),
            // У такой карточки свои кнопки.
            Fix::Stale { .. } => self.fixed(None, cx),
        }
    }

    fn propose(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(source) = self.shared.state.read(cx).source() else { return self.fixed(None, cx) };
        let asked = self.project.clone();
        let issue = id.clone();
        let done = cx.background_spawn(async move { source.propose(&issue) });
        cx.spawn(async move |this, cx| {
            let done = done.await;
            // Окно уже закрыто — показывать некому.
            let _ = this.update(cx, |this, cx| {
                if this.project != asked {
                    return;
                }
                let refusal = match done {
                    Ok(criteria) => {
                        this.fixing.proposed.insert(id, criteria);
                        None
                    }
                    Err(refusal) => Some(crate::words::refusal(&refusal)),
                };
                this.fixed(refusal, cx);
            });
        })
        .detach();
        cx.notify();
    }

    /// Записывает находку `key`; записанная уходит из списка сразу, а проверка идёт заново.
    fn write_fix(&mut self, act: Act, key: String, cx: &mut Context<Self>) {
        let (this, asked) = (cx.entity(), self.project.clone());
        let went = self.shared.state.update(cx, |state, cx| {
            state.perform(act, cx, move |_, refusal, cx| {
                // После `cx.defer`: следующая находка и проверка читают состояние окна, а оно занято этим ответом.
                cx.defer(move |cx| {
                    this.update(cx, |this, cx| {
                        if this.project != asked {
                            return;
                        }
                        if refusal.is_none() {
                            if let Some(Fix::Criteria { id }) =
                                this.fixing.found.iter().flatten().find(|f| key_of(f) == key)
                            {
                                this.fixing.proposed.remove(id);
                            }
                            this.fixing.found.iter_mut().for_each(|found| found.retain(|f| key_of(f) != key));
                        }
                        this.fixed(refusal, cx);
                        this.fixing.checked = None;
                        this.check(cx);
                    });
                });
            })
        });
        if !went {
            self.fixing.rest.clear();
            self.fixing.busy = None;
        }
        cx.notify();
    }

    /// Одно сделано: отказ останавливает и «Исправить всё».
    fn fixed(&mut self, refusal: Option<String>, cx: &mut Context<Self>) {
        if refusal.is_some() {
            self.fixing.rest.clear();
        }
        self.fixing.trouble = refusal.or(self.fixing.trouble.take());
        match self.fixing.rest.pop_front() {
            Some(next) => self.apply(next, cx),
            None => self.fixing.busy = None,
        }
        cx.notify();
    }

    /// Находки, что сейчас делается и чем кончилось — для тестов.
    pub fn fixing(&self) -> (Option<&[Fix]>, Option<&str>, Option<&str>) {
        (self.fixing.found.as_deref(), self.fixing.busy.as_deref(), self.fixing.trouble.as_deref())
    }

    /// Предложенные задаче критерии — для тестов.
    pub fn proposed(&self, id: &str) -> Option<&[String]> {
        self.fixing.proposed.get(id).map(Vec::as_slice)
    }
}
