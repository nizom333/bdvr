//! Поручения со страницы: записать задачу и сделать что-то с выбранными.
use bdvr::forest::Target;
use bdvr_desk::act::Act;
use gpui::Context;

use super::{Picked, Tasks};
use crate::state::State;

/// Какое действие над выбранными идёт: его кнопка это показывает.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Doing {
    Mode(usize),
    First,
    Group,
    /// Собрать группу и открыть её экран начала.
    Start,
    Merge,
    Defer,
}

impl Tasks {
    /// Набранное в строке записи и слова отказа под ней — для тестов.
    pub fn writing<'a>(&'a self, cx: &'a gpui::App) -> (&'a str, Option<&'a str>) {
        (self.write.read(cx).text(), self.unwritten.as_deref())
    }

    /// Идёт ли поручение о выбранных и чем кончилось — для тестов.
    pub fn doing(&self) -> (bool, Option<&str>) {
        (self.busy.is_some(), self.trouble.as_deref())
    }

    pub(super) fn add(&mut self, cx: &mut Context<Self>) {
        let title = self.write.read(cx).text().trim().to_owned();
        let project = self.project.clone();
        // Пока прежняя запись без ответа, второй `Enter` не заводит вторую задачу.
        if title.is_empty() || self.adding.waits(project.as_ref()) {
            return;
        }
        let Some(project) = project else { return };
        if self.holds(&title, cx) {
            return;
        }
        let act = Act::New { title: title.clone() };
        let sent = self.adding.next(project.clone(), title);
        let (this, asked) = (cx.entity(), project.clone());
        let heard = {
            let this = this.clone();
            move |written, cx: &mut Context<State>| {
                this.update(cx, |this, cx| {
                    if this.adding.answered(&sent, written, this.write.read(cx).text()) {
                        this.write.update(cx, |write, cx| write.set_text("", cx));
                        (this.writing, this.similar) = (false, Default::default());
                    }
                });
            }
        };
        let went = self.shared.state.update(cx, |state, cx| {
            state.perform_heard(act, cx, heard, move |_, refusal, cx| {
                this.update(cx, |this, cx| {
                    if this.project.as_ref() == Some(&asked) {
                        this.unwritten = refusal;
                        cx.notify();
                    }
                });
            })
        });
        if went {
            self.adding.went(project);
            self.unwritten = None;
        }
        cx.notify();
    }

    /// Поручение о выбранных; `clear` — после него выбор снимают.
    pub(super) fn run(&mut self, doing: Doing, act: Act, clear: bool, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        let (this, asked, about) = (cx.entity(), self.project.clone(), self.picked.chosen.clone());
        let then = match (&act, doing) {
            (Act::Group { name, .. }, Doing::Start) => Some(Target::Group(name.clone())),
            _ => None,
        };
        let went = self.shared.state.update(cx, |state, cx| {
            state.perform(act, cx, move |state, refusal, cx| {
                let then = then.filter(|_| refusal.is_none());
                this.update(cx, |this, cx| {
                    if this.project != asked {
                        return;
                    }
                    let done = refusal.is_none();
                    (this.busy, this.trouble) = (None, refusal);
                    // Пока ждали, выбрали другое: снимать нечего.
                    if done && clear && this.picked.chosen == about {
                        (this.picked, this.naming) = (Picked::default(), None);
                    }
                    cx.notify();
                });
                if let Some(group) = then {
                    state.start_of(group);
                    cx.notify();
                }
            })
        });
        if went {
            (self.busy, self.trouble) = (Some(doing), None);
        }
        cx.notify();
    }

    pub(super) fn put_in_group(&mut self, cx: &mut Context<Self>) {
        let name = self.group.read(cx).text().trim().to_owned();
        let Some(doing) = self.naming else { return };
        if name.is_empty() {
            return;
        }
        let act = Act::Group { issues: self.picked.chosen.clone(), name };
        self.run(doing, act, true, cx);
    }
}
