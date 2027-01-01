//! «Автоматика»: когда звать человека и что решать самой. Читается и пишется в фоне.
mod aside;
mod chores;
mod epic;
mod fix;
mod hours;
mod log;
mod own;
mod suggest;
mod when;
pub(crate) mod words;
mod write;

pub(crate) use log::glyph;

use bdvr::advice::Advice;
use bdvr::whatif::WhatIf;
use bdvr_desk::auto::Seen;
use bdvr_desk::decided::Log;
use gpui::prelude::*;
use gpui::{Context, Role, ScrollHandle, Task, Window, div, px};

use crate::parts::{Button, Icon, Scroll, Segmented, Shared, named};
use crate::settings::words as asks;
use crate::state::Room;
use crate::theme::{Theme, radius};

/// Номера вкладок в переключателе.
const TAB_FIX: usize = 1;
const TAB_TIME: usize = 2;
pub(crate) const TAB_LOG: usize = 3;
/// Ширина прогноза и с какой ширины комнаты он встаёт сбоку от таблицы (640 из макета и поля).
const ASIDE: f32 = 328.;
const BESIDE: f32 = 640. + ASIDE + 42.;
/// Уже этой середины четыре вкладки не встают в ряд с названием: иначе пауза и поиск уезжают за край.
const TABS_BESIDE: f32 = 700.;

pub struct Auto {
    shared: Shared,
    scroll: Scroll,
    seen: Option<Seen>,
    /// Считается при смене правил, а не на кадре.
    forecast: Option<WhatIf>,
    /// Комната на экране: вернувшись, смотрим заново.
    here: bool,
    project: Option<std::path::PathBuf>,
    /// Сколько раз настройки переписали мимо комнаты: отмена — тоже запись.
    writes: u64,
    /// Номер чтения: ответ на прежнее не нужен.
    asked: u64,
    /// Записи идут по одной, в порядке нажатий; пока они идут, читать рано.
    pending: usize,
    writing: Option<Task<()>>,
    error: Option<String>,
    /// Что проект снять не дал.
    told: Vec<String>,
    /// Ослабляющее, на которое ждём согласия.
    consent: Option<write::Consent>,
    form: Option<own::Form>,
    /// Решения и отклонённые предложения; читаются, пока открыта их вкладка.
    log: Option<Log>,
    log_open: bool,
    log_asked: u64,
    /// Считается при смене правил и записи, а не на кадре.
    advice: Vec<Advice>,
    doing: log::Doing,
    week: hours::Grid,
    /// Поле времени итогов: заводится, когда впервые понадобилось.
    digest_at: Option<chores::Field>,
    /// Ширина середины окна.
    room: f32,
}

impl Auto {
    pub fn new(shared: Shared, cx: &mut Context<Self>) -> Self {
        cx.observe(&shared.state, |this: &mut Self, _, cx| {
            this.sync(cx);
            cx.notify();
        })
        .detach();
        let mut this = Self {
            shared,
            scroll: Scroll::of(ScrollHandle::new()),
            seen: None,
            forecast: None,
            here: false,
            project: None,
            writes: 0,
            asked: 0,
            pending: 0,
            writing: None,
            error: None,
            told: Vec::new(),
            consent: None,
            form: None,
            log: None,
            log_open: false,
            log_asked: 0,
            advice: Vec::new(),
            doing: Default::default(),
            week: hours::Grid::new(cx),
            digest_at: None,
            room: 0.,
        };
        this.sync(cx);
        this
    }

