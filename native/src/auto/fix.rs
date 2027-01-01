//! Вкладка «Что чинит сама»: случай, цепочка шагов очереди и выключатель. Пределы — ключи настроек.
use bdvr::engine;
use bdvr::settings::{self, Origin, Value};
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Role, Toggled, canvas, div, px};

use super::when::piece;
use super::{Auto, words};
use crate::parts::{Icon, Switch, draw, icon, named, reach};
use crate::theme::{Theme, radius, size};

/// Предел со своими «−» и «+».
struct Limit {
    key: &'static str,
    n: u32,
    by: u32,
    min: u32,
    max: u32,
    say: fn(u32) -> String,
}

/// Звено цепочки.
enum Link {
    Does(&'static str),
    Limit(&'static str, Limit),
    /// Модель сильнее: звено, которое включают и выключают.
    Stronger(bool),
    /// Чего очередь не делает.
    Idle(&'static str),
    /// Здесь зовёт человека.
    Call(String),
}

/// Выключатель строки: ключ, включён ли и что записать нажатием.
type Toggle = (&'static str, bool, Value);

struct Case {
    glyph: Icon,
    title: String,
    chain: Vec<Link>,
    toggle: Option<Toggle>,
    keys: &'static [&'static str],
}

impl Auto {
    pub(super) fn value(&self, key: &str) -> Value {
        let layers = self.seen.as_ref().map_or(&[][..], |s| &s.layers);
        settings::find(key).map_or(Value::Unset, |entry| settings::resolve(entry, layers).0)
    }

    /// Подействует ли запись человека: файл проекта мог решить за него.
    pub(super) fn acts(&self, key: &str, value: &Value) -> bool {
        let (Some(seen), Ok(entry)) = (&self.seen, settings::find(key)) else { return false };
        let tried = settings::rewritten(&seen.layers, Origin::Person, entry, Some(value.clone()));
        settings::resolve(entry, &tried).0 == *value
    }

    pub(super) fn by_project(&self, key: &str) -> bool {
        let (Some(seen), Ok(entry)) = (&self.seen, settings::find(key)) else { return false };
        settings::resolve(entry, &seen.layers).1 == Origin::Project
    }

    fn cases(&self) -> Vec<Case> {
        let number = |key| self.value(key).int().unwrap_or_default();
        let limit = |key, by, min, max, say| Limit { key, n: number(key), by, min, max, say };
        let then = || Link::Call(words::THEN_CALLS.into());
        let at_once = || vec![Link::Call(words::CALLS_AT_ONCE.into())];
        // Ноль в этих пределах — «не чинить»: им и выключают строку.
        let counted = |text, key, usual: u32| {
            let on = number(key) > 0;
            let chain =
                if on { vec![Link::Limit(text, limit(key, 1, 1, 10, words::times)), then()] } else { at_once() };
            (chain, Some((key, on, Value::Int(if on { 0 } else { usual }))))
        };
        let case = |glyph, title: &str, chain, toggle, keys| Case { glyph, title: title.into(), chain, toggle, keys };

        let (mut check, check_toggle) = counted(words::FIXES, "queue.fixes", engine::MAX_FIXES);
        let fixes = number("queue.fixes") > 0;
        if fixes {
            check.insert(1, Link::Stronger(self.value("queue.stronger").on()));
        }
        let (moved, moved_toggle) = counted(words::REMERGES, "queue.remerges", engine::MAX_REMERGES);
        let (whole, whole_toggle) = counted(words::WHOLE, "queue.whole_fixes", engine::MAX_WHOLE_FIXES);
        let silence = limit("queue.silence", 10, 10, u32::MAX, words::minutes);
        let week = limit("queue.week_limit", 5, 1, 100, words::percent);
        let clash = if fixes { vec![Link::Does(words::MERGES), then()] } else { at_once() };
        let review = match self.value("review.enabled").on() {
            true => vec![Link::Limit(words::ROUNDS, limit("review.rounds", 1, 1, 3, words::rounds)), then()],
            false => vec![Link::Idle(words::NO_REVIEW)],
        };
        let split = self.value("queue.split").on();
        let big = vec![if split { Link::Does(words::SPLITS) } else { Link::Idle(words::WHOLE_TASK) }];
        let outage = vec![Link::Does(words::RIDES_OUT), Link::Call(words::retries_then_calls(engine::MAX_HALTS))];
        let base = self.seen.as_ref().map_or("", |s| &s.base);
        vec![
            case(Icon::Check, words::CHECK_FAILED, check, check_toggle, &["queue.fixes", "queue.stronger"]),
            case(
                Icon::Clock,
                words::AGENT_SILENT,
                vec![Link::Limit(words::SILENCE, silence), then()],
                None,
                &["queue.silence"],
            ),
            case(Icon::Week, words::FIVE_HOURS, vec![Link::Does(words::WAIT_RESET)], None, &[]),
            case(
                Icon::Halt,
                words::WEEK,
                vec![Link::Limit(words::WEEK_STOP, week), Link::Does(words::WEEK_WAIT)],
                None,
                &["queue.week_limit"],
            ),
            case(Icon::Merge, words::CLASH, clash, None, &[]),
            case(Icon::Develop, &words::moved(base), moved, moved_toggle, &["queue.remerges"]),
            case(Icon::Review, words::REVIEWED, review, None, &["review.enabled", "review.rounds"]),
            case(Icon::Final, words::RUN_FAILED, whole, whole_toggle, &["queue.whole_fixes"]),
            case(Icon::Split, words::TOO_BIG, big, Some(("queue.split", split, Value::Bool(!split))), &["queue.split"]),
            case(Icon::Wifi, words::OUTAGE, outage, None, &[]),
        ]
    }

    pub(super) fn fix(&self, c: Theme, cx: &mut Context<Self>) -> Div {
        let cases = self.cases();
        let of = cases.len();
        let said = div().max_w(px(640.)).pb(px(10.)).text_color(c.dim).child(words::FIX_SAID);
        let rows = cases.into_iter().enumerate().map(|(at, case)| self.case(c, at, (at == 0, at + 1 == of), case, cx));
        let rows: Vec<Div> = rows.collect();
        div().flex().flex_col().child(said).child(div().flex().flex_col().gap(px(3.)).children(rows))
    }

    fn case(&self, c: Theme, at: usize, ends: (bool, bool), case: Case, cx: &mut Context<Self>) -> Div {
        let badge = div().flex_none().size(px(26.)).rounded(px(7.)).bg(c.win).flex().items_center().justify_center();
        let theirs = case.keys.iter().any(|key| self.by_project(key));
        let note = div().text_size(px(size::SMALL)).line_height(px(15.)).text_color(c.dim);
        let title = div().flex_1().min_w_0().flex().flex_col().font_weight(FontWeight::MEDIUM);
        let title = title.child(case.title.clone()).children(theirs.then(|| {
            let note = note.child(words::BY_PROJECT);
            named(div().id(("auto-theirs", at)), Role::Label, words::BY_PROJECT).child(note)
        }));
        let name = piece(c, (true, false), ends).w(px(236.)).min_w(px(150.)).flex_shrink(1.);
        let name = name.gap(px(10.)).px(px(12.)).py(px(7.)).child(badge.child(icon(case.glyph, 15., c.ink)));
        let mut chain = piece(c, (false, false), ends).flex_1().min_w_0().flex_wrap().gap_y(px(4.));
        chain = chain.px(px(12.)).py(px(7.));
        for (i, link) in case.chain.into_iter().enumerate() {
            // Черта переносится вместе со звеном, к которому ведёт.
            let lead = (i > 0).then(|| match link {
                Link::Call(_) => dots(c).into_any_element(),
                _ => div().flex_none().w(px(18.)).h(px(2.)).bg(c.btn).into_any_element(),
            });
            let link = self.link(c, (at, i), &case.title, link, cx);
            chain = chain.child(div().flex().items_center().max_w_full().children(lead).child(link));
        }
        let mut end = piece(c, (false, true), ends).flex_none().w(px(44.)).justify_center();
        if let Some((key, on, next)) = case.toggle {
            let name = words::switch(&case.title);
            let mut switch = Switch::new(("auto-fix", at), &self.shared, name.clone(), on);
            let can = self.acts(key, &next);
            if can {
                let to = cx.entity();
                switch = switch.on_change(move |_, _, cx| {
                    to.update(cx, |this, cx| this.set(key, name.clone(), next.clone(), false, cx));
                });
            }
            end = end.child(div().when(!can, |d| d.opacity(0.4)).child(switch));
        }
        div().flex().gap(px(3.)).min_h(px(48.)).child(name.child(title)).child(chain).child(end)
    }

    fn link(&self, c: Theme, at: (usize, usize), title: &str, link: Link, cx: &mut Context<Self>) -> Div {
        let id = at.0 * 8 + at.1;
        let chip = || {
            let chip = div().flex().flex_wrap().items_center().gap(px(7.)).min_w_0().min_h(px(30.)).px(px(11.));
            chip.rounded(px(7.)).font_weight(FontWeight::MEDIUM)
        };
        let said = |back, ink, text: String| {
            let label = named(div().id(("auto-link", id)), Role::Label, text.clone()).min_w_0().child(text);
            chip().bg(back).text_color(ink).child(label)
        };
        match link {
            Link::Does(text) => said(c.btn, c.btnt, text.into()),
            Link::Call(text) => said(c.you, c.yout, text),
            Link::Idle(text) => said(c.tile, c.dim, text.into()).border_1().border_color(c.faint),
            Link::Limit(text, limit) => {
                let value = (limit.say)(limit.n);
                let label =
                    named(div().id(("auto-link", id)), Role::Label, format!("{text} {value}")).min_w_0().child(text);
                let stepper = div().flex().flex_none().items_center().gap(px(1.)).mr(px(-4.));
                let stepper = stepper.rounded(px(radius::BUTTON_SMALL)).bg(c.btnt.opacity(0.2));
                let down = (limit.n > limit.min).then(|| limit.n.saturating_sub(limit.by).max(limit.min));
                let up = (limit.n < limit.max).then(|| limit.n.saturating_add(limit.by).min(limit.max));
                let down = self.nudge(c, (id * 2, Icon::Less), words::fewer(title), &limit, down, cx);
                let up = self.nudge(c, (id * 2 + 1, Icon::Plus), words::more(title), &limit, up, cx);
                let value = div().px(px(2.)).whitespace_nowrap().child(value);
                chip().bg(c.btn).text_color(c.btnt).child(label).child(stepper.child(down).child(value).child(up))
            }
            Link::Stronger(on) => {
                let next = Value::Bool(!on);
                let can = self.acts("queue.stronger", &next);
                let (back, ink) = if on { (c.btn, c.btnt) } else { (c.tile, c.dim) };
                let name = words::STRONGER;
                let button = reach(div().id("auto-stronger"), Role::Button, name, c.blue.opacity(0.7))
                    .aria_toggled(if on { Toggled::True } else { Toggled::False })
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .min_h(px(30.))
                    .px(px(11.))
                    .rounded(px(7.))
                    .font_weight(FontWeight::MEDIUM)
                    .bg(back)
                    .text_color(ink)
                    .when(!on, |d| d.border_1().border_color(c.faint))
                    .when(!can, |d| d.opacity(0.4))
                    .child(icon(if on { Icon::Ok } else { Icon::Plus }, 13., ink))
                    .child(name)
                    .when(can, |d| {
                        d.on_click(cx.listener(move |this, _, _, cx| {
                            this.set("queue.stronger", name.into(), next.clone(), false, cx);
                        }))
                    });
                div().child(button)
            }
        }
    }

    /// «−» или «+»; `to` — что запишет, `None` — дальше некуда.
    fn nudge(
        &self,
        c: Theme,
        (id, glyph): (usize, Icon),
        name: String,
        limit: &Limit,
        to: Option<u32>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let key = limit.key;
        let to = to.map(Value::Int).filter(|value| self.acts(key, value));
        let title = name.clone();
        let button = reach(div().id(("auto-nudge", id)), Role::Button, name, c.blue.opacity(0.7));
        let button = button.flex().items_center().justify_center().w(px(20.)).h(px(22.));
        let button = button.rounded(px(radius::BUTTON_SMALL)).child(icon(glyph, 11., c.btnt));
        match to {
            None => button.opacity(0.4),
            Some(value) => {
                button.hover(move |d| d.bg(c.btnt.opacity(0.25))).on_click(cx.listener(move |this, _, _, cx| {
                    this.set(key, title.clone(), value.clone(), false, cx);
                }))
            }
        }
    }
}

/// Пунктир к тому, чем кончается цепочка.
fn dots(c: Theme) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |at, _, window, _| {
            let (x, y) = (f32::from(at.origin.x), f32::from(at.origin.y + at.size.height / 2.));
            let far = x + f32::from(at.size.width);
            draw::line(window, &[(x, y), (far, y)], 2., c.faint, Some([2., 4.]));
        },
    )
    .flex_none()
    .w(px(18.))
    .h(px(2.))
}
