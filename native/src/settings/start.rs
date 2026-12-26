//! Размер начала сессии из последнего замера: число, полоса по частям и «Замерить снова».
use bdvr::words::clock;
use bdvr_desk::settings::{self as files, Part};
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Role, div, px, relative};

use super::Settings;
use crate::parts::{Button, named};
use crate::theme::{Theme, radius, size};

/// Шаг шкалы полосы: весь замер занимает не всю её ширину, как на образце.
const SCALE: u64 = 4_000;

pub const UNKNOWN: &str = "Замера ещё нет: сколько токенов в начале сессии, неизвестно.";
const TOKENS: &str = "токенов на старте";
const ABOUT: &str = "Столько прочтёт каждый запрос сессии, прежде чем дойдёт до задачи.";
const MEASURING: &str = "Идёт замер…";

fn part(part: Part) -> &'static str {
    match part {
        Part::Base => "Claude Code и Bash",
        Part::Files => "Read, Edit, Write",
        Part::Memory => "CLAUDE.md",
        Part::Rule => "Правило очереди",
    }
}

/// «12 530».
fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('\u{a0}');
        }
        out.push(digit);
    }
    out
}

/// Цена называется до нажатия: по прошлому замеру, а без него — сколько самое большее.
fn button(last: Option<f64>, runs: usize) -> String {
    match last {
        Some(dollars) => {
            let price = format!("{:.2}", dollars.max(0.01)).replace('.', ",");
            format!("Замерить снова, около ${price}")
        }
        // Каждой сессии замера потолок в доллар (`Claude::start_size`).
        None => format!("Замерить, не дороже ${runs}"),
    }
}

/// «Замер сегодня в 12:40, модель sonnet».
fn taken(at: &str, model: &str) -> String {
    let at = if at.contains(' ') { at.to_owned() } else { format!("сегодня в {at}") };
    format!("Замер {at}, модель {model}")
}

impl Settings {
    pub(super) fn start(&self, c: &Theme, cx: &mut Context<Self>) -> Div {
        let measured = &self.facts.measured;
        let now = measured.now.as_ref();
        let total = now.map(|n| n.total).or(measured.default);
        let head = match total {
            Some(total) => {
                let said = format!("{} {TOKENS}", grouped(total));
                let number = div().text_size(px(24.)).line_height(px(27.)).font_weight(FontWeight::SEMIBOLD);
                let line = div().flex().items_end().gap(px(5.)).child(number.child(grouped(total)));
                let line = line.child(div().pb(px(2.)).font_weight(FontWeight::SEMIBOLD).child(TOKENS));
                let line = named(div().id("start-size"), Role::Label, said).child(line);
                div().child(line).child(div().pt(px(4.)).text_color(c.dim).child(ABOUT))
            }
            None => div().child(named(div().id("start-size"), Role::Label, UNKNOWN).child(UNKNOWN)),
        };
        let busy = files::measuring();
        let runs = self.files.as_ref().map_or(0, |f| files::runs(&f.layers));
        let words = if busy { MEASURING.to_owned() } else { button(now.map(|n| n.dollars), runs) };
        let again = Button::new("measure", &self.shared, words)
            .small()
            .back(c.tile2)
            .disabled(busy || self.files.is_none())
            .on_click(cx.listener(|this, _, _, cx| this.measure(cx)));
        let why = self.measure_said.clone().map(|why| {
            let shown = div().text_size(px(12.)).text_color(c.youtx).child(why.clone());
            named(div().id("measure-said"), Role::Alert, why).pt(px(6.)).child(shown)
        });
        let mut block = div()
            .flex()
            .flex_col()
            .flex_none()
            .px(px(10.))
            .pt(px(2.))
            .pb(px(18.))
            .child(head)
            .child(div().flex().pt(px(8.)).child(again))
            .children(why);
        if let Some(now) = now {
            block = block.child(self.bar(now.total, &now.parts, c));
            let at = taken(&clock(now.at), &now.model);
            block = block.child(div().pt(px(6.)).text_size(px(size::SMALL)).text_color(c.dim).child(at));
        }
        block
    }

    fn bar(&self, total: u64, parts: &[(Part, u64)], c: &Theme) -> Div {
        let shade = |i: usize| c.blue.opacity([1., 0.75, 0.55, 0.4][i % 4]);
        let scale = total.max(1).div_ceil(SCALE) * SCALE;
        let filled = parts.iter().enumerate().map(|(i, (_, size))| {
            div().h_full().w(relative(*size as f32 / scale as f32)).rounded(px(radius::END)).bg(shade(i))
        });
        let bar = div().flex().gap(px(3.)).h(px(34.)).rounded(px(radius::BUTTON)).overflow_hidden().bg(c.tile);
        let legend = parts.iter().enumerate().map(|(i, (which, tokens))| {
            let said = format!("{} {}", part(*which), grouped(*tokens));
            let swatch = div().size(px(8.)).rounded(px(2.5)).bg(shade(i));
            named(div().id(("part", i)), Role::Label, said)
                .flex()
                .items_center()
                .gap(px(7.))
                .text_size(px(12.))
                .child(swatch)
                .child(part(*which))
                .child(div().text_color(c.dim).child(grouped(*tokens)))
        });
        let legend = div().flex().flex_wrap().gap_x(px(22.)).gap_y(px(4.)).pt(px(12.)).children(legend);
        div().pt(px(14.)).child(bar.children(filled)).child(legend)
    }

    /// Без нажатия сюда не попадают: замер платный.
    fn measure(&mut self, cx: &mut Context<Self>) {
        let place = self.place.clone();
        self.measure_said = None;
        let done = cx.background_spawn({
            let place = place.clone();
            async move { files::measure(&place.home, &place.project) }
        });
        // Отсоединена: закрытое окно не должно бросать оплаченное.
        cx.spawn(async move |this, cx| {
            let done = done.await;
            let _ = this.update(cx, |this, cx| {
                // Пока замеряли, проект могли сменить: ответ не о нём, а кнопка снова свободна.
                if this.place == place {
                    this.measure_said = done.err();
                    this.reread_facts(cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_price_is_said_before_the_press_and_the_size_is_easy_to_read() {
        assert_eq!(button(Some(0.0312), 4), "Замерить снова, около $0,03");
        assert_eq!(button(None, 5), "Замерить, не дороже $5");
        assert_eq!(grouped(12_530), "12\u{a0}530");
        assert_eq!(grouped(999), "999");
        assert_eq!(taken("12:40", "sonnet"), "Замер сегодня в 12:40, модель sonnet");
        assert_eq!(taken("26.12 12:40", "opus"), "Замер 26.12 12:40, модель opus");
    }
}
