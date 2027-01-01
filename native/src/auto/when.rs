//! Вкладка «Когда звать»: уровень, таблица видов с остановками на пути и эпик целиком.
use bdvr::kinds::{Answer, Kind, Own, Rule, Rules, Sign};
use gpui::prelude::*;
use gpui::{ClickEvent, Context, Div, FontWeight, Role, Stateful, Window, canvas, div, px};

use super::{Auto, words};
use crate::parts::draw;
use crate::parts::{Icon, Item, Place, Segmented, icon, menu, reach, tip};
use crate::theme::{Theme, radius, size};

const STEPS: [Icon; 4] = [Icon::Code, Icon::Check, Icon::Accept, Icon::Merge];
/// Уже этого таблица сужает клетки и ответ.
const NARROW: f32 = 700.;

/// Ширины колонок: клетка пути и ответ; название берёт остальное.
#[derive(Clone, Copy)]
pub(super) struct Cols {
    pub(super) cell: f32,
    pub(super) answer: f32,
}

impl Cols {
    pub(super) fn path(self) -> f32 {
        self.cell * 4. + 9.
    }
}

/// Строка таблицы: вид из ядра или свой.
#[derive(Clone)]
enum Row {
    Kind(Kind),
    Own(Own),
}

impl Row {
    fn name(&self) -> String {
        match self {
            Self::Kind(kind) => words::kind(*kind).0.to_owned(),
            Self::Own(own) => own.name.clone(),
        }
    }

    fn rule(&self, rules: &Rules) -> Rule {
        match self {
            Self::Kind(kind) => rules.get(*kind).unwrap_or_default(),
            Self::Own(own) => own.rule,
        }
    }

    /// Меняет правило строки в выборе человека; свой вид из файла проекта заводится и у человека.
    fn edit(&self, chosen: &mut Rules, edit: impl FnOnce(&mut Rule)) {
        match self {
            Self::Kind(kind) => {
                let mut rule = chosen.get(*kind).unwrap_or_default();
                edit(&mut rule);
                chosen.set(*kind, rule);
            }
            Self::Own(own) => {
                let same = |o: &Own| o.name == own.name && o.sign == own.sign;
                match chosen.own.iter_mut().find(|o| same(o)) {
                    Some(mine) => edit(&mut mine.rule),
                    None => {
                        let mut rule = Rule::default();
                        edit(&mut rule);
                        chosen.own.push(Own { rule, ..own.clone() });
                    }
                }
            }
        }
    }
}

fn flag(rule: &mut Rule, step: usize) -> &mut bool {
    match step {
        0 => &mut rule.code,
        1 => &mut rule.check,
        2 => &mut rule.accept,
        _ => &mut rule.merge,
    }
}

fn glyph(row: &Row) -> Icon {
    match row {
        Row::Kind(Kind::Simple) => Icon::Simple,
        Row::Kind(Kind::Medium) => Icon::Medium,
        Row::Kind(Kind::Hard) => Icon::Hard,
        Row::Kind(Kind::Bug) => Icon::Bug,
        Row::Kind(Kind::Money) => Icon::Money,
        Row::Kind(Kind::Database) => Icon::Db,
        Row::Kind(Kind::Checks) => Icon::Tests,
        Row::Own(own) => match own.sign {
            Sign::Label(_) => Icon::Rule,
            Sign::Path(_) => Icon::Path,
        },
    }
}

/// Часть строки таблицы: крайние углы всей таблицы крупные, внутренние — мелкие.
pub(super) fn piece(c: Theme, (left, right): (bool, bool), (top, bottom): (bool, bool)) -> Div {
    let corner = |outer: bool| px(if outer { radius::BLOCK } else { radius::JOINT });
    div()
        .flex()
        .items_center()
        .bg(c.tile)
        .rounded_tl(corner(left && top))
        .rounded_tr(corner(right && top))
        .rounded_bl(corner(left && bottom))
        .rounded_br(corner(right && bottom))
}

/// Точки пути поперёк клетки и узел посередине.
pub(super) fn road(c: Theme) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |at, _, window, _| {
            let (x, y) = (f32::from(at.origin.x), f32::from(at.origin.y + at.size.height / 2.));
            let far = x + f32::from(at.size.width);
            draw::line(window, &[(x, y), (far, y)], 2., c.faint.opacity(0.75), Some([2., 4.]));
        },
    )
    .absolute()
    .size_full()
}

