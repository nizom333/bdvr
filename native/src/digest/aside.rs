//! Правая колонка: с первого раза, токены, неделя подписки, на что ушли токены и две кнопки.
use bdvr::decided::{Back, What};
use bdvr_desk::digest::Night;
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Role, div, px, relative};

use super::{Summary, words};
use crate::parts::{Button, Icon, named};
use crate::theme::{Theme, size};

const EPIC: &str = "epic";

/// Строка «что — сколько».
fn fact(at: &'static str, name: &'static str, value: String) -> gpui::Stateful<Div> {
    named(div().id(at), Role::ListItem, format!("{name}: {value}"))
        .flex()
        .justify_between()
        .gap(px(8.))
        .min_h(px(28.))
        .items_center()
        .child(name)
        .child(div().font_weight(FontWeight::SEMIBOLD).child(value))
}

impl Summary {
    pub(super) fn aside(&self, c: Theme, seen: &Night, cx: &mut Context<Self>) -> Div {
        let digest = &seen.digest;
        let mut all = div().flex().flex_col().rounded(px(13.)).bg(c.side).px(px(16.)).pt(px(12.)).pb(px(16.));
        if let Some(tries) = digest.first_try {
            all = all.child(fact("digest-first", words::FIRST_TRY, words::first_try(tries.first, tries.of)));
        }
        all = all.child(fact("digest-tokens", words::TOKENS, words::spent(digest.spent.tokens)));
        if let Some(week) = digest.week.filter(|_| !self.week) {
            let share = |percent: u32| relative(percent.min(100) as f32 / 100.);
            let bar = |percent, color| {
                div().absolute().top_0().bottom_0().left_0().w(share(percent)).rounded_full().bg(color)
            };
            let gauge = div().relative().w_full().h(px(7.)).rounded_full().bg(c.tile2);
            all = all
                .child(fact("digest-week", words::SUBSCRIPTION, words::week_used(week.from, week.to)))
                .child(gauge.child(bar(week.to, c.blue.opacity(0.35))).child(bar(week.from, c.blue)));
        }
        if digest.spent.micros > 0 {
            let price = words::price(digest.spent.micros);
            let line = named(div().id("digest-price"), Role::Label, price.clone());
            all = all.child(line.pt(px(6.)).text_size(px(size::SMALL)).text_color(c.dim).child(price));
        }
        let most = digest.purposes.iter().map(|p| p.permille).max().unwrap_or(0).max(1);
        if !digest.purposes.is_empty() {
            let mut shares = digest.purposes.clone();
            shares.sort_by_key(|p| std::cmp::Reverse(p.permille));
            let rows = shares.into_iter().enumerate().map(|(i, p)| {
                let name = words::purpose(p.purpose);
                let percent = format!("{}%", (p.permille + 5) / 10);
                let bar = div().h(px(8.)).rounded(px(2.)).bg(c.blue).w(relative(p.permille as f32 / most as f32));
                named(div().id(("digest-purpose", i)), Role::ListItem, format!("{name}: {percent}"))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .min_h(px(22.))
                    .child(div().w(px(104.)).flex_none().child(name))
                    .child(div().flex_1().min_w_0().child(bar))
                    .child(div().w(px(34.)).flex_none().flex().justify_end().text_color(c.dim).child(percent))
            });
            let head = div().pt(px(12.)).pb(px(4.)).font_weight(FontWeight::SEMIBOLD).child(words::PURPOSES);
            all = all.child(head).children(rows.collect::<Vec<_>>());
        }
        let save = Button::new("digest-save", &self.shared, words::SAVE).icon(Icon::Save).large().back(c.tile2);
        let save = save.on_click(cx.listener(|this, _, _, cx| this.save(cx)));
        let mut buttons = div().flex().flex_col().gap(px(6.)).pt(px(14.)).child(save);
        if self.saved {
            let said = named(div().id("digest-saved"), Role::Status, words::SAVED);
            buttons = buttons.child(said.text_color(c.dim).child(words::SAVED));
        }
        // Убрать целиком можно последний влитый за этот срок эпик.
        if let Some(epic) = digest.landed.last() {
            let (label, ask) = words::remove_epic(&epic.title, &epic.base);
            let back = Back {
                what: What::Revert,
                issue: epic.name.clone(),
                base: Some(epic.base.clone()),
                command: String::new(),
            };
            let remove = Button::new("digest-remove", &self.shared, label)
                .icon(Icon::Undo)
                .large()
                .back(c.tile2)
                .busy(self.doing.going.as_deref() == Some(EPIC))
                .disabled(self.doing.going.is_some());
            buttons = buttons.child(remove.on_click(cx.listener(move |this, _, _, cx| {
                this.doing.confirm = Some((EPIC.into(), ask.clone(), vec![back.clone()]));
                cx.notify();
            })));
        }
        all.child(buttons.children(self.confirm(c, EPIC, cx)))
    }
}
