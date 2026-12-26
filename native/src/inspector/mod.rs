//! Инспектор: всё о выбранной задаче и ответ агенту.
mod ask;
mod facts;
mod head;
mod held;
mod land;
mod mine;
mod mode;
mod panel;
mod plan;
mod tell;
mod term;
mod words;

pub(crate) use words::MODES;

use std::collections::{HashMap, HashSet};

use bdvr::view::{Ask, Card, Row, StepName};
use gpui::prelude::*;
use gpui::{Context, Div, Entity, EventEmitter, SharedString, Subscription, Window, div, px};
use jiff::Timestamp;

use crate::parts::motion::{E, INSPECTOR, QUESTION, Tween};
use crate::parts::{Input, Part, Scroll, Shared};
use crate::theme::{Theme, radius, size};

pub use panel::{MARGIN, MAX, MIN, Panel, WIDE, WIDTH};
use tell::Asked;
pub use term::script;

/// Откуда выезжает показанный инспектор.
const SLIDE: f32 = 26.;

/// Ширину сменили или инспектор спрятали: окну пора расставить части заново.
pub struct Resized;

/// Всё, что нужно одному кадру.
struct Seen {
    row: Row,
    card: Option<Card>,
    c: Theme,
    now: Timestamp,
    resume: Option<String>,
    running: bool,
    always: bool,
    stops: Vec<StepName>,
    /// Кнопка с идущим поручением.
    busy: Option<String>,
    /// Вопрос ждёт ответа: остальное короче.
    asking: bool,
    sent: bool,
}

pub struct Inspector {
    shared: Shared,
    pub(crate) panel: Panel,
    dragging: bool,
    slide: Tween,
    /// Только что показали: следующий кадр начинает выезд.
    appeared: bool,
    over: bool,
    scrolls: HashMap<String, Scroll>,
    /// Поле ответа у каждого вопроса своё: набранное не переезжает к другой задаче.
    replies: HashMap<String, (Entity<Input>, Subscription)>,
    asked: Option<Asked>,
    /// Отказ и задача, про которую он.
    trouble: Option<(String, String)>,
    /// Вопросы, ответ на которые очередь приняла: второй раз тот же не уходит.
    told: HashSet<String>,
    /// Что читать перед «Влить»: изменения или почему не прочлись.
    review: Option<held::Read>,
    reading: bool,
    /// Растёт, когда прочитанное забывают: ответ прежнего чтения не берётся.
    reads: u64,
    files: Option<String>,
    report: Option<String>,
    /// Вопрос, что раскрывается, и задача под ним.
    opened: (String, Option<String>),
    grow: Tween,
}

impl EventEmitter<Resized> for Inspector {}

/// Один вопрос — одна остановка задачи с одним названием.
fn key_of(issue: &str, ask: &Ask) -> String {
    let since = ask.since.map(|t| t.to_string()).unwrap_or_default();
    format!("{issue} {since} {}", ask.title)
}

impl Inspector {
    pub fn new(shared: Shared, memory: Option<std::path::PathBuf>, cx: &mut Context<Self>) -> Self {
        let panel = Panel::load(memory.map(|f| f.with_file_name("native-inspector")));
        if panel.hidden() {
            shared.state.update(cx, |state, _| state.keep_inspector_hidden());
        }
        cx.observe(&shared.state, |this: &mut Self, _, cx| {
            this.follow(cx);
            this.answered(cx);
            // Ушли от задачи — вернувшись, человек читает ветку заново.
            let picked = this.shared.state.read(cx).picked();
            if this.review.as_ref().is_some_and(|r| Some(r.stamp.0.as_str()) != picked) {
                this.forget_review();
            }
            cx.notify();
        })
        .detach();
        Self {
            shared,
            panel,
            appeared: false,
            over: false,
            dragging: false,
            slide: Tween::new(0., INSPECTOR, E),
            scrolls: HashMap::new(),
            replies: HashMap::new(),
            asked: None,
            trouble: None,
            told: HashSet::new(),
            review: None,
            reading: false,
            reads: 0,
            files: None,
            report: None,
            opened: (String::new(), None),
            grow: Tween::new(1., QUESTION, E),
        }
    }

    /// Сколько места справа занять в окне шириной `wide`, где слева занято `left`.
    pub fn room(&self, wide: f32, left: f32) -> f32 {
        self.panel.room(wide, left)
    }

    pub fn fits(&self, wide: f32, left: f32) -> bool {
        self.panel.fits(wide, left)
    }

    /// Ширина с полем, когда он открыт поверх середины.
    pub fn width(&self) -> f32 {
        self.panel.width() + MARGIN
    }