fn node(c: Theme) -> Div {
    div().size(px(9.)).rounded_full().bg(c.tile).border_2().border_color(c.faint)
}

/// Оранжевая черта: тут очередь ждёт человека.
fn stop(c: Theme, on: bool, high: f32) -> Div {
    let at = div().absolute().left(px(-3.)).top_0().bottom_0().flex().items_center();
    at.child(div().w(px(4.)).h(px(high)).rounded(px(2.)).when(on, |m| m.bg(c.you)))
}

impl Auto {
    pub(super) fn when(&self, c: Theme, width: f32, cx: &mut Context<Self>) -> Div {
        let Some(seen) = &self.seen else { return div() };
        let narrow = width < NARROW;
        let cols = Cols { cell: if narrow { 62. } else { 88. }, answer: if narrow { 132. } else { 200. } };
        let rows: Vec<Row> =
            (Kind::ALL.into_iter().map(Row::Kind)).chain(seen.rules.own.iter().cloned().map(Row::Own)).collect();
        let of = rows.len();
        let rows: Vec<Div> = rows.into_iter().enumerate().map(|(i, row)| self.row(c, i, of, row, cols, cx)).collect();
        div()
            .flex()
            .flex_col()
            .child(self.level(c, cx))
            .child(head(c, cols))
            .child(div().flex().flex_col().gap(px(3.)).children(rows))
            .child(self.epic(c, cols, cx))
            .child(self.below(c, cx))
    }

    fn level(&self, c: Theme, cx: &mut Context<Self>) -> Div {
        let chosen = self.seen.as_ref().map_or(1, |s| match (s.accept, s.always) {
            (_, true) => 2,
            (true, _) => 0,
            _ => 1,
        });
        let to = cx.entity();
        let pick = words::LEVELS
            .into_iter()
            .fold(Segmented::new("auto-level", &self.shared, chosen).called(words::CALL), |pick, (name, bars)| {
                pick.choice(name, None).bars(bars)
            });
        let pick = pick.on_pick(move |i, _, cx| to.update(cx, |this, cx| this.call(i, cx)));
        let name = div().font_weight(FontWeight::SEMIBOLD).text_size(px(15.)).text_color(c.ink).child(words::CALL);
        div().flex().flex_wrap().items_center().gap(px(16.)).pb(px(14.)).child(name).child(pick)
    }

