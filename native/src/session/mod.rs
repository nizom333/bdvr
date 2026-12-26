//! Экран «Сессия»: задачи очереди и терминал выбранной.
mod cells;
mod head;
mod keys;
mod list;
mod mail;
mod panel;
mod select;
mod source;
mod terminal;
mod words;

use std::collections::HashSet;
use std::time::Duration;

use bdvr::view::Card;
use bdvr_desk::act::Act;
use gpui::prelude::*;
use gpui::{App, Context, Div, Entity, EventEmitter, Keystroke, Pixels, Point, Window, div, px, rgb, white};

pub use source::{Opened, Source};
pub use terminal::Terminal;

use crate::parts::{Input, Part, Shared, Typed};
use crate::state::Room;
use crate::theme::{Theme, radius, size, tty};

/// Что экран просит у окна: лист «Изменения» живёт у инспектора.
pub enum Asked {
    Changes(Point<Pixels>),
    Popin,
}

pub struct Session {
    shared: Shared,
    full: bool,
    windowed: bool,
    open: Option<(String, Entity<Terminal>)>,
    line: Entity<Input>,
    /// На какие вопросы отсюда уже ответили.
    told: HashSet<String>,
    refused: Option<String>,
    /// Строка в терминал ещё идёт: второй `Enter` её не повторит.
    telling: bool,
    copied: bool,
    /// Терминал только что открыт: клавиши — ему.
    focus_next: bool,
    /// Ширина середины окна.
    room: f32,
}

impl EventEmitter<Asked> for Session {}

/// Вопрос, на который отвечают: тот же вопрос той же задачи.
fn asked(card: &Card) -> String {
    let ask = card.ask.as_ref();
    format!("{} {:?} {}", card.id, ask.and_then(|a| a.since), ask.map_or("", |a| a.title.as_str()))
}

impl Session {
    pub fn new(shared: Shared, cx: &mut Context<Self>) -> Self {
        cx.observe(&shared.state, |this, _, cx| this.follow(cx)).detach();
        let line = cx.new(|cx| Input::new(&shared, words::WRITE, cx).console());
        cx.subscribe(&line, |this, line, what, cx| {
            if *what == Typed::Submit {
                let text = line.read(cx).text().trim().to_owned();
                if this.submit(text, cx) {
                    line.update(cx, |line, cx| line.set_text("", cx));
                }
            }
        })
        .detach();
        Self {
            shared,
            full: false,
            windowed: false,
            open: None,
            line,
            told: HashSet::new(),
            refused: None,
            telling: false,
            copied: false,
            focus_next: false,
            room: 0.,
        }
    }

    /// Терминал отдельным окном.
    pub(crate) fn windowed(shared: Shared, cx: &mut Context<Self>) -> Self {
        Self { windowed: true, ..Self::new(shared, cx) }
    }

    pub fn terminal(&self) -> Option<Entity<Terminal>> {
        self.open.as_ref().map(|open| open.1.clone())
    }

    /// Строка ввода под терминалом — для тестов.
    pub fn line(&self) -> &Entity<Input> {
        &self.line
    }

    pub fn full(&self) -> bool {
        self.full
    }

    pub fn fit(&mut self, room: f32) {
        self.room = room;
    }

    /// Ширина панели терминала: середина окна без списка слева и полей.
    fn width(&self) -> f32 {
        let beside = if self.full { 0. } else { list::WIDE + 26. };
        self.room + 28. - beside
    }

    pub fn toggle_full(&mut self, cx: &mut Context<Self>) {
        self.full = !self.full;
        if let Some(terminal) = self.terminal() {
            let full = self.full;
            terminal.update(cx, |t, _| t.full = full);
        }
        cx.notify();
        // Панель слева уходит и возвращается — это решает кадр окна.
        self.shared.state.update(cx, |_, cx| cx.notify());
    }

