//! Вкладка «Решила сама»: что очередь решила без человека и чем это вернуть. Читается и возвращается в фоне.
use bdvr::decided::{Back, Shown, What};
use gpui::prelude::*;
use gpui::{Context, Div, Entity, Focusable, FontWeight, Hsla, Role, Window, div, px};

use super::{Auto, words};
use crate::parts::{Button, Icon, Input, Typed, icon, named};
use crate::theme::{Theme, radius, size};

/// Уже этого причина встаёт под тем, что сделано: двум колонкам рядом тесно.
const NARROW: f32 = 760.;

/// Какое решение: номера у записи нет, а эти три поля не повторяются.
pub(super) type Key = (jiff::Timestamp, Option<String>, &'static str);

/// Что сейчас делается с возвратом.
#[derive(Default)]
pub(super) struct Doing {
    /// Ждёт согласия на необратимое.
    confirm: Option<Key>,
    /// Пишут новый ответ агенту.
    answer: Option<(Key, Entity<Input>)>,
    /// Идёт возврат; второй пока не начать.
    going: Option<Key>,
    /// Сделано при человеке: кнопки у строки уже нет, а что с ней стало, видно.
    made: Vec<Key>,
}

impl Doing {
    /// Незаконченный ответ и вопрос с прошлого захода не всплывают; идущий возврат помним.
    pub(super) fn leave(&mut self) {
        *self = Self { going: self.going.take(), ..Self::default() };
    }
}

fn key(one: &Shown) -> Key {
    (one.at, one.issue.clone(), one.case)
}

fn at(one: &Shown) -> String {
    one.at.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%H:%M").to_string()
}

fn title(one: &Shown) -> String {
    match (&one.issue, one.title.is_empty()) {
        (None, _) => words::QUEUE.into(),
        (Some(id), true) => id.clone(),
        _ => one.title.clone(),
    }
}

pub(crate) fn glyph(case: &str) -> Icon {
    match case {
        "repeated" => Icon::Repeat,
        "after_limit" => Icon::Play,
        "merged" | "landed" => Icon::Merge,
        "stronger" => Icon::Up,
        "answered" => Icon::Ask,
        "accepted" => Icon::Tests,
        "risky" => Icon::Doc,
        _ => Icon::Time,
    }
}

fn capital(text: &str) -> String {
    let mut all = text.chars();
    all.next().map(|first| first.to_uppercase().chain(all).collect()).unwrap_or_default()
}

fn action(back: &Back) -> String {
    match back.what {
        What::Revert => words::revert(back.base.as_deref().unwrap_or_default()),
        What::Answer => words::ANSWER.into(),
        What::Flaky => words::FLAKY.into(),
    }
}

impl Auto {
    pub(super) fn load_log(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.shared.state.read(cx).automation() else { return };
        self.log_asked += 1;
        let asked = self.log_asked;
        let done = cx.background_spawn(async move { source.log() });
        cx.spawn(async move |this, cx| {
            let done = done.await;
            // Окно уже закрыто — показывать некому.
            let _ = this.update(cx, |this, cx| {
                if this.log_asked != asked {
                    return;
                }
                match done {
                    Ok(log) => {
                        this.log = Some(log);
                        this.recount(cx);
                    }
                    Err(why) => this.error = Some(why),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Возврат идёт своей задачей, мимо очереди записей: откат с проверкой проекта длится минутами.
    fn take_back(&mut self, of: Key, backs: Vec<Back>, answer: String, cx: &mut Context<Self>) {
        let Some(source) = self.shared.state.read(cx).automation() else { return };
        if self.doing.going.is_some() {
            return;
        }
        (self.doing.confirm, self.doing.answer, self.error) = (None, None, None);
        self.doing.going = Some(of.clone());
        let project = self.project.clone();
        let done = cx.background_spawn(async move { source.back(&backs, &answer) });
        cx.spawn(async move |this, cx| {
            let done = done.await;
            let _ = this.update(cx, |this, cx| {
                if this.project != project {
                    return;
                }
                this.doing.going = None;
                match done {
                    Ok(()) => this.doing.made.push(of),
                    Err(why) => this.error = Some(crate::words::refusal(&why)),
                }
                // Часть откатов эпика могла пройти и при отказе: список читается заново в обоих случаях.
                this.load_log(cx);
                this.shared.state.update(cx, |state, _| state.reread());
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn press(&mut self, of: Key, backs: &[Back], window: &mut Window, cx: &mut Context<Self>) {
        match backs.first().map(|b| b.what) {
            Some(What::Revert) => self.doing.confirm = Some(of),
            Some(What::Answer) => {
                let input = cx.new(|cx| Input::new(&self.shared, words::REPLY, cx).placeholder(words::REPLY));
                cx.subscribe(&input, |this: &mut Self, _, typed: &Typed, cx| {
                    if *typed == Typed::Submit {
                        this.send(cx);
                    }
                })
                .detach();
                input.focus_handle(cx).focus(window, cx);
                self.doing.answer = Some((of, input));
            }
            Some(What::Flaky) => return self.take_back(of, backs.to_vec(), String::new(), cx),
            None => {}
        }
        cx.notify();
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        let Some((of, input)) = &self.doing.answer else { return };
        let text = input.read(cx).text().trim().to_owned();
        if text.is_empty() {
            return;
        }
        let of = of.clone();
        let backs = self.backs(&of);
        self.take_back(of, backs, text, cx);
    }

    fn backs(&self, of: &Key) -> Vec<Back> {
        let decided = self.log.iter().flat_map(|log| &log.decided);
        decided.filter(|one| key(one) == *of).flat_map(|one| one.back.clone()).collect()
    }

    pub(super) fn log_view(&self, c: Theme, width: f32, cx: &mut Context<Self>) -> Div {
        let all = div().flex().flex_col();
        let Some(log) = &self.log else {
            let placed = self.shared.state.read(cx).automation().is_some();
            let missing = if placed { words::READING_LOG } else { words::NOTHING };
            return all.when(self.error.is_none(), |d| d.child(div().text_color(c.dim).child(missing)));
        };
        let head = div().text_size(px(size::TITLE)).font_weight(FontWeight::SEMIBOLD).pb(px(6.));
        let all = all.children(self.suggestions(c, cx)).child(head.child(words::LAST_NIGHT));
        if log.decided.is_empty() {
            let said = named(div().id("auto-log-empty"), Role::Label, words::EMPTY);
            return all.child(said.max_w(px(640.)).text_color(c.dim).child(words::EMPTY));
        }
        let narrow = width < NARROW;
        let line = c.line;
        let rows = log.decided.iter().enumerate().map(|(i, one)| self.logged(c, i, one, narrow, line, cx));
        all.children(rows.collect::<Vec<_>>())
    }

    fn logged(&self, c: Theme, i: usize, one: &Shown, narrow: bool, line: Hsla, cx: &mut Context<Self>) -> Div {
        let (of, when, whose, what) = (key(one), at(one), title(one), capital(&one.what));
        let said = format!("{when}, {whose}: {what}. {}", one.why);
        let (time, name, act) = if narrow { (44., 120., 120.) } else { (52., 190., 132.) };
        let deed = div().flex().items_center().gap(px(8.)).child(icon(glyph(one.case), 15., c.ink));
        let deed = deed.child(div().flex_1().min_w_0().child(what));
        let why = div().text_color(c.dim).child(one.why.clone());
        let middle = div().flex().flex_1().min_w_0();
        let middle = match narrow {
            true => middle.flex_col().child(deed).child(why),
            false => middle.items_center().gap(px(12.)).child(deed.flex_1().min_w_0()).child(why.flex_1().min_w_0()),
        };
        let row = named(div().id(("auto-log", i)), Role::ListItem, said)
            .flex()
            .items_center()
            .gap(px(12.))
            .min_h(px(37.))
            .py(px(3.))
            .child(div().w(px(time)).flex_none().text_color(c.dim).child(when.clone()))
            .child(div().w(px(name)).flex_none().font_weight(FontWeight::MEDIUM).child(whose.clone()))
            .child(middle)
            .child(div().w(px(act)).flex_none().flex().justify_end().child(self.cell(c, i, one, &whose, &when, cx)));
        let under = self.under(c, &of, one, &whose, cx);
        div().flex().flex_col().when(i > 0, |d| d.border_t_1().border_color(line)).child(row).children(under)
    }

    /// Правая колонка: кнопка возврата или что с ним стало.
    fn cell(&self, c: Theme, i: usize, one: &Shown, whose: &str, when: &str, cx: &mut Context<Self>) -> Div {
        let of = key(one);
        let going = self.doing.going.as_ref() == Some(&of);
        let Some(back) = one.back.first() else {
            let made = self.doing.made.contains(&of).then_some(words::DONE);
            return div().text_color(c.dim).children(made);
        };
        let words = action(back);
        let name = format!("{words}: {whose}, {when}");
        let button = Button::new(("auto-back", i), &self.shared, words).name(name).small().busy(going);
        let backs = one.back.clone();
        let button = button.disabled(self.doing.going.is_some());
        div().child(button.on_click({
            let this = cx.entity();
            move |_, window, cx| this.update(cx, |this, cx| this.press(of.clone(), &backs, window, cx))
        }))
    }

    /// Под строкой: вопрос перед необратимым или поле ответа.
    fn under(&self, c: Theme, of: &Key, one: &Shown, whose: &str, cx: &mut Context<Self>) -> Option<Div> {
        let strip = div().flex().flex_wrap().items_center().gap(px(8.)).p(px(10.)).mb(px(8.));
        let strip = strip.rounded(px(radius::BLOCK)).bg(c.tile2);
        let cancel = |id: &'static str, words: &'static str, cx: &mut Context<Self>| {
            Button::new(id, &self.shared, words).small().on_click(cx.listener(|this, _, _, cx| {
                (this.doing.confirm, this.doing.answer) = (None, None);
                cx.notify();
            }))
        };
        if self.doing.confirm.as_ref() == Some(of) {
            let base = one.back.first().and_then(|b| b.base.clone()).unwrap_or_default();
            let asked = words::ask_revert(whose, &base);
            let text = named(div().id("auto-revert-ask"), Role::Alert, asked.clone()).child(asked);
            let (backs, of) = (one.back.clone(), of.clone());
            let yes = Button::new("auto-revert-yes", &self.shared, words::REMOVE).primary().small();
            let yes = yes.on_click(cx.listener(move |this, _, _, cx| {
                this.take_back(of.clone(), backs.clone(), String::new(), cx);
            }));
            let no = cancel("auto-revert-no", words::LEAVE, cx);
            return Some(strip.child(text.flex_1().min_w(px(240.))).child(yes).child(no));
        }
        let (_, input) = self.doing.answer.as_ref().filter(|(k, _)| k == of)?;
        let send = Button::new("auto-answer-send", &self.shared, words::SEND).primary().small();
        let send = send.on_click(cx.listener(|this, _, _, cx| this.send(cx)));
        let field = div().flex_1().min_w(px(240.)).child(input.clone());
        Some(strip.child(field).child(send).child(cancel("auto-answer-no", words::CANCEL, cx)))
    }
}
