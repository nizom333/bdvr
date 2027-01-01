//! Прошлая ночь: заголовок, ждущее, места очереди, «Решила без вас» и «Влито».
use bdvr::decided::{Shown, What};
use bdvr::digest::{Digest, Merged, Stint};
use bdvr::spans::Phase;
use bdvr_desk::digest::Night;
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Role, Window, div, px, relative};
use jiff::Timestamp;

use super::{Opened, Summary, lead, words};
use crate::auto::glyph;
use crate::parts::{Button, Icon, icon, named, reach};
use crate::state::Room;
use crate::theme::{Theme, radius, size};

/// Уже этого колонки строк «Решила без вас» и «Влито» встают друг под другом.
const NARROW: f32 = 620.;
/// Сколько строк видно сразу.
const DECIDED: usize = 5;
const MERGED: usize = 5;
/// Ширина подписи места.
const LANE: f32 = 78.;

fn section(title: &'static str) -> gpui::Stateful<Div> {
    let head = named(div().id(title), Role::Heading, title);
    head.text_size(px(size::TITLE)).font_weight(FontWeight::SEMIBOLD).child(title)
}

/// С какого и по какое время очередь что-то делала.
fn hours(digest: &Digest) -> Option<(Timestamp, Timestamp)> {
    let stints = || digest.places.iter().flatten().chain(&digest.waited);
    let from = stints().map(|s| s.from).min()?;
    let to = stints().map(|s| s.to).max()?;
    (from < to).then_some((from, to))
}

impl Summary {
    pub(super) fn night_view(&self, c: Theme, seen: &Night, width: f32, _: &mut Window, cx: &mut Context<Self>) -> Div {
        let digest = &seen.digest;
        let all = div().flex().flex_col();
        if digest.merged.is_empty() && digest.places.is_empty() && digest.decided.is_empty() {
            let head = lead(c, words::EMPTY_NIGHT.into(), Some(words::EMPTY_NIGHT_SAID.into()));
            return all.child(head).child(self.todo(c, &seen.todo, cx));
        }
        let landed: Vec<_> = digest.landed.iter().map(|w| (w.title.clone(), w.base.clone())).collect();
        let head = words::head(false, digest.merged.len(), &landed);
        let said = words::said_night(hours(digest), digest.decided.len());
        all.child(lead(c, head, Some(said)))
            .child(self.todo(c, &seen.todo, cx))
            .children(self.lanes(c, digest, width))
            .children((!digest.decided.is_empty()).then(|| self.decided(c, &digest.decided, width < NARROW, cx)))
            .children((!digest.merged.is_empty()).then(|| self.merged(c, &digest.merged, width < NARROW, cx)))
    }

    /// Шкала мест за ночь: кто когда что делал.
    fn lanes(&self, c: Theme, digest: &Digest, width: f32) -> Option<Div> {
        let (from, to) = hours(digest)?;
        let span = to.duration_since(from).as_secs().max(1) as f32;
        let at = |t: Timestamp| (t.duration_since(from).as_secs() as f32 / span).clamp(0., 1.);
        let lane = |i: usize, name: String, strong: bool, stints: &[Stint]| {
            let mut titles: Vec<&str> = stints.iter().map(|s| s.title.as_str()).collect();
            titles.dedup();
            let said = format!("{name}: {}", titles.join(", "));
            let bars = stints.iter().filter_map(|s| {
                let (left, right) = (at(s.from), at(s.to));
                let (back, ink, label) = match s.phase {
                    Phase::Closed => return None,
                    Phase::Works => (c.blue, c.bluet, ""),
                    Phase::Checks | Phase::Accept | Phase::Merge => (c.btn, c.btnt, ""),
                    Phase::Limit => (c.bluesoft, c.bluetx, words::LIMIT),
                    Phase::Human | Phase::Silent => (c.you, c.yout, words::WAITS_YOU),
                };
                // Подпись — только там, где она помещается целиком.
                let fits = (right - left) * (width - LANE) > label.chars().count() as f32 * 6.5 + 10.;
                let bar = div().absolute().top(px(3.)).bottom(px(3.)).left(relative(left)).w(relative(right - left));
                let bar = bar.min_w(px(2.)).rounded(px(3.)).bg(back).px(px(5.)).text_color(ink).truncate();
                Some(bar.text_size(px(size::SMALL)).line_height(px(20.)).children(fits.then_some(label)))
            });
            let label = div().w(px(LANE)).flex_none().flex().items_center().gap(px(5.)).text_size(px(size::SMALL));
            let glyph = if strong { Icon::Me } else { Icon::Model };
            let label = label.child(icon(glyph, 13., if strong { c.ink } else { c.dim }));
            let label =
                label.when(strong, |d| d.font_weight(FontWeight::SEMIBOLD)).when(!strong, |d| d.text_color(c.dim));
            let track = div().relative().flex_1().min_w_0().h(px(26.)).rounded(px(radius::JOINT)).bg(c.tile);
            named(div().id(("digest-lane", i)), Role::ListItem, said)
                .flex()
                .items_center()
                .child(label.child(name))
                .child(track.children(bars.collect::<Vec<_>>()))
        };
        let places = digest.places.iter().enumerate().map(|(i, s)| lane(i, words::lane(i + 1), false, s));
        let mut all = div().flex().flex_col().gap(px(3.)).pb(px(14.)).children(places.collect::<Vec<_>>());
        if !digest.waited.is_empty() {
            all = all.child(lane(digest.places.len(), words::YOU.into(), true, &digest.waited));
        }
        // Часовые отметки; тесно — через несколько часов, чтобы подписи не слипались.
        let first = from.as_second().div_euclid(3600) + 1;
        let last = to.as_second().div_euclid(3600);
        let room = (((width - LANE) / 48.) as i64).max(1);
        let step = ((last - first + 1) + room - 1).div_euclid(room).max(1);
        let ticks = (first..=last).step_by(step as usize).filter_map(|hour| {
            let t = Timestamp::from_second(hour * 3600).ok()?;
            let left = at(t);
            (left < 0.94).then(|| div().absolute().left(relative(left)).child(words::clock(t)))
        });
        let ticks = div().relative().flex_1().h(px(14.)).children(ticks.collect::<Vec<_>>());
        let ruler = div().flex().text_size(px(11.)).text_color(c.dim).child(div().w(px(LANE)).flex_none());
        Some(all.child(ruler.child(ticks)))
    }