    /// Скрытие держит состояние окна: им же управляет кнопка в заголовке.
    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        self.shared.state.update(cx, |state, cx| {
            state.toggle_inspector();
            cx.notify();
        });
    }

    /// Спрятали или показали: запомнить и расставить части заново.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let state = self.shared.state.read(cx);
        let (hidden, over) = (state.inspector_hidden(), state.inspector_over());
        // Открытый поверх середины выезжает так же, как показанный.
        if std::mem::replace(&mut self.over, over) != over {
            self.appeared = over;
        }
        if hidden == self.panel.hidden() {
            return;
        }
        self.panel.set_hidden(hidden);
        self.appeared = !hidden;
        cx.emit(Resized);
    }

    fn seen(&mut self, c: Theme, cx: &mut Context<Self>) -> Option<Seen> {
        let state = self.shared.state.read(cx);
        let row = state.row()?.clone();
        // Пока карточка не прочитана, видно то, что есть в строке.
        let card = state.card().cloned();
        let view = state.shown();
        let ask = card.as_ref().and_then(|k| k.ask.as_ref());
        let sent =
            card.as_ref().is_some_and(|k| k.sent) || ask.is_some_and(|a| self.told.contains(&key_of(&row.id, a)));
        let stopped = card.as_ref().is_some_and(|k| k.step.is_some() || k.ask.is_some());
        Some(Seen {
            c,
            now: state.now(),
            resume: view.and_then(|v| v.resume.clone()).filter(|_| stopped),
            running: view.is_some_and(|v| v.running),
            always: view.is_some_and(|v| v.always),
            stops: view.map(|v| v.road.stops.clone()).unwrap_or_default(),
            busy: self.asked.as_ref().filter(|a| a.issue == row.id).map(|a| a.tag.clone()),
            asking: ask.is_some() && !sent,
            sent,
            row,
            card,
        })
    }

    /// Как задачу ведёт очередь: режим, шаги и чем.
    fn run(&mut self, seen: &Seen, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap(px(11.))
            .children(self.mode(seen, cx))
            .children(self.steps(seen, cx))
            .children(self.facts(seen, cx))
    }
}

impl Part for Inspector {
    /// Цифры выбирают вариант ответа.
    fn key(&mut self, key: &gpui::Keystroke, cx: &mut Context<Self>) {
        if key.modifiers.modified() {
            return;
        }
        if let Some(at) = key.key.parse::<usize>().ok().filter(|n| (1..=9).contains(n)) {
            self.choose(at - 1, cx);
        }
    }
}

/// Пометка под карточкой.
fn note(words: impl Into<SharedString>, color: gpui::Hsla) -> Div {
    div().px(px(5.)).text_size(px(size::SMALL)).line_height(px(size::SMALL_LINE)).text_color(color).child(words.into())
}

/// Белая строка-карточка внутри цветной.
fn white(c: &Theme) -> Div {
    div().rounded(px(radius::CARD)).bg(c.pop).text_color(c.ink)
}

impl Render for Inspector {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.shared.theme(window);
        if std::mem::take(&mut self.appeared) {
            let (now, still) = (cx.background_executor().now(), self.shared.motion.still(window, cx));
            self.slide = Tween::new(SLIDE, INSPECTOR, E);
            self.slide.aim(0., now, still);
        }
        let slide = self.slide.frame(window, cx);
        let Some(seen) = self.seen(c, cx) else {
            let Some(land) = self.shared.state.read(cx).land().cloned() else { return div() };
            let body = self.land(c, &land, cx);
            return self.framed(land.id, c, slide, body, cx);
        };
        let id = seen.row.id.clone();

        // Вопрос, пришедший к открытой задаче, раскрывается; при смене задачи всё на месте сразу.
        let question = seen.card.as_ref().filter(|_| seen.asking).and_then(|k| k.ask.as_ref()).map(|a| key_of(&id, a));
        if (&self.opened.0, &self.opened.1) != (&id, &question) {
            if self.opened.0 == id && question.is_some() {
                let (now, still) = (cx.background_executor().now(), self.shared.motion.still(window, cx));
                self.grow = Tween::new(0., QUESTION, E);
                self.grow.aim(1., now, still);
            } else {
                self.grow = Tween::new(1., QUESTION, E);
            }
            self.opened = (id.clone(), question);
        }
        let grown = self.grow.frame(window, cx);

        let trouble = self.trouble.as_ref().filter(|t| t.0 == id).map(|t| note(t.1.clone(), c.youtx));
        let card = self.ask(&seen, cx).map(|d| d.when(grown < 1., |d| d.max_h(px(600. * grown)).overflow_hidden()));
        let mine = seen.row.mine.as_ref().map(|m| self.mine(&seen, m, cx));
        let body = div()
            .flex()
            .flex_col()
            .min_h_full()
            .gap(px(11.))
            .p(px(9.))
            .pt(px(9.))
            .child(self.header(&seen, cx))
            .children(self.status(&seen))
            .children(card)
            .children(mine)
            .children(seen.sent.then(|| note(words::SENT, c.dim)))
            .children(
                (seen.resume.is_some() && seen.card.as_ref().is_some_and(|k| k.sent)).then(|| note(words::KEPT, c.dim)),
            )
            .children(trouble)
            .children(self.session(&seen, cx))
            // Свою задачу ведёт человек: карточка «Делаю сам» говорит всё сама.
            .children(seen.row.mine.is_none().then(|| self.run(&seen, cx)))
            .children(self.changed(&seen, cx))
            .children(self.feed(&seen));
        self.framed(id, c, slide, body, cx)
    }
}

impl Inspector {
    /// Панель с прокруткой и краем вокруг того, что в ней показано.
    fn framed(&mut self, id: String, c: Theme, slide: f32, body: Div, cx: &mut Context<Self>) -> Div {
        let scroll = self.scrolls.entry(id).or_default();
        let panel = div()
            .id("inspector-panel")
            .aria_label(words::NAME)
            .relative()
            .size_full()
            .overflow_hidden()
            .rounded(px(radius::PANEL))
            .bg(c.side)
            .line_height(px(size::LINE))
            .child(scroll.area("inspector", &c, body))
            .child(self.edge(cx));
        div().size_full().pr(px(MARGIN)).py(px(MARGIN)).when(slide > 0., |d| d.relative().left(px(slide))).child(panel)
    }
}
