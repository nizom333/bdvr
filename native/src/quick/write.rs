//! Запись: похожая, сама задача и критерии, что ей дописывают уже без строки.
use std::path::{Path, PathBuf};

use bdvr::compose::{Alike, Draft};
use bdvr_desk::act::Result;
use bdvr_desk::create;
use gpui::prelude::*;
use gpui::{App, Context, Window};

use super::{Desk, Quick};
use crate::commands;
use crate::create::led;

enum Wrote {
    Alike(Alike),
    Done(String),
}

impl Quick {
    /// Записывает; о похожей говорит и ждёт второго раза с тем же названием.
    pub(super) fn write(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = self.named(cx);
        let Some(project) = self.project.clone().filter(|_| !title.is_empty() && !self.writing) else { return };
        let (home, agreed) = (cx.global::<Desk>().home.clone(), self.alike.is_some());
        let (stop, mode) = led(self.way);
        self.writing = true;
        self.trouble = None;
        cx.notify();
        let to = project.clone();
        let done = cx.background_spawn(async move {
            if !agreed && let Some(alike) = create::alike(&home, &to, &title)? {
                return Ok(Wrote::Alike(alike));
            }
            create::jot(&home, &to, &Draft { title, stop, mode, ..Draft::default() }).map(Wrote::Done)
        });
        // Задача записана, даже если строку тем временем закрыли: дописать ей критерии должен не вид, а программа.
        let quick = cx.weak_entity();
        let at = window.window_handle();
        cx.to_async()
            .spawn(async move |cx| {
                let done = done.await;
                cx.update(|cx| {
                    if let Ok(Wrote::Done(issue)) = &done {
                        settle(project, issue.clone(), cx);
                        let _ = at.update(cx, |_, window, _| window.remove_window());
                    }
                    let _ = quick.update(cx, |quick, cx| quick.heard(done, cx));
                });
            })
            .detach();
    }

    fn heard(&mut self, done: Result<Wrote>, cx: &mut Context<Self>) {
        self.writing = false;
        match done {
            Ok(Wrote::Alike(alike)) => self.alike = Some(alike),
            Ok(Wrote::Done(_)) => {}
            Err(why) => self.trouble = Some(crate::words::refusal(&why)),
        }
        cx.notify();
    }
}

/// Дописывает записанной задаче критерии и отдаёт её очереди.
fn settle(project: PathBuf, issue: String, cx: &mut App) {
    reread(&project, cx);
    let desk = cx.global_mut::<Desk>();
    desk.owed.push((project.clone(), issue.clone()));
    let (home, fill) = (desk.home.clone(), desk.fill.clone());
    let (to, id) = (project.clone(), issue.clone());
    let done = cx.background_spawn(async move {
        let criteria = fill(&home, &to, &id);
        create::settle(&home, &to, &id, criteria)
    });
    cx.spawn(async move |cx| {
        let done = done.await;
        cx.update(|cx| {
            if let Err(why) = done {
                eprintln!("{issue} без критериев: {}", crate::words::refusal(&why));
            }
            cx.global_mut::<Desk>().owed.retain(|(at, id)| (at, id) != (&project, &issue));
            reread(&project, cx);
        });
    })
    .detach();
}

/// Новая задача видна в открытом окне сразу, а не со следующим чтением доски.
fn reread(project: &Path, cx: &mut App) {
    let Some(shared) = commands::owner(cx) else { return };
    shared.state.update(cx, |state, _| {
        if state.place().is_some_and(|p| p.project == project) {
            state.reread();
        }
    });
}
