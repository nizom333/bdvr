//! Раздел «Терминал»: темы с живым видом экрана, место карточки и свои клавиши.
use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, Hsla, Role, div, px, rgb};

use super::{Control, Group, Row, Section, Settings, Side, View, When};
use crate::parts::{Icon, named, reach};
use crate::theme::{Theme, radius, terminal};

const THEMES: &[(&str, &str)] = &[("terminal", "цвета терминала")];
const CARD: &[(&str, &str)] = &[("right", "справа"), ("bottom", "внизу")];
const OPEN: &[(&str, &str)] = &[("inside", "внутри экрана"), ("tab", "вкладкой"), ("here", "поверх")];
const ROUND: &[(&str, &str)] = &[("auto", "сами"), ("on", "всегда"), ("off", "никогда")];

const fn key(key: &'static str, title: &'static str) -> Row {
    let why = "Нажмите на клавишу и наберите новую. Русская раскладка считается той же клавишей; Esc — \
               оставить как было.";
    Row { key, title, hint: "", why, when: When::Now, glyph: Icon::Keys, control: Control::Key }
}

pub const SECTION: Section = Section {
    name: "Терминал",
    about: "Как выглядит bdvr в терминале и какие у него клавиши.",
    glyph: Icon::Term,
    side: Side::Around,
    groups: &[
        Group {
            title: "",
            view: View::Themes,
            rows: &[Row {
                key: "ui.theme",
                title: "Тема терминала",
                hint: "",
                why: "Темы рассчитаны на тёмный фон, сам фон терминала они не меняют.",
                when: When::Now,
                glyph: Icon::Show,
                control: Control::Select(THEMES),
            }],
        },
        Group {
            title: "",
            view: View::Rows,
            rows: &[
                Row {
                    key: "ui.card",
                    title: "Карточка задачи",
                    hint: "",
                    why: "Где на экране подробности выбранной задачи.",
                    when: When::Now,
                    glyph: Icon::Side,
                    control: Control::Segments(CARD),
                },
                Row {
                    key: "ui.list_width",
                    title: "Ширина списка",
                    hint: "Когда карточка справа",
                    why: "В процентах ширины экрана; «по месту» — сколько нужно названиям.",
                    when: When::Now,
                    glyph: Icon::Full,
                    control: Control::Step { by: 5, from: 40, unit: "%", unset: "по месту" },
                },
                Row {
                    key: "ui.open",
                    title: "Где открывать сессию",
                    hint: "Только для экрана в терминале",
                    why: "Вкладку умеют открывать tmux и Herdr; в других терминалах сессия откроется поверх.",
                    when: When::Now,
                    glyph: Icon::Win,
                    control: Control::Segments(OPEN),
                },
                Row {
                    key: "ui.round",
                    title: "Закруглённые метки",
                    hint: "Метки, клавиши внизу и выбранная строка",
                    why: "«Сами» — только в терминалах, что рисуют такие края без особого шрифта.",
                    when: When::Now,
                    glyph: Icon::Tag,
                    control: Control::Segments(ROUND),
                },
            ],
        },
        Group {
            title: "Клавиши",
            view: View::Keys,
            // По две в ряд, поэтому читаются парами: левая и правая.
            rows: &[
                key("keys.pause", "Пауза очереди"),
                key("keys.answer", "Ответить"),
                key("keys.open", "Открыть сессию"),
                key("keys.retry", "Вернуть в работу"),
                key("keys.check", "Проверить как есть"),
                key("keys.drop", "Убрать задачу"),
                key("keys.search", "Поиск"),
                key("keys.closed", "Закрытые задачи"),
                key("keys.ready", "Только готовые"),
                key("keys.groups", "Вид списка"),
                key("keys.group", "Записать в группу"),
                key("keys.start", "Начать очередь"),
                key("keys.defer", "Отложить или вернуть"),
                key("keys.copy", "Скопировать ID"),
                key("keys.filter", "Следующий фильтр"),
                key("keys.stronger", "Отдать модели сильнее"),
                key("keys.unmet", "Убрать критерий"),
                key("keys.copy_command", "Скопировать команду входа"),
                key("keys.found", "Записать находку"),
            ],
        },
    ],
};

fn name_of(theme: &str) -> &str {
    THEMES.iter().find(|t| t.0 == theme).map_or(theme, |t| t.1)
}

fn theme_called(name: &str) -> String {
    format!("Тема: {name}")
}

/// Цвета вида экрана: у `terminal` своих нет, там примерные.
fn colors(theme: &str) -> [Hsla; 8] {
    bdvr::theme::hexes(theme).unwrap_or(terminal::PLAIN).map(|hex| rgb(hex).into())
}

impl Settings {
    fn value_of(&self, key: &str) -> Option<String> {
        let row = SECTION.groups.iter().flat_map(|g| g.rows).find(|r| r.key == key)?;
        Some(bdvr::words::shown(&self.seen(row)?.value))
    }

