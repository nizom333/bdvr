//! Окно задачи: по чему её считают готовой, что делает агент и строка ему; справа — блоки инспектора.
use std::collections::HashSet;

use bdvr::list::Mark;
use bdvr::view::Card;
use bdvr_desk::act::{Act, Refusal};
use bdvr_desk::session;
use gpui::prelude::*;
use gpui::{Context, Div, Entity, FontWeight, Window, div, px};

use super::words;
use crate::inspector::Inspector;
use crate::parts::{Icon, Input, Scroll, Shared, Typed, icon};
use crate::theme::{Theme, radius};
use crate::words as say;

const ASIDE: f32 = 300.;

pub struct TaskView {
    shared: Shared,
    aside: Entity<Inspector>,
    line: Entity<Input>,
    scroll: Scroll,
    /// На какие вопросы отсюда уже ответили.
    told: HashSet<String>,
    refused: Option<String>,
    /// Строка агенту ещё идёт.
    telling: bool,
}

/// Вопрос, на который отвечают: тот же вопрос той же задачи.
fn asked(card: &Card) -> String {
    let ask = card.ask.as_ref();
    format!("{:?} {}", ask.and_then(|a| a.since), ask.map_or("", |a| a.title.as_str()))
}

impl TaskView {
    pub(super) fn new(shared: Shared, cx: &mut Context<Self>) -> Self {
        cx.observe(&shared.state, |_, _, cx| cx.notify()).detach();
        let line = cx.new(|cx| Input::new(&shared, words::WRITE, cx).placeholder(words::WRITE).bare());
        cx.subscribe(&line, |this, line, what, cx| {
            if *what == Typed::Submit {
                let text = line.read(cx).text().trim().to_owned();
                this.submit(text, cx);
            }
        })
        .detach();
        let aside = cx.new(|cx| Inspector::aside(shared.clone(), cx));
        Self { shared, aside, line, scroll: Scroll::default(), told: HashSet::new(), refused: None, telling: false }
    }

    /// Строка агенту — для тестов.
    pub fn line(&self) -> &Entity<Input> {
        &self.line
    }

    /// Почему набранное не ушло.
    pub fn refused(&self) -> Option<&str> {
        self.refused.as_deref()
    }

