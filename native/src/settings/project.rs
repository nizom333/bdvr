//! Раздел «Проект»: что нашла проверка готовности, скиллы очереди и начало контекста сессии.
use bdvr::setup::{Finding, Kind, Level};
use bdvr_desk::project::{self, Cure, Project, Stands, cure};
use gpui::prelude::*;
use gpui::{AnyElement, ClipboardItem, Context, Div, FontWeight, Role, div, px};

use super::{Group, Section, Settings, Side, View, words};
use crate::parts::{Button, Icon, icon, named};
use crate::theme::{Theme, radius, size};

pub const SECTION: Section = Section {
    name: "Проект",
    about: "Готов ли проект к очереди и что сессия получает в начале. Эта проверка ничего не стоит.",
    glyph: Icon::Proj,
    side: Side::Around,
    groups: &[Group { title: "", view: View::Project, rows: &[] }],
};

/// О чём сперва спросить: это стоит денег или теряет правки человека.
#[derive(Clone, PartialEq, Debug)]
enum Ask {
    /// Одна находка по её словам или все.
    Session(Option<String>),
    Replace,
}

#[derive(Default)]
pub(super) struct Ready {
    found: Option<Project>,
    ask: Option<Ask>,
    said: Option<String>,
}

/// Что в проекте на месте, когда ни одна находка не говорит обратного.
fn passed(found: &Project) -> Vec<String> {
    let has = |kind: Kind, file: &str| {
        found.report.findings.iter().any(|f| f.kind == kind && (kind != Kind::GateLoose || f.what.contains(file)))
    };
    let mut all = Vec::new();
    if !has(Kind::NoTasks, "") {
        all.push(words::tasks_there(found.own_tasks));
    }
    for (file, missing) in [(".bdvr/check", Kind::NoGate), (".bdvr/final", Kind::NoFinal)] {
        if !has(missing, file) && !has(Kind::GateLoose, file) && found.base.is_some() {
            all.push(words::committed(file));
        }
    }
    if let Some(base) = found.base.as_ref().filter(|_| !has(Kind::NoBase, "")) {
        all.push(words::branch_there(base));
    }
    if !has(Kind::NoProgram, "") {
        all.push(words::programs_there(found.own_tasks));
    }
    all
}

