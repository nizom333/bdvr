//! Раздел «Аккаунты»: лимиты каждого, выбор аккаунта очереди и список папок.
use bdvr::settings::Value;
use bdvr_desk::usage::Account;
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Role, Stateful, div, px};
use jiff::Timestamp;

use super::seen::Seen;
use super::usage::{Age, Read, ago, bar, moment, read, short};
use super::{Control, Group, Row, Section, Settings, Side, View, When, words};
use crate::parts::{Button, Icon, Segmented, icon, named, reach};
use crate::theme::{Theme, radius, size};

pub const SECTION: Section = Section {
    name: "Аккаунты",
    about: "У каждого аккаунта Claude Code свой недельный лимит. Сама очередь между ними не переключается.",
    glyph: Icon::User,
    side: Side::Around,
    groups: &[Group {
        title: "",
        view: View::Accounts,
        rows: &[Row {
            key: "queue.account",
            title: "Аккаунт очереди",
            hint: "На нём пойдут сессии очереди",
            why: "Идущая очередь помнит свой аккаунт. Чтобы перейти на другой, остановите её и начните снова.",
            when: When::Run,
            glyph: Icon::User,
            control: Control::Account,
        }],
    }],
};

const ADD: &str = "Добавить аккаунт";
const WEEK: &str = "Неделя";
const FIVE: &str = "5 часов";
const UNREAD: &str = "Лимиты не прочитались";
const NOT_YET: &str = "Лимиты ещё не сняты";
const RESET_PASSED: &str = "после сброса не снимали";

fn no_folder(dir: &str) -> String {
    format!("Папки нет. Войдите в аккаунт: CLAUDE_CONFIG_DIR={dir} claude")
}

fn said(id: String, words: String) -> Stateful<Div> {
    named(div().id(gpui::SharedString::from(id)), Role::Label, words.clone()).child(words)
}

/// Одно окно лимита: название, доля, полоса и подпись под ней.
#[allow(clippy::too_many_arguments)]
fn column(
    name: &str,
    label: &str,
    used: Option<f64>,
    age: Age,
    mark: Option<u32>,
    under: String,
    c: &Theme,
) -> Stateful<Div> {
    let percent = used.map_or_else(|| "—".to_owned(), |used| format!("{used:.0}%"));
    let head = div()
        .flex()
        .justify_between()
        .text_size(px(12.))
        .child(div().text_color(c.dim).child(label.to_owned()))
        .child(div().font_weight(FontWeight::MEDIUM).child(percent.clone()));
    let part = used.map(|used| used as f32 / 100.);
    let under = said(format!("{name} {label} {under}"), under);
    // Читающему с экрана доля называется вместе с аккаунтом и окном.
    let spoken = format!("{name}, {label}: {percent}");
    named(div().id(gpui::SharedString::from(spoken.clone())), Role::Group, spoken)
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap(px(5.))
        .child(head)
        .child(bar(part, age, mark, c))
        .child(div().text_size(px(size::SMALL)).text_color(c.dim).child(under))
}

fn limits(name: &str, shown: &Read, stop: u32, now: Timestamp, c: &Theme) -> Div {
    let week = shown.week.map_or_else(|| RESET_PASSED.to_owned(), |w| format!("сброс: {}", moment(w.resets, false)));
    let taken = match shown.age {
        Age::Fresh => format!("снято {}", ago(shown.at, now)),
        Age::Old => format!("прежние, сняты {}", ago(shown.at, now)),
    };
    let both = div()
        .flex()
        .gap(px(14.))
        .child(column(name, WEEK, shown.week.map(|w| w.used), shown.age, Some(stop), week, c))
        .child(column(name, FIVE, shown.five.map(|w| w.used), shown.age, None, taken, c));
    let old = (shown.age == Age::Old)
        .then(|| div().text_size(px(12.)).text_color(c.youtx).child(said(format!("{name} old"), UNREAD.into())));
    div().flex().flex_col().gap(px(4.)).children(old).child(both)
}

impl Settings {
    /// Тот же выбор строкой — в найденном.
    pub(super) fn account_choice(&self, row: &'static Row, cx: &mut Context<Self>) -> Segmented {
        let layers = self.files.as_ref().map(|f| f.layers.as_slice()).unwrap_or_default();
        let names: Vec<String> =
            bdvr::settings::accounts(layers, &self.place.home).into_iter().map(|a| a.name).collect();
        let now = self.queue_account();
        let chosen = names.iter().position(|n| *n == now).unwrap_or(usize::MAX);
        let mut parts = Segmented::new(row.key, &self.shared, chosen).roomy();
        for name in &names {
            parts = parts.choice(name.clone(), None).called(format!("{}: {name}", row.title));
        }
        let this = cx.entity();
        parts.on_pick(move |i, _, cx| this.update(cx, |this, cx| this.choose(row, &names[i], cx)))
    }