    /// Карточка выбранной задачи, а не той, что выбирали раньше.
    fn card<'a>(&self, cx: &'a gpui::App) -> Option<&'a Card> {
        let state = self.shared.state.read(cx);
        state.card().filter(|card| state.picked() == Some(card.id.as_str()))
    }

    /// Открывает терминал выбранной задачи и закрывает прежний: ушли с экрана или сменили проект — закрыт.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let state = self.shared.state.read(cx);
        let here = state.room() == Room::Session;
        self.full &= here;
        let want = here.then(|| self.card(cx).and_then(|card| card.session.clone())).flatten();
        if want.as_deref() != self.open.as_ref().map(|open| open.0.as_str()) {
            if let Some((_, old)) = self.open.take() {
                old.update(cx, |t, _| t.close());
            }
            self.refused = None;
            if let Some(session) = want {
                let source = self.shared.state.read(cx).terminals();
                let terminal = cx.new(|cx| Terminal::new(session.clone(), source, cx));
                let full = self.full;
                terminal.update(cx, |t, _| t.full = full);
                cx.observe(&terminal, |_, _, cx| cx.notify()).detach();
                self.open = Some((session, terminal));
                self.focus_next = true;
            }
        }
        let asks = self.card(cx).is_some_and(|c| c.ask.as_ref().is_some_and(|a| a.answers));
        let placeholder = if asks { words::ANSWER } else { words::WRITE };
        self.line.update(cx, |line, cx| {
            line.set_placeholder(placeholder, cx);
        });
        cx.notify();
    }

    /// Почему набранное не ушло: сказано над терминалом.
    pub fn refused(&self) -> Option<&str> {
        self.refused.as_deref()
    }

    /// Что сказано над терминалом. У отдельного окна нет шапки: отказ поручения говорится здесь же.
    pub fn said<'a>(&'a self, cx: &'a App) -> Option<&'a str> {
        let errand = self.shared.state.read(cx).refused().filter(|_| self.windowed);
        self.refused.as_deref().or(errand)
    }

    fn answered(&self, card: &Card) -> bool {
        card.sent || self.told.contains(&asked(card))
    }

    /// Строка ввода: на вопрос — поручение очереди, как из карточки, иначе — в терминал. `false` — не ушло.
    fn submit(&mut self, text: String, cx: &mut Context<Self>) -> bool {
        if text.is_empty() {
            return false;
        }
        let ask = self.card(cx).filter(|c| c.ask.as_ref().is_some_and(|a| a.answers)).cloned();
        let Some(card) = ask else {
            let Some(terminal) = self.terminal() else { return false };
            self.tell(terminal, text, cx);
            return false;
        };
        self.answer(&card, chosen(&card, &text).unwrap_or(text), cx)
    }

    /// Поле очищается, только когда строка дошла: при отказе набранное не пропадает.
    fn tell(&mut self, terminal: Entity<Terminal>, text: String, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.telling, true) {
            return;
        }
        self.refused = None;
        let said = terminal.update(cx, |t, cx| t.say(text.clone(), cx));
        let to = terminal.entity_id();
        let shown = terminal.clone();
        cx.spawn(async move |this, cx| {
            let said = said.await;
            let _ = this.update(cx, |this, cx| {
                this.telling = false;
                // Ответ из терминала прошлой задачи к этой не относится.
                if this.terminal().is_none_or(|t| t.entity_id() != to) {
                    return;
                }
                match said {
                    Ok(()) if this.line.read(cx).text().trim() == text.trim() => {
                        this.line.update(cx, |line, cx| line.set_text("", cx));
                    }
                    Ok(()) => {}
                    Err(why) if this.open.as_ref().is_some_and(|open| open.1 == shown) => this.refused = Some(why),
                    Err(_) => {}
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn answer(&mut self, card: &Card, text: String, cx: &mut Context<Self>) -> bool {
        if self.answered(card) {
            return false;
        }
        let key = asked(card);
        let act = Act::Answer { issue: card.id.clone(), text };
        let this = cx.weak_entity();
        let (sent_as, about) = (key.clone(), card.id.clone());
        let sent = self.shared.state.update(cx, |state, cx| {
            state.perform(act, cx, move |state, refused, cx| {
                let here = state.picked() == Some(about.as_str());
                // Экран могли закрыть вместе с окном.
                let _ = this.update(cx, |this, cx| {
                    if refused.is_some() {
                        this.told.remove(&sent_as);
                    }
                    // Отказ прежней задаче под выбранной после был бы о ней.
                    if here {
                        this.refused = refused;
                    }
                    cx.notify();
                });
            })
        });
        if sent {
            self.told.insert(key);
            cx.notify();
        }
        sent
    }

    fn copy(&mut self, session: String, cx: &mut Context<Self>) {
        self.shared.state.update(cx, |state, cx| state.copy_session(session, cx));
        self.copied = true;
        let back = cx.background_executor().timer(Duration::from_secs(2));
        cx.spawn(async move |this, cx| {
            back.await;
            let _ = this.update(cx, |this, cx| {
                this.copied = false;
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

/// Цифрой выбирают готовый ответ.
fn chosen(card: &Card, text: &str) -> Option<String> {
    let at: usize = text.parse().ok().filter(|_| text.len() == 1)?;
    card.ask.as_ref()?.options.get(at.checked_sub(1)?).cloned()
}

impl Part for Session {
    /// Клавиши окна, когда фокус не в терминале и не в строке ввода: цифра отвечает на вопрос.
    fn key(&mut self, stroke: &Keystroke, cx: &mut Context<Self>) {
        if stroke.modifiers.modified() {
            return;
        }
        let Some(card) = self.card(cx).filter(|c| c.ask.as_ref().is_some_and(|a| a.answers)).cloned() else { return };
        if let Some(text) = chosen(&card, &stroke.key) {
            self.answer(&card, text, cx);
        }
    }
}

impl Render for Session {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.shared.theme(window);
        // Под листом или меню клавиши их: курсор встанет в терминал, когда их закроют.
        if !self.shared.popups.read(cx).is_open()
            && std::mem::take(&mut self.focus_next)
            && let Some(terminal) = self.terminal()
        {
            let focus = terminal.read(cx).focus().clone();
            window.focus(&focus, cx);
        }
        if self.windowed {
            return div().size_full().flex().flex_col().child(self.panel(c, cx));
        }
        let top = (!self.full).then(|| crate::top::row(&self.shared, c, self.room, cx));
        let list = (!self.full).then(|| self.list(c, cx));
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .when(!self.full, |d| d.gap(px(8.)).pl(px(10.)).pr(px(8.)).pb(px(8.)))
            .children(list)
            .child(self.panel(c, cx));
        div()
            .size_full()
            .flex()
            .flex_col()
            .text_size(px(size::FONT))
            .children(top.map(|top| div().flex_none().pt_3().pb(px(12.)).px(px(14.)).child(top.mr(px(-4.)))))
            .child(body)
    }
}
