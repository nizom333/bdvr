//! Вкладки «Решить вам» — только показать и открыть — и «Плохие места».
use bdvr::clean::Choice;
use bdvr::tidy::Spot;
use bdvr::words::{doubt_branch, space, spot, spot_title};
use gpui::prelude::*;
use gpui::{Context, Div, Role, div, px};

use super::parts::{badge, head, tile, two};
use super::{Clean, words};
use crate::parts::{Button, Icon, reach};
use crate::theme::Theme;
use crate::theme::{radius, size};

fn glyph(kind: &str) -> Icon {
    match kind {
        "branch" => Icon::Branch,
        "build" => Icon::Dir,
        "path" => Icon::Link,
        _ => Icon::Doc,
    }
}

fn row() -> Div {
    div().flex().flex_wrap().items_center().gap(px(10.)).min_h(px(48.)).px(px(12.)).py(px(8.))
}

impl Clean {
    pub(super) fn own(&self, c: Theme, cx: &mut Context<Self>) -> Div {
        let Some(seen) = &self.seen else { return div() };
        let decide = &seen.overview.decide;
        let rows = decide.iter().enumerate().map(|(at, choice)| self.choice(c, at, decide.len(), choice, cx));
        let rows: Vec<Div> = rows.collect();
        let none = decide.is_empty().then(|| div().text_color(c.dim).child(words::OWN_NONE));
        let list = div().flex().flex_col().gap(px(3.)).children(rows);
        div().flex().flex_col().child(head(&c, None, words::OWN_SUB)).children(none).child(list)
    }

    fn choice(&self, c: Theme, at: usize, of: usize, choice: &Choice, cx: &mut Context<Self>) -> Div {
        let under = match (&choice.file, choice.line) {
            (Some(file), Some(line)) => format!("{} — {file}:{line}", choice.why),
            _ => choice.why.clone(),
        };
        let size = choice.size.map(|s| div().flex_none().text_color(c.dim).child(space(s)));
        let (what, file, line) = (choice.what.clone(), choice.file.clone(), choice.line);
        let to = cx.entity();
        let act = match choice.kind {
            "branch" => {
                let branch = what.strip_prefix(&doubt_branch("")).unwrap_or(&what).to_owned();
                Button::new(("commits", at), &self.shared, words::COMMITS).on_click(move |_, _, cx| {
                    let branch = branch.clone();
                    to.update(cx, |this, cx| this.commits_of(branch, cx));
                })
            }
            "path" => Button::new(("open", at), &self.shared, words::OPEN).on_click(move |_, _, cx| {
                let Some(file) = file.clone() else { return };
                let line = line.and_then(|l| u32::try_from(l).ok()).unwrap_or(1);
                to.update(cx, |this, cx| this.ask("open", cx, move |s| s.open(&file, line), |_, ()| {}));
            }),
            _ => Button::new(("show", at), &self.shared, words::SHOW).icon(Icon::Finder).on_click(move |_, _, cx| {
                if let Some(source) = to.read(cx).shared.state.read(cx).cleaner() {
                    cx.reveal_path(&source.located(&what));
                }
            }),
        };
        let commits =
            choice.what.strip_prefix(&doubt_branch("")).and_then(|branch| self.commits.get(branch)).map(|lines| {
                let none = lines.is_empty().then(|| div().child(words::NO_COMMITS));
                let lines = lines.iter().map(|l| div().truncate().child(l.clone()));
                let list = div().pl(px(48.)).pr(px(12.)).pb(px(8.)).text_size(px(size::SMALL)).text_color(c.dim);
                list.children(none).children(lines)
            });
        let line = row()
            .child(badge(&c, glyph(choice.kind)))
            .child(two(&c, choice.what.clone(), under).min_w(px(220.)))
            .children(size)
            .child(act);
        tile(&c, at, of).child(line).children(commits)
    }