    /// Вопрос, на который ещё можно ответить строкой.
    fn open_ask<'a>(&self, card: &'a Card) -> Option<&'a bdvr::view::Ask> {
        card.ask.as_ref().filter(|a| a.answers && !card.sent && !self.told.contains(&asked(card)))
    }

    /// На вопрос отвечает поручение очереди, как из карточки, иначе строка идёт в сессию. Поле очищается, только
    /// когда строка ушла.
    fn submit(&mut self, text: String, cx: &mut Context<Self>) {
        let Some(card) = self.shared.state.read(cx).card().cloned() else { return };
        if text.is_empty() || self.telling {
            return;
        }
        self.refused = None;
        if let Some(ask) = self.open_ask(&card) {
            let option = text.parse::<usize>().ok().filter(|_| text.len() == 1);
            let option = option.and_then(|n| ask.options.get(n.checked_sub(1)?).cloned());
            let act = Act::Answer { issue: card.id.clone(), text: option.unwrap_or(text) };
            let this = cx.weak_entity();
            let key = asked(&card);
            let sent_as = key.clone();
            let sent = self.shared.state.update(cx, |state, cx| {
                state.perform(act, cx, move |_, refused, cx| {
                    // Окно могли уже закрыть.
                    let _ = this.update(cx, |this, cx| {
                        if refused.is_some() {
                            this.told.remove(&sent_as);
                        }
                        this.refused = refused;
                        cx.notify();
                    });
                })
            });
            if sent {
                self.told.insert(key);
                self.line.update(cx, |line, cx| line.set_text("", cx));
            }
            return;
        }
        let (Some(session), Some(source)) = (card.session, self.shared.state.read(cx).terminals()) else { return };
        self.telling = true;
        let line = text.clone();
        let said = cx.background_spawn(async move {
            let opened = source.open(&session)?;
            let told = match (opened.led)() {
                Ok(true) => session::say(&opened.command, &line),
                Ok(false) => Err(Refusal::Unsent),
                Err(refusal) => Err(refusal),
            };
            told.map_err(|e| say::refusal(&e))
        });
        cx.spawn(async move |this, cx| {
            let said = said.await;
            let _ = this.update(cx, |this, cx| {
                this.telling = false;
                match said {
                    Ok(()) if this.line.read(cx).text().trim() == text => {
                        this.line.update(cx, |line, cx| line.set_text("", cx));
                    }
                    Ok(()) => {}
                    Err(why) => this.refused = Some(why),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

fn section(title: &'static str) -> Div {
    let head = div().text_size(px(15.)).line_height(px(20.)).font_weight(FontWeight::SEMIBOLD).pb(px(8.));
    div().flex().flex_col().flex_none().child(head.child(title))
}

/// По одному пункты приёмки никто не отмечает, поэтому галочки — только у влитой задачи.
fn criteria(card: &Card, c: Theme) -> Option<Div> {
    let done = card.mark == Mark::Done;
    let one = |words: &String| {
        let mark = div().flex_none().size(px(14.)).mt(px(2.)).flex().items_center().justify_center();
        let mark = match done {
            true => mark.child(icon(Icon::Ok, 14., c.ink)),
            false => mark.child(div().size(px(8.)).rounded(px(2.5)).border_1().border_color(c.dim)),
        };
        div()
            .flex()
            .items_start()
            .gap(px(10.))
            .min_h(px(24.))
            .child(mark)
            .child(div().flex_1().min_w_0().child(words.clone()))
    };
    (!card.criteria.is_empty()).then(|| section(words::READY).children(card.criteria.iter().map(one)))
}

/// Последние действия агента из журнала сессии, новые сверху.
fn doing(card: &Card, c: Theme) -> Option<Div> {
    let one = |d: &bdvr::view::Deed| {
        div()
            .flex()
            .items_center()
            .gap(px(11.))
            .min_h(px(26.))
            .child(div().flex_none().w(px(38.)).text_color(c.dim).child(say::clock(d.at.as_second())))
            .child(div().flex_none().size(px(8.)).rounded(px(2.5)).bg(c.blue))
            .child(div().flex_1().min_w_0().truncate().child(d.text.clone()))
    };
    (!card.doing.is_empty()).then(|| section(words::DOING).children(card.doing.iter().map(one)))
}

impl Render for TaskView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.shared.theme(window);
        let state = self.shared.state.read(cx);
        let card = state.card().cloned();
        let body = div()
            .flex()
            .flex_col()
            .gap(px(24.))
            .children(card.as_ref().and_then(|k| criteria(k, c)))
            .children(card.as_ref().and_then(|k| doing(k, c)));
        let ask = card.as_ref().and_then(|k| self.open_ask(k)).map(|ask| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(9.))
                .px(px(11.))
                .py(px(7.))
                .rounded(px(radius::BUTTON))
                .bg(c.yousoft)
                .text_color(c.youtx)
                .font_weight(FontWeight::MEDIUM)
                .child(icon(Icon::Ask, 14., c.youtx))
                .child(div().flex_1().min_w_0().child(ask.title.clone()))
        });
        // Отказ на команду меню пришёл состоянию окна.
        let refused = self.refused.clone().or_else(|| state.refused().map(str::to_owned));
        let note = |said: String| div().flex_none().text_color(c.dim).child(said);
        let sent = card.as_ref().is_some_and(|k| k.sent || self.told.contains(&asked(k)));
        // Влитой задаче писать некому, а на вопрос отвечают и без живой сессии.
        let writable =
            card.as_ref().is_some_and(|k| k.mark != Mark::Done && (self.open_ask(k).is_some() || k.session.is_some()));
        let line = writable.then(|| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .h(px(34.))
                .px(px(9.))
                .rounded(px(radius::BUTTON))
                .bg(c.side)
                .child(div().flex_1().min_w_0().child(self.line.clone()))
                .child(div().flex_none().text_color(c.dim).child("↵"))
        });
        let area = self.scroll.area("task", &c, body);
        let main = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap(px(8.))
            .child(div().flex_1().min_h_0().child(area))
            .children(ask)
            .children(sent.then(|| note(crate::inspector::SENT.to_owned())))
            .children(refused.map(note))
            .children(line);
        div()
            .size_full()
            .flex()
            .gap(px(16.))
            .pt(px(2.))
            .pl(px(16.))
            .pr(px(8.))
            .pb(px(8.))
            .child(main)
            .child(div().flex_none().w(px(ASIDE)).h_full().child(self.aside.clone()))
    }
}