    fn row(&self, c: Theme, at: usize, of: usize, row: Row, cols: Cols, cx: &mut Context<Self>) -> Div {
        let Some(seen) = &self.seen else { return div() };
        let (name, rule) = (row.name(), row.rule(&seen.rules));
        let badge = div().flex_none().size(px(26.)).rounded(px(7.)).bg(c.win).flex().items_center().justify_center();
        let sub = match &row {
            Row::Kind(kind) => words::kind(*kind).1.to_owned(),
            Row::Own(own) => match &own.sign {
                Sign::Label(label) => words::own_sub(true, label),
                Sign::Path(path) => words::own_sub(false, path),
            },
        };
        let title = div().text_size(px(size::FONT)).font_weight(FontWeight::MEDIUM).child(name.clone());
        let sub = div().text_size(px(size::SMALL)).line_height(px(15.)).text_color(c.dim).child(sub);
        let text = div().flex_1().min_w_0().flex().flex_col().child(title).child(sub);
        let kind = div().flex_1().min_w_0().flex().items_center().gap(px(10.)).py(px(6.));
        let kind = kind.child(badge.child(icon(glyph(&row), 16., c.ink))).child(text);
        let kind = match &row {
            Row::Kind(_) => kind.into_any_element(),
            Row::Own(own) => {
                let own = own.clone();
                reach(div().id(("auto-own", at)), Role::Button, words::edit(&own.name), c.blue.opacity(0.7))
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .rounded(px(radius::BUTTON_SMALL))
                    .hover(move |d| d.bg(c.hl))
                    .on_click(cx.listener(move |this, _, window, cx| this.open_form(Some(own.clone()), window, cx)))
                    .child(kind)
                    .into_any_element()
            }
        };
        let cells = (0..4).map(|step| {
            let on = *flag(&mut { rule }, step);
            let said = words::cell(on, step, &name);
            let (row, title) = (row.clone(), words::undo_stop(&name, !on, step));
            let cell = reach(div().id(("auto-cell", at * 4 + step)), Role::Button, said.clone(), c.blue.opacity(0.7))
                .relative()
                .w(px(cols.cell))
                .flex()
                .items_center()
                .justify_center()
                .bg(c.tile)
                .rounded(px(radius::JOINT))
                .hover(move |d| d.bg(c.tile2))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let row = row.clone();
                    let set = |chosen: &mut Rules| row.edit(chosen, |rule| *flag(rule, step) = !on);
                    this.change(title.clone(), set, cx);
                }))
                .child(road(c))
                .child(node(c))
                .child(stop(c, on, 32.));
            tip::hint(cell, &self.shared.tip, vec![said.into()])
        });
        let cells = div().flex().flex_none().gap(px(3.)).children(cells);
        let ends = (at == 0, at + 1 == of);
        let kind = piece(c, (true, false), ends).flex_1().min_w_0().px(px(12.)).child(kind);
        let answer = piece(c, (false, true), ends).flex_none().w(px(cols.answer)).px(px(6.));
        let answer = answer.child(self.answer(c, at, row, rule.answer, cx).flex_1());
        div().flex().gap(px(3.)).min_h(px(50.)).child(kind).child(cells).child(answer)
    }

    fn answer(&self, c: Theme, at: usize, row: Row, now: Option<Answer>, cx: &mut Context<Self>) -> Stateful<Div> {
        let (name, said) = (row.name(), words::answer(now));
        let shown = now.unwrap_or(Answer::Wait);
        let open = cx.listener(move |this: &mut Self, e: &ClickEvent, window, cx| {
            let mut all = vec![Answer::Wait, Answer::After(30), Answer::After(0)];
            if !all.contains(&shown) {
                all.insert(1, shown);
            }
            let items = all.iter().map(|a| Item::new(words::answer(Some(*a))).chosen(*a == shown)).collect();
            let (to, row, name) = (cx.entity(), row.clone(), row.name());
            let take = move |i: usize, _: &mut Window, cx: &mut gpui::App| {
                let Some(answer) = all.get(i).copied().filter(|a| *a != shown) else { return };
                let title = words::undo_answer(&name, &words::answer(Some(answer)));
                let set = |chosen: &mut Rules| row.edit(chosen, |rule| rule.answer = Some(answer));
                to.update(cx, |this, cx| this.change(title, set, cx));
            };
            menu(&this.shared, Place::At(e.position()), items, take, window, cx);
        });
        let label = words::answer_name(&name, &said);
        reach(div().id(("auto-answer", at)), Role::ComboBox, label, c.blue.opacity(0.7))
            .flex()
            .min_w_0()
            .items_center()
            .justify_between()
            .gap(px(6.))
            .min_h(px(24.))
            .px(px(9.))
            .rounded(px(7.))
            .text_size(px(12.))
            .hover(move |d| d.bg(c.tile2))
            .on_click(open)
            .child(div().flex_1().min_w_0().child(said))
            .child(icon(Icon::Chevrons, 11., c.dim))
    }
}

/// Заголовки колонок.
fn head(c: Theme, cols: Cols) -> Div {
    let steps = words::STEPS.into_iter().zip(STEPS).enumerate().map(|(i, (name, glyph))| {
        let tone = if i == 0 { c.blue } else { c.dim };
        let head = div().w(px(cols.cell)).flex().items_center().justify_center().gap(px(4.));
        // В узких клетках значок не помещается рядом со словом.
        head.when(cols.cell >= 80., |h| h.child(icon(glyph, 12., tone))).child(name)
    });
    div()
        .flex()
        .items_center()
        .gap(px(3.))
        .h(px(24.))
        .text_size(px(size::SMALL))
        .font_weight(FontWeight::MEDIUM)
        .text_color(c.dim)
        .child(div().flex_1().min_w_0().px(px(12.)).child(words::KIND))
        .child(div().flex().flex_none().gap(px(3.)).children(steps))
        .child(div().flex_none().w(px(cols.answer)).pl(px(15.)).child(words::ASKS))
}