    fn commits_of(&mut self, branch: String, cx: &mut Context<Self>) {
        if self.commits.remove(&branch).is_some() {
            cx.notify();
            return;
        }
        let asked = branch.clone();
        self.ask(
            "commits",
            cx,
            move |s| s.commits(&asked),
            |this, lines| {
                this.commits.insert(branch, lines);
            },
        );
    }

    pub(super) fn bad(&self, c: Theme, cx: &mut Context<Self>) -> Div {
        let Some(seen) = &self.seen else { return div() };
        let spots = &seen.spots;
        let (state, dark) = (self.shared.state.clone(), self.shared.dark);
        let every = reach(div().id("every"), Role::Link, words::searches(seen.every), c.blue.opacity(0.7))
            .rounded(px(radius::BUTTON))
            .px(px(4.))
            .text_color(c.blue)
            .child(words::searches(seen.every))
            .on_click(move |_, _, cx| crate::settings::open_at(&state, dark, "retro.every", cx));
        let to = cx.entity();
        let search = Button::new("search", &self.shared, words::SEARCH)
            .icon(Icon::Search)
            .agent()
            .busy(self.busy == Some("search"))
            .disabled(self.busy.is_some())
            .on_click(move |_, _, cx| {
                to.update(cx, |this, cx| {
                    this.told.clear();
                    this.ask("search", cx, |s| s.search(), |this, lines| this.told = lines);
                })
            });
        let to = cx.entity();
        let all = (spots.len() > 1).then(|| {
            Button::new("record-all", &self.shared, words::RECORD_ALL)
                .busy(self.busy == Some("record"))
                .disabled(self.busy.is_some())
                .on_click(move |_, _, cx| {
                    to.update(cx, |this, cx| {
                        let all = this.seen.as_ref().map(|s| s.spots.clone()).unwrap_or_default();
                        this.record(all, cx);
                    })
                })
        });
        let rows = spots.iter().enumerate().map(|(at, s)| self.spot(c, at, spots.len(), s, cx));
        let rows: Vec<Div> = rows.collect();
        let none = spots.is_empty().then(|| div().text_color(c.dim).child(words::BAD_NONE));
        let searching = (self.busy == Some("search")).then(|| div().pb(px(8.)).child(words::SEARCHING));
        let told = self.told.iter().map(|l| div().pb(px(4.)).child(l.clone()));
        div()
            .flex()
            .flex_col()
            .child(head(&c, None, words::BAD_SUB).child(every).child(search).children(all))
            .children(searching)
            .children(told)
            .children(none)
            .child(div().flex().flex_col().gap(px(3.)).children(rows))
    }

    fn spot(&self, c: Theme, at: usize, of: usize, found: &Spot, cx: &mut Context<Self>) -> Div {
        let (to, it) = (cx.entity(), found.clone());
        let record = Button::new(("record", at), &self.shared, words::RECORD).disabled(self.busy.is_some()).on_click(
            move |_, _, cx| {
                let it = it.clone();
                to.update(cx, |this, cx| this.record(vec![it], cx));
            },
        );
        let (to, it) = (cx.entity(), found.clone());
        let fine = Button::new(("fine", at), &self.shared, words::FINE).disabled(self.busy.is_some()).on_click(
            move |_, _, cx| {
                let it = it.clone();
                to.update(cx, |this, cx| this.ask("hide", cx, move |s| s.hide(&it), |_, ()| {}));
            },
        );
        let line = row()
            .child(badge(&c, Icon::Code))
            .child(two(&c, spot_title(found), spot(found)).min_w(px(220.)))
            .child(record)
            .child(fine);
        tile(&c, at, of).child(line)
    }

    fn record(&mut self, spots: Vec<Spot>, cx: &mut Context<Self>) {
        self.told.clear();
        self.ask("record", cx, move |s| s.record(&spots), |this, ids| this.told = vec![words::recorded(&ids)]);
    }
}