    fn decided(&self, c: Theme, all: &[Shown], narrow: bool, cx: &mut Context<Self>) -> Div {
        let to = self.shared.state.clone();
        let link = reach(div().id("digest-decisions"), Role::Link, words::ALL_DECISIONS, c.blue.opacity(0.7))
            .text_color(c.blue)
            .cursor_pointer()
            .child(words::ALL_DECISIONS)
            .on_click(move |_, _, cx| {
                to.update(cx, |state, cx| {
                    state.show_auto_tab(crate::auto::TAB_LOG);
                    state.go_to(Room::Auto);
                    cx.notify();
                })
            });
        let head = div().flex().items_baseline().justify_between().gap(px(8.)).pb(px(2.));
        let head = head.child(section(words::DECIDED)).child(link);
        let rows = all.iter().take(DECIDED).enumerate().map(|(i, one)| self.row(c, i, one, narrow, cx));
        div().flex().flex_col().pb(px(14.)).child(head).children(rows.collect::<Vec<_>>())
    }

    fn row(&self, c: Theme, i: usize, one: &Shown, narrow: bool, cx: &mut Context<Self>) -> Div {
        let when = words::clock(one.at);
        let whose = match one.title.is_empty() {
            true => one.issue.clone().unwrap_or_default(),
            false => one.title.clone(),
        };
        let what = div().flex().items_center().gap(px(6.));
        let what =
            what.child(icon(glyph(one.case), 15., c.ink)).child(div().flex_1().min_w_0().child(one.what.clone()));
        let why = div().text_color(c.dim).child(one.why.clone());
        let name = div().font_weight(FontWeight::MEDIUM).child(whose.clone());
        let middle = div().flex().flex_1().min_w_0();
        let middle = match narrow {
            true => middle.flex_col().child(name).child(what).child(why),
            false => middle
                .items_center()
                .gap(px(10.))
                .child(name.w(px(190.)).flex_none())
                .child(what.flex_1().min_w_0())
                .child(why.flex_1().min_w_0()),
        };
        let said = format!("{when}, {whose}: {}. {}", one.what, one.why);
        let row = named(div().id(("digest-decided", i)), Role::ListItem, said)
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(10.))
            .child(div().w(px(40.)).flex_none().text_color(c.dim).child(when.clone()))
            .child(middle);
        let row = div().flex().items_center().gap(px(10.)).min_h(px(34.)).py(px(3.)).child(row);
        let key = format!("{} {}", one.at, whose);
        let button = one.back.first().map(|back| {
            let said = match back.what {
                What::Revert => words::revert(back.base.as_deref().unwrap_or_default()),
                What::Answer => words::ANSWER.into(),
                What::Flaky => words::FLAKY.into(),
            };
            let button = Button::new(("digest-back", i), &self.shared, said.clone())
                .name(format!("{said}: {whose}, {when}"))
                .small()
                .back(c.tile2)
                .busy(self.doing.going.as_ref() == Some(&key))
                .disabled(self.doing.going.is_some());
            let (what, backs, key) = (back.what, one.back.clone(), key.clone());
            let ask = words::ask_revert(&whose, back.base.as_deref().unwrap_or_default());
            button.on_click(cx.listener(move |this, _, _, cx| match what {
                What::Revert => {
                    this.doing.confirm = Some((key.clone(), ask.clone(), backs.clone()));
                    cx.notify();
                }
                What::Flaky => this.take_back(key.clone(), backs.clone(), cx),
                // Новый ответ пишут там, где видно всё решение.
                What::Answer => this.shared.state.update(cx, |state, cx| {
                    state.show_auto_tab(crate::auto::TAB_LOG);
                    state.go_to(Room::Auto);
                    cx.notify();
                }),
            }))
        });
        let confirm = self.confirm(c, &key, cx);
        div()
            .flex()
            .flex_col()
            .when(i > 0, |d| d.border_t_1().border_color(c.line))
            .child(row.children(button))
            .children(confirm)
    }

    /// Вопрос перед откатом, под тем, откуда его начали.
    pub(super) fn confirm(&self, c: Theme, key: &str, cx: &mut Context<Self>) -> Option<Div> {
        let (_, ask, backs) = self.doing.confirm.as_ref().filter(|(of, ..)| of == key)?;
        let text = named(div().id("digest-ask"), Role::Alert, ask.clone()).child(ask.clone());
        let (backs, key) = (backs.clone(), key.to_owned());
        let yes = Button::new("digest-yes", &self.shared, words::REMOVE).primary().small();
        let yes = yes.on_click(cx.listener(move |this, _, _, cx| this.take_back(key.clone(), backs.clone(), cx)));
        let no = Button::new("digest-no", &self.shared, words::LEAVE).small();
        let no = no.on_click(cx.listener(|this, _, _, cx| {
            this.doing.confirm = None;
            cx.notify();
        }));
        let strip = div().flex().flex_wrap().items_center().gap(px(8.)).p(px(10.)).mb(px(8.));
        let strip = strip.rounded(px(radius::BLOCK)).bg(c.tile2);
        Some(strip.child(text.flex_1().min_w(px(200.))).child(yes).child(no))
    }

    fn merged(&self, c: Theme, all: &[Merged], narrow: bool, cx: &mut Context<Self>) -> Div {
        let shown = if self.all_merged { all.len() } else { MERGED };
        let rows = all.iter().take(shown).enumerate().map(|(i, one)| {
            let number = one.issue.rsplit_once('-').map_or(one.issue.as_str(), |(_, n)| n).to_owned();
            let title = if one.title.is_empty() { one.issue.clone() } else { one.title.clone() };
            let took = (one.seconds > 0).then(|| words::took(one.seconds));
            let lines = one.lines.map(|l| words::lines(l.added, l.removed));
            let said = format!("{}, {title}", words::clock(one.at));
            let issue = one.issue.clone();
            let column = |w: f32| div().w(px(w)).flex_none().text_color(c.dim);
            reach(div().id(("digest-merged", i)), Role::Button, said, c.blue.opacity(0.7))
                .flex()
                .items_center()
                .gap(px(8.))
                .min_h(px(28.))
                .rounded(px(7.))
                .cursor_pointer()
                .hover(|d| d.bg(c.tile))
                .child(
                    column(62.)
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .child(icon(if one.reverted { Icon::Undo } else { Icon::Ok }, 13., c.dim))
                        .child(words::clock(one.at)),
                )
                .when(!narrow, |d| d.child(column(52.).truncate().child(number)))
                .child(div().flex_1().min_w_0().font_weight(FontWeight::MEDIUM).child(title))
                .child(column(62.).children(took))
                .when(!narrow, |d| d.child(column(86.).flex().justify_end().children(lines)))
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(Opened(issue.clone()))))
        });
        let more = (all.len() > MERGED).then(|| {
            let said = if self.all_merged { words::HIDE_ALL.to_owned() } else { words::show_all(all.len()) };
            let more = Button::new("digest-more", &self.shared, said).small().quiet();
            div().flex().pt(px(4.)).child(more.on_click(cx.listener(|this, _, _, cx| {
                this.all_merged = !this.all_merged;
                cx.notify();
            })))
        });
        let head = section(words::MERGED).pb(px(2.));
        div().flex().flex_col().child(head).children(rows.collect::<Vec<_>>()).children(more)
    }
}