    /// Темы образцами и вид экрана в выбранной.
    pub(super) fn themes(&self, row: &'static Row, c: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let Some(now) = self.seen(row) else { return div().into_any_element() };
        let chosen = bdvr::words::shown(&now.value);
        let locked = now.locked.is_some();
        let count = bdvr::theme::NAMES.len();
        let tiles = bdvr::theme::NAMES.iter().enumerate().map(|(i, &theme)| {
            let on = theme == chosen;
            let marks = colors(theme).into_iter().take(5);
            let marks = marks.map(|color| div().size(px(14.)).rounded(px(3.)).bg(color));
            let end = px(radius::GROUP + 1.);
            let inner = px(radius::END);
            let hover = c.hl2;
            reach(div().id(theme), Role::RadioButton, theme_called(name_of(theme)), c.blue.opacity(0.7))
                .aria_selected(on)
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(6.))
                .px(px(12.))
                .py(px(9.))
                .rounded(inner)
                .when(i == 0, |d| d.rounded_l(end))
                .when(i + 1 == count, |d| d.rounded_r(end))
                .bg(if on { c.btn } else { c.tile })
                .text_color(if on { c.btnt } else { c.ink })
                .when(!on && !locked, |d| d.hover(move |d| d.bg(hover)))
                .child(div().flex().gap(px(3.)).children(marks))
                .child(div().truncate().text_size(px(12.)).font_weight(FontWeight::MEDIUM).child(name_of(theme)))
                .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                .when(!locked, |d| d.on_click(cx.listener(move |this, _, _, cx| this.set_text(row, theme, cx))))
        });
        let picked = self.picked == Some(row.key);
        named(div().id(row.key), Role::ListItem, format!("{}, {}", row.title, name_of(&chosen)))
            .aria_selected(picked)
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(3.))
            .px(px(10.))
            .pb(px(20.))
            .map(|d| self.watched(row.key, d, cx))
            .child(div().flex().gap(px(3.)).children(tiles))
            .child(self.preview(&chosen))
            .children(self.under(row, c, cx))
            .on_click(cx.listener(move |this, _, _, cx| this.pick(row.key, cx)))
            .into_any_element()
    }

    /// Уменьшенный экран `bdvr`: цвета темы, место карточки и ваши клавиши.
    fn preview(&self, theme: &str) -> impl IntoElement + use<> {
        let [warn, work, ok, _bad, head, line, back, chosen] = colors(theme);
        let (screen, ink): (Hsla, Hsla) = (rgb(terminal::BACK).into(), rgb(terminal::INK).into());
        let said = |words: &str, color: Hsla| div().flex_none().text_color(color).child(words.to_owned());
        let row = |mark: &str, color: Hsla, words: &str| {
            let text = div().min_w_0().truncate().child(words.to_owned());
            div().flex().h(px(19.)).gap(px(7.)).child(said(mark, color)).child(text)
        };
        let status = div()
            .flex()
            .gap(px(14.))
            .pb(px(8.))
            .child(said("shop", ink))
            .child(said("▶ очередь идёт", ok))
            .child(said("нужно от вас 1", ink))
            .child(said("в работе 2", ink));
        let waits = row("▌?", warn, "3  Возврат денег покупателю").bg(back).text_color(chosen);
        let list = div()
            .flex()
            .flex_col()
            .min_w_0()
            .child(div().text_color(head).child("Нужно от вас"))
            .child(waits)
            .child(div().text_color(head).child("В работе"))
            .child(row("●", work, "4  Письмо с чеком"))
            .child(row("●", work, "5  История платежей"));
        let card = div()
            .flex()
            .flex_col()
            .min_w_0()
            .child(div().truncate().font_weight(FontWeight::MEDIUM).child("Возврат денег покупателю"))
            .child(div().text_color(warn).child("Ждёт ответа"))
            .child("Возвращать деньги сразу")
            .child("или после проверки?");
        let body = match self.value_of("ui.card").as_deref() {
            Some("bottom") => {
                div().flex().flex_col().gap(px(8.)).child(list).child(card.pt(px(6.)).border_t_1().border_color(line))
            }
            _ => div()
                .flex()
                .gap(px(13.))
                .child(list.flex_1())
                .child(card.w(px(245.)).flex_shrink(1.).pl(px(13.)).border_l_1().border_color(line)),
        };
        let keys =
            [("keys.answer", "ответить"), ("keys.open", "сессия"), ("keys.pause", "пауза"), ("keys.search", "поиск")];
        let keys = keys.map(|(key, words)| {
            let key = self.value_of(key).unwrap_or_default();
            div().flex().gap(px(7.)).child(said(&key, warn)).child(said(words, ink))
        });
        named(div().id("preview"), Role::Image, format!("Вид экрана: {}", name_of(theme)))
            .flex()
            .flex_col()
            .overflow_hidden()
            .px(px(16.))
            .py(px(13.))
            .rounded(px(radius::END))
            .rounded_b(px(radius::GROUP + 1.))
            .bg(screen)
            .text_color(ink)
            .font_family("Menlo")
            .text_size(px(12.))
            .line_height(px(19.))
            .child(status)
            .child(body)
            .child(div().flex().flex_wrap().gap(px(24.)).pt(px(8.)).children(keys))
    }
}
