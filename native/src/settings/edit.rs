//! Файлы настроек за окном: чтение и запись в фоне и отказы.
use std::path::Path;
use std::time::Duration;

use bdvr::settings::{self, Entry, Value};
use bdvr_desk::settings::{self as files, Files, No};
use gpui::prelude::*;
use gpui::{Context, Entity, Task};

use super::seen::{Seen, acts, seen};
use super::{Row, Settings, words};
use crate::commands::undo::{self, Do, Step};
use crate::commands::words::setting;
use crate::state::{Place, State};

/// Как скоро видно то, что поменяли в терминале: два маленьких файла читаются за доли миллисекунды.
const REREAD: Duration = Duration::from_secs(2);

/// Что сказать под строкой.
#[derive(Clone, PartialEq, Debug)]
pub enum Said {
    Refused(String),
    /// Ослабит проверки: ждёт согласия на это значение.
    Weakens(Option<Value>),
}

/// Нажатое, чего в файлах ещё нет.
pub(super) struct Hope {
    /// Номер записи: ответ на прежнюю новое нажатие не гасит.
    pub turn: u64,
    pub key: &'static str,
    pub project: bool,
    pub value: Option<Value>,
}

pub(super) fn entry(row: &Row) -> &'static Entry {
    settings::find(row.key).expect("строка раздела названа ключом настройки")
}

fn project_cannot(entry: &Entry, files: Option<&Files>, project: bool, value: Option<&Value>) -> bool {
    let (Some(files), Some(value)) = (files, value) else { return false };
    project && entry.only_stronger && !acts(entry, &files.layers, value)
}