impl Settings {
    /// Перечитывает проверку, если открыт этот раздел.
    pub(super) fn reread_project(&mut self, cx: &mut Context<Self>) {
        if !self.sections[self.at].groups.iter().any(|g| matches!(g.view, View::Project)) {
            return;
        }
        let place = self.place.clone();
        let read = cx.background_spawn({
            let place = place.clone();
            async move { project::read(&place.home, &place.project) }
        });
        cx.spawn(async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |this, cx| {
                if this.place == place && this.ready.found.as_ref() != Some(&read) {
                    this.ready.found = Some(read);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn cured(&mut self, how: Cure, cx: &mut Context<Self>) {
        let at = self.place.project.clone();
        let done = cx.background_spawn(async move { project::apply(&at, how) });
        cx.spawn(async move |this, cx| {
            let done = done.await;
            let _ = this.update(cx, |this, cx| {
                this.ready.said = done.err();
                this.reread_project(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn start_session(&mut self, only: Option<String>, cx: &mut Context<Self>) {
        let place = self.place.clone();
        let done = cx.background_spawn(async move { project::fix(&place.home, &place.project, only.as_deref()) });
        self.ready.said = Some(words::FIXING.into());
        cx.spawn(async move |this, cx| {
            let done = done.await;
            let _ = this.update(cx, |this, cx| {
                this.ready.said = Some(done.map_or_else(|why| why, |said| words::fixed(&said)));
                this.reread_project(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn readiness(&self, c: &Theme, cx: &mut Context<Self>) -> Div {
        let list = div().flex().flex_col().flex_none().px(px(10.)).pb(px(10.));
        let Some(found) = &self.ready.found else {
            return list.child(div().text_color(c.dim).child(words::CHECKING));
        };
        let findings = &found.report.findings;
        let bad = findings.iter().filter(|f| f.level != Level::Note).count();
        let summary = words::readiness(found.report.ready(), bad);
        let all = findings.iter().any(|f| cure(f) == Cure::Session).then(|| {
            Button::new("fix-all", &self.shared, words::fix_all(bdvr::setup::BUDGET))
                .small()
                .primary()
                .disabled(project::fixing())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.ready.ask = Some(Ask::Session(None));
                    cx.notify();
                }))
        });
        let summary = named(div().id("summary"), Role::Heading, summary.clone())
            .font_weight(FontWeight::SEMIBOLD)
            .child(summary);
        let head = div().flex().flex_wrap().items_center().justify_between().gap(px(8.)).pb(px(10.));
        let said = self.ready.said.clone().map(|why| {
            named(div().id("ready-said"), Role::Alert, why.clone()).pb(px(8.)).text_color(c.youtx).child(why)
        });
        let cards = findings.iter().enumerate().map(|(n, f)| self.finding(n, f, c, cx));
        let cards: Vec<_> = cards.collect();
        let done = passed(found).into_iter().enumerate().map(|(n, words)| {
            named(div().id(("passed", n)), Role::ListItem, words.clone())
                .flex()
                .items_center()
                .gap(px(5.))
                .child(icon(Icon::Check, 12., c.dim))
                .child(words)
        });
        list.child(head.child(summary).children(all))
            .children(self.ask(c, cx))
            .children(said)
            .child(div().flex().flex_col().gap(px(7.)).children(cards))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_x(px(20.))
                    .gap_y(px(6.))
                    .px(px(10.))
                    .pt(px(14.))
                    .text_color(c.dim)
                    .children(done),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_start()
                    .gap(px(40.))
                    .pt(px(30.))
                    .child(self.skills(found, c))
                    .child(self.loaded(found, c)),
            )
    }

    fn finding(&self, n: usize, found: &Finding, c: &Theme, cx: &mut Context<Self>) -> Div {
        let how = cure(found);
        let (word, what, text) = (words::cure(how), found.what.clone(), found.how.clone());
        let button = Button::new(("cure", n), &self.shared, word)
            .name(format!("{word}: {what}"))
            .small()
            .back(c.tile2)
            .disabled(how == Cure::Session && project::fixing())
            .on_click(cx.listener(move |this, _, _, cx| {
                match how {
                    Cure::Session => this.ready.ask = Some(Ask::Session(Some(what.clone()))),
                    Cure::Replace => this.ready.ask = Some(Ask::Replace),
                    Cure::Copy => cx.write_to_clipboard(ClipboardItem::new_string(text.clone())),
                    Cure::Place | Cure::Drafts | Cure::Prime => this.cured(how, cx),
                }
                cx.notify();
            }));
        let dot = match found.level {
            Level::Stop => c.youtx,
            Level::Fix => c.ink,
            Level::Note => c.dim,
        };
        let title = named(div().id(("finding", n)), Role::ListItem, found.what.clone())
            .font_weight(FontWeight::MEDIUM)
            .child(found.what.clone());
        let words = div()
            .flex_1()
            .min_w_0()
            .child(title)
            .child(div().text_size(px(12.)).text_color(c.dim).child(found.how.clone()));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .px(px(14.))
            .py(px(8.))
            .rounded(px(radius::GROUP))
            .bg(c.tile)
            .child(div().flex_none().size(px(8.)).rounded(px(2.)).bg(dot))
            .child(words)
            .child(div().flex_none().child(button))
    }

    fn ask(&self, c: &Theme, cx: &mut Context<Self>) -> Option<Div> {
        let ask = self.ready.ask.clone()?;
        let (question, yes) = match &ask {
            Ask::Session(only) => (words::ask_session(only.as_deref(), bdvr::setup::BUDGET), words::RUN),
            Ask::Replace => (words::ASK_REPLACE.to_owned(), words::REPLACE),
        };
        let go = Button::new("ask-yes", &self.shared, yes).small().primary().on_click(cx.listener(
            move |this, _, _, cx| {
                this.ready.ask = None;
                match &ask {
                    Ask::Session(only) => this.start_session(only.clone(), cx),
                    Ask::Replace => this.cured(Cure::Replace, cx),
                }
                cx.notify();
            },
        ));
        let no = Button::new("ask-no", &self.shared, words::DONT).small().back(c.tile2).on_click(cx.listener(
            |this, _, _, cx| {
                this.ready.ask = None;
                cx.notify();
            },
        ));
        let question = named(div().id("ask"), Role::Alert, question.clone()).child(question);
        let buttons = div().flex().gap(px(6.)).pt(px(8.)).child(go).child(no);
        Some(
            div()
                .flex_none()
                .mb(px(10.))
                .px(px(14.))
                .py(px(10.))
                .rounded(px(radius::GROUP))
                .bg(c.wash)
                .child(question)
                .child(buttons),
        )
    }

    fn skills(&self, found: &Project, c: &Theme) -> Div {
        let rows = found.skills.iter().map(|(name, stands)| {
            let stands = words::stands(*stands);
            let ink = if stands == words::stands(Stands::Yes) { c.dim } else { c.ink };
            named(div().id(*name), Role::ListItem, format!("{name}, {stands}"))
                .flex()
                .gap(px(10.))
                .py(px(8.))
                .child(div().w(px(120.)).flex_none().font_family("Menlo").text_size(px(size::SMALL)).child(*name))
                .child(div().flex_1().min_w_0().text_color(c.dim).child(words::purpose(name)))
                .child(div().flex_none().text_color(ink).child(stands))
        });
        column(words::SKILLS).children(rows)
    }

    fn loaded(&self, found: &Project, c: &Theme) -> Div {
        let rows = found.report.loaded.iter().enumerate().map(|(n, file)| {
            let lines = words::lines(file.lines);
            named(div().id(("loaded", n)), Role::ListItem, format!("{}, {lines}", file.path))
                .flex()
                .justify_between()
                .gap(px(10.))
                .py(px(8.))
                .child(
                    div().min_w_0().truncate().font_family("Menlo").text_size(px(size::SMALL)).child(file.path.clone()),
                )
                .child(div().flex_none().text_color(c.dim).child(lines))
        });
        let total = words::total(found.report.lines, bdvr::setup::MAX_LINES);
        let total: AnyElement = named(div().id("total"), Role::Label, total.clone())
            .pt(px(6.))
            .text_size(px(12.))
            .text_color(c.dim)
            .child(total)
            .into_any_element();
        column(words::LOADED).children(rows).child(total)
    }
}

fn column(title: &'static str) -> Div {
    let title = named(div().id(title), Role::Heading, title).pb(px(6.)).font_weight(FontWeight::SEMIBOLD).child(title);
    div().flex().flex_col().flex_1().min_w(px(260.)).child(title)
}
