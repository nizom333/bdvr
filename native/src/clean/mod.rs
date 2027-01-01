//! «Уборка»: мусор, который убирает программа, то, что решает человек, и плохие места кода.
//! Всё читается и делается в фоне; модель спрашивает только кнопка поиска.
mod junk;
mod parts;
mod rest;
pub(crate) mod words;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bdvr::clean::{Item, Kind};
use bdvr::words::space;
use bdvr_desk::clean::Seen;
use gpui::prelude::*;
use gpui::{Context, FocusHandle, ScrollHandle, Window, div, px};

use crate::parts::{Icon, Scroll, Segmented, Shared};
use crate::state::{Cleaner, Room};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Tab {
    #[default]
    Junk,
    Own,
    Bad,
}

/// Чем кончилась последняя уборка.
struct Done {
    said: String,
    freed: u64,
    stayed: Vec<String>,
}

pub struct Clean {
    shared: Shared,
    scroll: Scroll,
    tab: Tab,
    seen: Option<Seen>,
    /// Комната на экране: вернувшись, смотрим заново.
    here: bool,
    project: Option<std::path::PathBuf>,
    /// Номер чтения: ответ на прежнее не нужен.
    asked: u64,
    /// Идёт поручение: второе не начинаем.
    busy: Option<&'static str>,
    error: Option<String>,
    /// Что назвали в вопросе: убирается ровно это.
    confirm: Option<Vec<Item>>,
    /// «Убрать всё»: под вопросом кнопки нет, а клавиатура потом возвращается к ней.
    asker: FocusHandle,
    done: Option<Done>,
    /// Что сказал поиск или запись в задачи.
    told: Vec<String>,
    open: HashSet<Kind>,
    commits: HashMap<String, Vec<String>>,
    /// Ширина середины окна.
    room: f32,
}

impl Clean {
    pub fn new(shared: Shared, cx: &mut Context<Self>) -> Self {
        cx.observe(&shared.state, |this: &mut Self, _, cx| {
            this.sync(cx);
            cx.notify();
        })
        .detach();
        let mut this = Self {
            shared,
            scroll: Scroll::of(ScrollHandle::new()),
            tab: Tab::default(),
            seen: None,
            here: false,
            project: None,
            asked: 0,
            busy: None,
            error: None,
            confirm: None,
            asker: cx.focus_handle(),
            done: None,
            told: Vec::new(),
            open: HashSet::new(),
            commits: HashMap::new(),
            room: 0.,
        };
        this.sync(cx);
        this
    }

    pub fn fit(&mut self, room: f32) {
        self.room = room;
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        let state = self.shared.state.read(cx);
        let here = state.room() == Room::Clean;
        let project = state.place().map(|p| p.project.clone());
        if project != self.project {
            // Всё виденное и спрошенное — о прежнем проекте.
            (self.seen, self.confirm, self.done, self.error, self.busy) = Default::default();
            (self.told, self.commits, self.open) = Default::default();
            (self.project, self.here) = (project, false);
            self.asked += 1;
        }
        if here && !self.here {
            self.confirm = None;
            self.load(cx);
        }
        self.here = here;
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.shared.state.read(cx).cleaner() else { return };
        self.asked += 1;
        let asked = self.asked;
        let done = cx.background_spawn(async move { source.seen() });
        cx.spawn(async move |this, cx| {
            let done = done.await;
            // Окно уже закрыто — показывать некому.
            let _ = this.update(cx, |this, cx| {
                if this.asked != asked {
                    return;
                }
                match done {
                    Ok(seen) => this.take(seen),
                    Err(why) => this.error = Some(why),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn take(&mut self, seen: Seen) {
        if self.seen.is_none() {
            self.open.extend(seen.overview.kinds.iter().find(|h| h.count > 0).map(|h| h.kind));
        }
        self.seen = Some(seen);
    }

    /// Поручение в фоне; после него всё читается заново.
    fn ask<T: Send + 'static>(
        &mut self,
        what: &'static str,
        cx: &mut Context<Self>,
        job: impl FnOnce(Arc<dyn Cleaner>) -> Result<T, String> + Send + 'static,
        then: impl FnOnce(&mut Self, T) + 'static,
    ) {
        if self.busy.is_some() {
            return;
        }
        let Some(source) = self.shared.state.read(cx).cleaner() else { return };
        (self.busy, self.error) = (Some(what), None);
        let project = self.project.clone();
        let done = cx.background_spawn(async move { job(source) });
        cx.spawn(async move |this, cx| {
            let done = done.await;
            let _ = this.update(cx, |this, cx| {
                if this.project != project {
                    return;
                }
                this.busy = None;
                match done {
                    Ok(value) => then(this, value),
                    Err(why) => this.error = Some(why),
                }
                this.load(cx);
                this.shared.state.update(cx, |state, _| state.reread());
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn total(&self) -> u64 {
        self.seen.iter().flat_map(|s| &s.overview.kinds).map(|h| h.size).sum()
    }

    fn header(&self, c: crate::theme::Theme, cx: &mut Context<Self>) -> gpui::Div {
        let extra = if self.total() > 0 { space(self.total()) } else { String::new() };
        let project = self.seen.as_ref().map_or("", |s| s.project.as_str());
        let said = words::said(project, &extra);
        let note = |n: usize| if n == 0 { String::new() } else { n.to_string() };
        let (own, bad) = self.seen.as_ref().map_or((0, 0), |s| (s.overview.decide.len(), s.spots.len()));
        let tabs = [Tab::Junk, Tab::Own, Tab::Bad];
        let chosen = tabs.iter().position(|t| *t == self.tab).unwrap_or(0);
        let to = cx.entity();
        let middle = Segmented::new("clean-tabs", &self.shared, chosen)
            .choice(words::TAB_JUNK, Some(Icon::Trash))
            .choice(words::TAB_OWN, Some(Icon::Ask))
            .note(note(own))
            .choice(words::TAB_BAD, Some(Icon::Search))
            .note(note(bad))
            .on_pick(move |i, _, cx| {
                to.update(cx, |this, cx| {
                    (this.tab, this.confirm) = (tabs[i], None);
                    cx.notify();
                })
            });
        crate::top::screen(&self.shared, c, words::TITLE.into(), said, middle, false, cx)
    }
}

impl Render for Clean {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.shared.theme(window);
        let header = self.header(c, cx);
        // Поля у содержимого, а не у области прокрутки: полоса ложится в поле.
        let body = div().flex().flex_col().px(px(14.)).pt(px(12.)).pb(px(12.));
        let error = self.error.clone().map(|why| parts::alert(&c, why));
        let body = body.children(error);
        let body = match &self.seen {
            None => {
                let placed = self.shared.state.read(cx).cleaner().is_some();
                let missing = if placed { words::READING } else { words::NOTHING };
                body.when(self.error.is_none(), |b| b.child(div().text_color(c.dim).child(missing)))
            }
            Some(_) => match self.tab {
                Tab::Junk => body.child(self.junk(c, cx)),
                Tab::Own => body.child(self.own(c, cx)),
                Tab::Bad => body.child(self.bad(c, cx)),
            },
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .pt_3()
            .child(header.px(px(14.)).pb(px(4.)))
            .child(div().flex_1().min_h_0().child(self.scroll.area("clean", &c, body)))
    }
}

impl crate::parts::Part for Clean {}
