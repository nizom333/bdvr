//! Чтение изменений перед слиянием: лист поверх окна с файлами, строками и «Влить».
//! Какие файлы, что прочитано и какой коммит показан, знает инспектор (`diff::review`): лист только показывает.
mod files;
mod frame;
mod lines;
pub mod words;

use std::rc::Rc;

use bdvr_desk::diff::{Lines, Review};
use gpui::prelude::*;
use gpui::{
    App, Context, Entity, FocusHandle, KeyDownEvent, ScrollStrategy, Subscription, UniformListScrollHandle, Window,
    div, px,
};

use crate::inspector::{Inspector, Subject};
use crate::parts::Shared;
use crate::theme::size;

/// Размер листа и сколько вокруг него остаётся от окна.
const EXTENT: (f32, f32) = (960., 660.);
const AROUND: f32 = 40.;

/// Строки одного файла на одном коммите.
struct Shown {
    path: String,
    tip: String,
    /// `None` — ещё читаются.
    lines: Option<Result<Rc<Lines>, String>>,
    /// Самая длинная строка: по ней ширина прокрутки. Ищут один раз, а не в каждом кадре.
    longest: Option<usize>,
}

pub struct Sheet {
    shared: Shared,
    inspector: Entity<Inspector>,
    /// О ком лист: выбрали другое — он закрывается.
    issue: String,
    /// Последнее прочитанное из git: пока после «Прочитал» читается заново, экран не мигает.
    review: Option<Rc<Review>>,
    picked: Option<String>,
    /// Отмеченный файл, после которого пора к следующему.
    marked: Option<String>,
    shown: Option<Shown>,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    _watch: [Subscription; 1],
}

impl Sheet {
    pub(crate) fn new(
        shared: Shared,
        inspector: Entity<Inspector>,
        issue: String,
        picked: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let watch = cx.observe_in(&inspector, window, |this: &mut Self, _, window, cx| {
            if this.subject(cx).is_none() {
                this.close(window, cx);
            }
            cx.notify();
        });
        Self {
            shared,
            inspector,
            issue,
            review: None,
            picked,
            marked: None,
            shown: None,
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
            _watch: [watch],
        }
    }

    pub(crate) fn focus(&self) -> FocusHandle {
        self.focus.clone()
    }

    /// Какой файл открыт.
    pub fn picked(&self) -> Option<&str> {
        self.picked.as_deref()
    }

    fn subject(&self, cx: &App) -> Option<Subject> {
        self.inspector.read(cx).subject(cx).filter(|s| s.issue == self.issue)
    }