    fn choose(&mut self, row: &'static Row, name: &str, cx: &mut Context<Self>) {
        // Уже действующее не переписывается: незаданное так и остаётся незаданным.
        if self.queue_account() != name {
            self.set_text(row, name, cx);
        }
    }

    pub(super) fn accounts(&mut self, row: &'static Row, c: &Theme, cx: &mut Context<Self>) -> Div {
        let list = div().relative().flex().flex_col().flex_none().px(px(10.)).gap(px(3.));
        let list = self.watched(row.key, list, cx);
        let (Some(now), Some(usage)) = (self.seen(row), self.money.usage.as_ref()) else { return list };
        let chosen = self.queue_account();
        let stop = self.stop();
        let cards: Vec<_> =
            usage.accounts.iter().map(|a| self.account(row, a, a.name == chosen, stop, &now, c, cx)).collect();
        let add = now.locked.is_none().then(|| {
            let add = Button::new("add-account", &self.shared, ADD).icon(Icon::Plus);
            div().flex().pt(px(9.)).child(add.on_click(cx.listener(|this, _, _, cx| this.choose_account(cx))))
        });
        let refused = self.money.said.clone().map(|why| {
            let why = named(div().id("accounts-said"), Role::Alert, why.clone()).child(why);
            div().pt(px(6.)).text_size(px(12.)).text_color(c.youtx).child(why)
        });
        let under = self.under(row, c, cx);
        list.children(cards).children(add).children(refused).children(under.map(|u| u.pl_0().pt(px(6.))))
    }

    /// Черта остановки, что действует сейчас.
    fn stop(&self) -> u32 {
        let entry = bdvr::settings::find("queue.week_limit").ok();
        let value = entry.zip(self.files.as_ref()).map(|(e, f)| bdvr::settings::resolve(e, &f.layers).0);
        value.as_ref().and_then(Value::int).unwrap_or(bdvr::settings::WEEK_LIMIT)
    }

    #[allow(clippy::too_many_arguments)]
    fn account(
        &self,
        row: &'static Row,
        account: &Account,
        chosen: bool,
        stop: u32,
        now: &Seen,
        c: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let at = Timestamp::now();
        let name = account.name.clone();
        let dir = short(&account.dir, &self.place.home);
        let locked = now.locked.is_some();
        let dot = div()
            .flex()
            .flex_none()
            .size(px(16.))
            .items_center()
            .justify_center()
            .rounded_full()
            .border_1()
            .border_color(c.ink.opacity(0.4))
            .bg(c.win)
            .when(chosen, |d| d.bg(c.btn).border_color(c.btn).child(div().size(px(6.)).rounded_full().bg(c.btnt)));
        let pick = name.clone();
        let label = format!("{}: {name}", row.title);
        let radio = reach(div().id(gpui::SharedString::from(label.clone())), Role::RadioButton, label, c.blue)
            .aria_selected(chosen)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(16.))
            .w(px(195.))
            .min_w(px(130.))
            .flex_shrink(1.)
            .rounded(px(radius::BADGE))
            .child(dot)
            .child(
                div().min_w_0().child(div().font_weight(FontWeight::SEMIBOLD).truncate().child(name.clone())).child(
                    div().font_family("Menlo").text_size(px(12.)).text_color(c.dim).truncate().child(dir.clone()),
                ),
            )
            .when(!locked, |d| d.on_click(cx.listener(move |this, _, _, cx| this.choose(row, &pick, cx))));
        let body = match read(account, at) {
            _ if !account.exists && !account.main => {
                let words = no_folder(&dir);
                div().text_size(px(12.)).text_color(c.dim).child(said(format!("{name} folder"), words))
            }
            Some(shown) => limits(&name, &shown, stop, at, c),
            None => {
                let words = if account.failed { UNREAD } else { NOT_YET };
                div().text_size(px(12.)).text_color(c.youtx).child(said(format!("{name} none"), words.into()))
            }
        };
        let remove = (!account.main && !locked).then(|| {
            let gone = name.clone();
            let label = words::remove_account(&name);
            let hover = c.hl2;
            reach(div().id(gpui::SharedString::from(label.clone())), Role::Button, label, c.blue.opacity(0.7))
                .flex()
                .size(px(24.))
                .items_center()
                .justify_center()
                .rounded(px(radius::BUTTON_SMALL))
                .hover(move |d| d.bg(hover))
                .child(icon(Icon::X, 14., c.ink))
                .on_click(cx.listener(move |this, _, _, cx| this.remove_account(gone.clone(), cx)))
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .min_h(px(75.))
            .px(px(13.))
            .py(px(10.))
            .rounded(px(radius::CARD))
            .bg(c.tile)
            .child(radio)
            .child(div().flex_1().min_w_0().child(body))
            .child(div().flex().flex_none().w(px(24.)).children(remove))
    }
}