impl Settings {
    /// Перечитывает файлы, пока окно открыто.
    pub(super) fn watch(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let mut measuring = false;
            while this
                .update(cx, |this, cx| {
                    this.reread(cx);
                    this.recheck(cx);
                    this.reread_usage(cx);
                    // Замер мог начать и прежнее окно: конец его виден отсюда.
                    let now = files::measuring();
                    if std::mem::replace(&mut measuring, now) && !now {
                        this.reread_facts(cx);
                    }
                })
                .is_ok()
            {
                cx.background_executor().timer(REREAD).await;
            }
        })
    }

    pub(super) fn reread(&mut self, cx: &mut Context<Self>) {
        let (place, turn) = (self.place.clone(), self.turn_of_write);
        let read = cx.background_spawn({
            let place = place.clone();
            async move { files::read(&place.home, &place.project) }
        });
        cx.spawn(async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |this, cx| {
                // Пока читали, записали новое или сменили проект: прочитанное устарело.
                if this.turn_of_write == turn && this.place == place && this.files.as_ref() != Some(&read) {
                    this.took(read, cx);
                }
            });
        })
        .detach();
    }

    /// Доска проекта: замер и цена задач по сложности.
    pub(super) fn reread_facts(&mut self, cx: &mut Context<Self>) {
        let place = self.place.clone();
        let read = cx.background_spawn({
            let place = place.clone();
            async move { files::facts(&place.home, &place.project) }
        });
        cx.spawn(async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |this, cx| {
                if this.place == place && this.facts != read {
                    this.facts = read;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn took(&mut self, files: Files, cx: &mut Context<Self>) {
        crate::parts::wear(&files.layers, cx);
        self.files = Some(files);
        self.refill = true;
        cx.notify();
    }

    /// Окно открыли из другого проекта или в главном окне его сменили.
    pub fn follow(&mut self, from: &Entity<State>, cx: &mut Context<Self>) {
        self._from = cx.observe(from, |this, from, cx| this.moved(from.read(cx).place().cloned(), cx));
        self.moved(from.read(cx).place().cloned(), cx);
    }

    fn moved(&mut self, place: Option<Place>, cx: &mut Context<Self>) {
        let Some(place) = place.filter(|p| *p != self.place) else { return };
        self.place = place;
        (self.files, self.said, self.naming, self.undo_said) = (None, None, None, None);
        self.hopes.clear();
        self.fields.clear();
        (self.facts, self.measure_said, self.adding, self.list_said) = Default::default();
        (self.call, self.schedule_said, self.catching) = (self.call.fresh(), None, None);
        (self.checking, self.money, self.ready, self.file) = Default::default();
        self.recheck(cx);
        self.reread(cx);
        self.reread_facts(cx);
        self.reread_project(cx);
        cx.notify();
    }

    pub(super) fn project_name(&self) -> String {
        let folder = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned());
        folder(&self.place.project).unwrap_or_else(|| self.place.project.display().to_string())
    }

    /// `None` — файлы ещё читаются.
    pub fn seen(&self, row: &Row) -> Option<Seen> {
        let files = self.files.as_ref()?;
        let hope = self.hopes.iter().rev().find(|h| h.key == row.key && h.project == self.project);
        Some(seen(entry(row), &files.layers, self.project, hope.map(|h| &h.value)))
    }

    /// Набранное: негодное не записывается, а сказано под строкой.
    pub(super) fn set_text(&mut self, row: &'static Row, text: &str, cx: &mut Context<Self>) {
        match entry(row).parse(text) {
            Ok(value) => self.set(row, Some(value), false, cx),
            Err(why) => self.refuse(row.key, &why, cx),
        }
    }

    /// Ключ и так виден: он внизу в команде.
    pub(super) fn refuse(&mut self, key: &'static str, why: &str, cx: &mut Context<Self>) {
        let why = why.strip_prefix(&format!("{key}: ")).unwrap_or(why);
        self.said = Some((key, Said::Refused(why.to_owned())));
        self.refill = true;
        cx.notify();
    }

    /// Отменили сделанное в окне: файлы могли стать другими, а отказ — о строке, что вернуть не вышло.
    pub(crate) fn undone(&mut self, refused: Option<(Option<&'static str>, String)>, cx: &mut Context<Self>) {
        // Прочитанное до отмены устарело.
        self.turn_of_write += 1;
        self.reread(cx);
        // Отменить просят из любого раздела: отказ стоит над списком, а не у строки, которой может не быть на экране.
        self.undo_said = refused.map(|(key, why)| {
            let rows = self.sections.iter().flat_map(|s| s.groups).flat_map(|g| g.rows);
            match rows.into_iter().find(|r| Some(r.key) == key) {
                Some(row) => format!("{}: {why}", row.title),
                None => why,
            }
        });
        cx.notify();
    }

    pub(crate) fn place(&self) -> &Place {
        &self.place
    }

    pub(crate) fn covered(&self, cx: &gpui::App) -> bool {
        self.shared.popups.read(cx).is_open()
    }

    /// Записывает в выбранный файл; без значения — убирает. `sure` — ослабить проверки согласились.
    pub(super) fn set(&mut self, row: &'static Row, value: Option<Value>, sure: bool, cx: &mut Context<Self>) {
        let key = row.key;
        (self.picked, self.said, self.undo_said) = (Some(key), None, None);
        cx.notify();
        if self.seen(row).is_none_or(|now| now.locked.is_some() || now.here == value) {
            return;
        }
        self.turn_of_write += 1;
        // Записать слабее в файл проекта можно, но действовать это не будет: не пишем и говорим почему.
        if project_cannot(entry(row), self.files.as_ref(), self.project, value.as_ref()) {
            return self.refuse(key, words::STRONGER, cx);
        }
        let was = self.seen(row).and_then(|now| now.here);
        let (turn, project, place) = (self.turn_of_write, self.project, self.place.clone());
        self.hopes.push(Hope { turn, key, project, value: value.clone() });
        let before = self.writing.take();
        self.writing = Some(cx.spawn(async move |this, cx| {
            // По одной: иначе из двух нажатий подряд последним мог бы записаться первый.
            if let Some(before) = before {
                before.await;
            }
            let (at, asked) = (place.clone(), value.clone());
            let done =
                cx.background_spawn(async move { files::set(&at.home, &at.project, key, asked, project, sure) }).await;
            if let Ok(files) = &done {
                let set = |value| vec![Do::Set { key, value, project }];
                let step = Step { title: setting(row.title), back: set(was), again: set(value.clone()) };
                // И когда окно уже закрыли: набранное записывается последним и действует сразу.
                cx.update(|cx| {
                    crate::parts::wear(&files.layers, cx);
                    undo::done(&place.project, step, cx);
                });
            }
            let _ = this.update(cx, |this, cx| {
                this.hopes.retain(|h| h.turn != turn);
                this.turn_of_write += 1;
                if this.place != place {
                    return;
                }
                match done {
                    Ok(files) => this.took(files, cx),
                    Err(No::Refused(why)) => this.refuse(key, &why, cx),
                    Err(No::Weakens) => {
                        this.said = Some((key, Said::Weakens(value)));
                        cx.notify();
                    }
                }
            });
        }));
    }
}