    /// Только свой лист: закрытие уже идёт — второе не нужно.
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let popups = self.shared.popups.clone();
        window.defer(cx, move |window, cx| {
            popups.update(cx, |popups, cx| popups.close(window, cx));
        });
    }

    fn pick(&mut self, path: String, cx: &mut Context<Self>) {
        self.picked = Some(path);
        cx.notify();
    }

    /// Стрелки ходят по файлам в том порядке, как они стоят слева.
    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some(review) = &self.review else { return };
        let at = review.files.iter().position(|f| Some(f.path.as_str()) == self.picked()).unwrap_or(0);
        let next = at.saturating_add_signed(by).min(review.files.len().saturating_sub(1));
        if let Some(file) = review.files.get(next) {
            let path = file.path.clone();
            self.pick(path, cx);
        }
    }

    /// «Прочитал» про открытый файл.
    fn mark(&mut self, cx: &mut Context<Self>) {
        let Some(review) = &self.review else { return };
        let Some(file) = review.files.iter().find(|f| Some(f.path.as_str()) == self.picked()) else { return };
        if file.place.is_none() || file.read {
            return;
        }
        // Отмечают только показанное.
        if !self.seen(&file.path, &review.tip) {
            return;
        }
        let (key, path) = (file.key.clone(), file.path.clone());
        self.marked = Some(path);
        self.inspector.update(cx, |inspector, cx| inspector.mark(key, cx));
    }

    /// Строки этого файла с этого коммита уже на экране.
    fn seen(&self, path: &str, tip: &str) -> bool {
        self.shown.as_ref().is_some_and(|s| s.path == path && s.tip == tip && matches!(s.lines, Some(Ok(_))))
    }

    /// Берёт у инспектора свежее и решает, какой файл открыт.
    fn follow(&mut self, subject: &Subject, cx: &mut Context<Self>) -> Option<String> {
        let found = self.inspector.update(cx, |inspector, cx| inspector.found(&subject.issue, subject.since, cx));
        match found {
            Some(Ok(review)) => self.review = Some(review),
            Some(Err(why)) => {
                self.review = None;
                return Some(why);
            }
            None => return None,
        }
        let review = self.review.as_ref()?;
        let at = |path: &str| review.files.iter().position(|f| f.path == path);
        if let Some(done) = self.marked.as_deref().and_then(at).filter(|i| review.files[*i].read) {
            self.marked = None;
            // Следующее непрочитанное после отмеченного, дальше — с начала.
            let (before, after) = review.files.split_at(done + 1);
            let next = after.iter().chain(before).find(|f| f.place.is_some() && !f.read);
            if let Some(next) = next {
                self.picked = Some(next.path.clone());
            }
        }
        if self.picked.as_deref().and_then(at).is_none() {
            let first = review.files.iter().find(|f| f.place.is_some() && !f.read).or(review.files.first());
            self.picked = first.map(|f| f.path.clone());
        }
        None
    }

    /// Строки открытого файла читает git: не на кадре.
    fn read_lines(&mut self, cx: &mut Context<Self>) {
        let (Some(review), Some(path)) = (&self.review, &self.picked) else { return };
        if self.shown.as_ref().is_some_and(|s| &s.path == path && s.tip == review.tip) {
            return;
        }
        let Some(source) = self.shared.state.read(cx).diffs() else { return };
        let (issue, path, tip) = (self.issue.clone(), path.clone(), review.tip.clone());
        self.shown = Some(Shown { path: path.clone(), tip: tip.clone(), lines: None, longest: None });
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        let asked = path.clone();
        let read = cx.background_spawn(async move { source.lines(&issue, &asked) });
        cx.spawn(async move |this, cx| {
            let lines = read.await.map(Rc::new);
            this.update(cx, |this, cx| {
                // Строки не того коммита, что в ревью, не показывают: сначала ревью заново.
                if lines.as_ref().is_ok_and(|l| l.tip != tip) {
                    (this.review, this.shown) = (None, None);
                    this.inspector.update(cx, |inspector, cx| inspector.stale(cx));
                    cx.notify();
                    return;
                }
                if let Some(shown) = this.shown.as_mut().filter(|s| s.path == path && s.tip == tip) {
                    shown.longest = lines.as_ref().ok().and_then(|l| longest(l));
                    shown.lines = Some(lines);
                    cx.notify();
                }
            })
        })
        .detach();
    }
}

impl Render for Sheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.shared.theme(window);
        let view = window.viewport_size();
        let width = EXTENT.0.min(f32::from(view.width) - AROUND);
        let height = EXTENT.1.min(f32::from(view.height) - AROUND);
        let sheet = div().id("read").flex().flex_col().w(px(width)).h(px(height)).line_height(px(size::LINE));
        let Some(subject) = self.subject(cx) else { return sheet };
        let trouble = self.follow(&subject, cx);
        self.read_lines(cx);
        let body = match (&self.review, trouble) {
            (Some(_), _) => {
                div().flex().flex_1().min_h_0().child(self.files(c, cx)).child(self.code(c, cx)).into_any_element()
            }
            (None, why) => {
                let color = if why.is_some() { c.youtx } else { c.dim };
                let words = why.unwrap_or_else(|| words::READING.to_owned());
                div().flex_1().p(px(16.)).text_color(color).child(words).into_any_element()
            }
        };
        let header = self.header(c, subject.title.clone(), cx);
        let footer = self.footer(c, &subject, cx);
        sheet
            .aria_label(words::NAME)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                match e.keystroke.key.as_str() {
                    "up" | "left" => this.step(-1, cx),
                    "down" | "right" => this.step(1, cx),
                    "space" => this.mark(cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .child(header)
            .child(body)
            .children(footer)
    }
}

fn longest(lines: &Lines) -> Option<usize> {
    lines.lines.iter().enumerate().max_by_key(|(_, l)| l.text.chars().count()).map(|(i, _)| i)
}
