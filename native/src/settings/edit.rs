//! Файлы настроек за окном: чтение и запись в фоне, поля с текстом и отказы.
use std::path::Path;
use std::time::Duration;

use bdvr::settings::{self, Entry, Value};
use bdvr_desk::settings::{self as files, Files, No};
use gpui::prelude::*;
use gpui::{Context, Entity, Focusable, Subscription, Task, Window};

use super::seen::{Seen, seen};
use super::{Control, Row, Settings, words};
use crate::commands::undo::{self, Do, Step};
use crate::commands::words::setting;
use crate::parts::{Input, Typed};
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

pub(super) struct Field {
    pub input: Entity<Input>,
    _typed: Subscription,
    _left: Subscription,
}

pub(super) fn entry(row: &Row) -> &'static Entry {
    settings::find(row.key).expect("строка раздела названа ключом настройки")
}

fn text_of(value: &Value) -> String {
    match value {
        Value::Unset => String::new(),
        value => bdvr::words::shown(value),
    }
}

impl Settings {
    /// Перечитывает файлы, пока окно открыто.
    pub(super) fn watch(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let mut measuring = false;
            while this
                .update(cx, |this, cx| {
                    this.reread(cx);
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
        (self.files, self.said, self.naming) = (None, None, None);
        self.hopes.clear();
        self.fields.clear();
        (self.facts, self.measure_said, self.adding, self.list_said) = Default::default();
        self.reread(cx);
        self.reread_facts(cx);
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
    fn refuse(&mut self, key: &'static str, why: &str, cx: &mut Context<Self>) {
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
        if let Some((Some(key), why)) = refused {
            self.refuse(key, &why, cx);
        }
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
        (self.picked, self.said) = (Some(key), None);
        cx.notify();
        if self.seen(row).is_none_or(|now| now.locked.is_some() || now.here == value) {
            return;
        }
        self.turn_of_write += 1;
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
            if done.is_ok() {
                let set = |value| vec![Do::Set { key, value, project }];
                let step = Step { title: setting(row.title), back: set(was), again: set(value.clone()) };
                // И когда окно уже закрыли: набранное записывается последним.
                cx.update(|cx| undo::done(&place.project, step, cx));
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

    /// Поле строки: у текста и списка слов оно всегда, у выбора — пока набирают своё имя.
    pub(super) fn field(&mut self, row: &'static Row, window: &mut Window, cx: &mut Context<Self>) -> Entity<Input> {
        if let Some(field) = self.fields.get(row.key) {
            return field.input.clone();
        }
        let (name, hint) = match row.control {
            Control::Text(hint) => (row.title.to_owned(), hint),
            Control::Words(hint) => (words::add_to(row.title), hint),
            _ => (row.title.to_owned(), words::OWN_HINT),
        };
        let input = cx.new(|cx| Input::new(&self.shared, name, cx).placeholder(hint).bare());
        if matches!(row.control, Control::Text(_))
            && let Some(now) = self.seen(row)
        {
            input.update(cx, |input, cx| input.set_text(text_of(&now.value), cx));
        }
        let typed = cx.subscribe(&input, move |this: &mut Self, _, event: &Typed, cx| {
            if *event == Typed::Submit {
                this.commit(row, cx);
            }
        });
        let left = cx.on_blur(&input.focus_handle(cx), window, move |this, _, cx| this.commit(row, cx));
        self.fields.insert(row.key, Field { input: input.clone(), _typed: typed, _left: left });
        input
    }

    /// Забирает набранное в поле строки.
    pub(super) fn commit(&mut self, row: &'static Row, cx: &mut Context<Self>) {
        let Some(field) = self.fields.get(row.key).map(|f| f.input.clone()) else { return };
        let text = field.read(cx).text().trim().to_owned();
        let Some(now) = self.seen(row) else { return };
        match row.control {
            Control::Text(_) if text == text_of(&now.value) => {}
            Control::Text(_) if text.is_empty() => self.set(row, None, false, cx),
            Control::Text(_) => self.set_text(row, &text, cx),
            _ if text.is_empty() => self.naming = None,
            Control::Words(_) => {
                field.update(cx, |field, cx| field.set_text("", cx));
                let had = text_of(&now.value);
                let all = if had.is_empty() { text } else { format!("{had},{text}") };
                self.set_text(row, &all, cx);
            }
            _ => {
                self.naming = None;
                self.fields.remove(row.key);
                self.set_text(row, &text, cx);
            }
        }
        cx.notify();
    }

    /// Окно закрывают: набранное, но не отправленное, записать.
    pub(super) fn commit_all(&mut self, cx: &mut Context<Self>) {
        let rows = self.sections.iter().flat_map(|s| s.groups).flat_map(|g| g.rows);
        for row in rows.filter(|r| self.fields.contains_key(r.key)).collect::<Vec<_>>() {
            self.commit(row, cx);
        }
    }

    /// Ставит в поля то, что в файлах: пришло новое или в набранном отказано.
    pub(super) fn refill(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.refill) {
            return;
        }
        let refused = self.said.as_ref().filter(|(_, said)| matches!(said, Said::Refused(_))).map(|(key, _)| *key);
        let rows = self.sections.iter().flat_map(|s| s.groups).flat_map(|g| g.rows);
        for row in rows.filter(|r| matches!(r.control, Control::Text(_))) {
            let (Some(field), Some(now)) = (self.fields.get(row.key), self.seen(row)) else { continue };
            let (input, text) = (field.input.clone(), text_of(&now.value));
            // Под курсором человек набирает своё; отказанное прежним заменить можно и там.
            let typing = input.focus_handle(cx).is_focused(window) && refused != Some(row.key);
            if !typing && input.read(cx).text() != text {
                input.update(cx, |input, cx| input.set_text(text, cx));
            }
        }
    }
}