    pub fn fit(&mut self, room: f32) {
        self.room = room;
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        let state = self.shared.state.read(cx);
        let here = state.room() == Room::Auto;
        let project = state.place().map(|p| p.project.clone());
        let writes = state.writes();
        if project != self.project {
            // Всё виденное и спрошенное — о прежнем проекте. Начатые записи доходят до него сами.
            (self.seen, self.forecast, self.error, self.consent, self.form) = Default::default();
            (self.told, self.pending) = Default::default();
            (self.log, self.advice, self.doing, self.log_open) = Default::default();
            self.log_asked += 1;
            self.week.leave();
            if let Some(writing) = self.writing.take() {
                writing.detach();
            }
            (self.project, self.here) = (project, false);
            self.asked += 1;
        }
        if !here {
            (self.consent, self.error) = (None, None);
            self.week.leave();
        } else if !self.here || writes != self.writes {
            self.load(cx);
        }
        (self.here, self.writes) = (here, writes);
        let log_open = here && self.shared.state.read(cx).auto_tab() == TAB_LOG;
        if log_open && !self.log_open {
            self.load_log(cx);
        } else if !log_open && self.log_open {
            self.doing.leave();
        }
        self.log_open = log_open;
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.shared.state.read(cx).automation() else { return };
        self.asked += 1;
        let asked = self.asked;
        let done = cx.background_spawn(async move { source.seen() });
        cx.spawn(async move |this, cx| {
            let done = done.await;
            // Окно уже закрыто — показывать некому.
            let _ = this.update(cx, |this, cx| {
                if this.asked != asked || this.pending > 0 {
                    return;
                }
                match done {
                    Ok(seen) => {
                        this.seen = Some(seen);
                        this.recount(cx);
                    }
                    Err(why) => this.error = Some(why),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn recount(&mut self, cx: &mut Context<Self>) {
        let source = self.shared.state.read(cx).automation();
        let seen = self.seen.as_ref();
        let both = source.as_ref().zip(seen);
        self.forecast = both.and_then(|(source, seen)| source.forecast(seen, &seen.rules, seen.always));
        let kept = self.log.as_ref().map(|log| log.kept.as_slice());
        self.advice = both.zip(kept).map_or_else(Vec::new, |((source, seen), kept)| source.advice(seen, kept));
    }

    fn header(&self, c: Theme, cx: &mut Context<Self>) -> gpui::Div {
        let state = self.shared.state.clone();
        let middle = Segmented::new("auto-tabs", &self.shared, self.shared.state.read(cx).auto_tab())
            .choice(words::TAB_WHEN, Some(Icon::Bell))
            .choice(words::TAB_FIX, Some(Icon::Repeat))
            .choice(words::TAB_TIME, Some(Icon::Time))
            .choice(words::TAB_LOG, Some(Icon::Spec))
            .on_pick(move |tab, _, cx| {
                state.update(cx, |state, cx| {
                    state.show_auto_tab(tab);
                    cx.notify();
                })
            });
        let under = self.room < TABS_BESIDE;
        crate::top::screen(&self.shared, c, words::TITLE.into(), words::SAID.into(), middle, under, cx)
    }

    /// Отказы, оставшиеся остановки проекта и вопрос о согласии.
    fn notices(&self, c: Theme, cx: &mut Context<Self>) -> gpui::Div {
        let said = self.error.iter().chain(&self.told).enumerate().map(|(i, why)| {
            named(div().id(("auto-said", i)), Role::Alert, why.clone()).text_color(c.youtx).child(why.clone())
        });
        let consent = self.consent.clone().map(|asked| {
            let project = self.project.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
            // Настройка из файла человека действует во всех проектах.
            let project = project.filter(|_| matches!(asked, write::Consent::Rules(..)));
            let why = asks::weakens(project.as_deref());
            let keep = Button::new("auto-keep", &self.shared, asks::KEEP).small().back(c.yout.opacity(0.12));
            let weaken = Button::new("auto-weaken", &self.shared, asks::WEAKEN).small().back(c.yout.opacity(0.12));
            let keep = keep.on_click(cx.listener(|this, _, _, cx| {
                this.consent = None;
                cx.notify();
            }));
            let weaken = weaken.on_click(cx.listener(move |this, _, _, cx| this.agree(asked.clone(), cx)));
            named(div().id("auto-consent"), Role::Alert, why.clone())
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .px(px(12.))
                .py(px(8.))
                .rounded(px(radius::BLOCK))
                .bg(c.you)
                .text_color(c.yout)
                .child(div().flex_1().min_w(px(200.)).child(why))
                .child(keep)
                .child(weaken)
        });
        let any = self.error.is_some() || !self.told.is_empty() || consent.is_some();
        div().flex().flex_col().gap(px(6.)).when(any, |d| d.pb(px(10.))).children(said).children(consent)
    }
}

impl Auto {
    /// Что сказать вместо вкладки, пока показывать нечего.
    fn missing(&self, c: Theme, cx: &mut Context<Self>) -> gpui::Div {
        let placed = self.shared.state.read(cx).automation().is_some();
        let missing = if placed { words::READING } else { words::NOTHING };
        let body = div().flex().flex_col();
        body.when(self.error.is_none(), |b| b.child(div().text_color(c.dim).child(missing)))
    }

    fn when_tab(&mut self, c: Theme, cx: &mut Context<Self>) -> gpui::Div {
        let body = div().flex().flex_col();
        if self.seen.is_none() {
            return self.missing(c, cx);
        }
        let beside = self.room >= BESIDE;
        let width = self.room - 28. - if beside { ASIDE + 14. } else { 0. };
        let table = self.when(c, width, cx).flex_1().min_w_0();
        let aside = self.aside(c).map(|a| if beside { a.w(px(ASIDE)).flex_none() } else { a.mt(px(16.)) });
        let both = div().flex().items_start().gap(px(14.)).when(!beside, |d| d.flex_col().items_stretch());
        body.child(both.child(table).children(aside))
    }
}

impl Render for Auto {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.shared.theme(window);
        let header = self.header(c, cx);
        let tab = self.shared.state.read(cx).auto_tab();
        let area = match tab {
            TAB_FIX => "auto-fix",
            TAB_TIME => "auto-time",
            TAB_LOG => "auto-log",
            _ => "auto",
        };
        // Поля у содержимого, а не у области прокрутки: полоса ложится в поле.
        let body = div().flex().flex_col().px(px(14.)).pt(px(12.)).pb(px(12.)).child(self.notices(c, cx));
        let body = body.child(match tab {
            TAB_FIX if self.seen.is_some() => self.fix(c, cx),
            TAB_FIX => self.missing(c, cx),
            TAB_TIME if self.seen.is_some() => {
                let week = self.week(c, cx);
                week.child(self.chores(c, window, cx))
            }
            TAB_TIME => self.missing(c, cx),
            TAB_LOG => self.log_view(c, self.room - 28., cx),
            _ => self.when_tab(c, cx),
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .pt_3()
            .child(header.px(px(14.)).pb(px(4.)))
            .child(div().flex_1().min_h_0().child(self.scroll.area(area, &c, body)))
    }
}

impl crate::parts::Part for Auto {}
