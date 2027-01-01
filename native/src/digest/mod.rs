//! «Итоги»: что сделано за ночь и неделю и что ждёт человека. Читается и делается в фоне.
mod acts;
mod aside;
mod night;
mod todo;
mod week;
pub(crate) mod words;

use bdvr_desk::digest::Night;
use gpui::prelude::*;
use gpui::{Context, EventEmitter, Role, ScrollHandle, Window, div, px};

use crate::parts::{Icon, Scroll, Segmented, Shared, named};
use crate::state::Room;
use crate::theme::{Theme, size};

/// Ширина правой колонки и с какой ширины комнаты она встаёт сбоку (1100 окна из макета без панели слева).
const ASIDE: f32 = 328.;
const BESIDE: f32 = 830.;

/// Открыть задачу там, где она есть: это делает окно.
pub struct Opened(pub String);

pub struct Summary {
    shared: Shared,
    scroll: Scroll,
    seen: Option<Night>,
    /// О какой вкладке прочитанное и спрошенное.
    week: bool,
    /// Комната на экране: вернувшись, смотрим заново.
    here: bool,
    project: Option<std::path::PathBuf>,
    /// Кто ждал человека в последнем снимке: сменились — читаем заново.
    waits: Vec<String>,
    /// Номер чтения: ответ на прежнее не нужен.
    asked: u64,
    error: Option<String>,
    doing: acts::Doing,
    all_merged: bool,
    saved: bool,
    /// Ширина середины окна.
    room: f32,
}

impl EventEmitter<Opened> for Summary {}

impl Summary {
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
            week: false,
            here: false,
            project: None,
            waits: Vec::new(),
            asked: 0,
            error: None,
            doing: Default::default(),
            all_merged: false,
            saved: false,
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
        let here = state.room() == Room::Digest;
        let week = state.digest_week();
        let project = state.place().map(|p| p.project.clone());
        let waits: Vec<String> = state.view().map_or_else(Vec::new, |view| {
            let rows = view.queue.iter().filter(|r| r.mark == bdvr::list::Mark::Yours).map(|r| r.id.clone());
            rows.chain(view.land.iter().filter(|l| !l.sent).map(|l| l.id.clone())).collect()
        });
        if project != self.project || week != self.week {
            (self.seen, self.error, self.doing, self.all_merged, self.saved) = Default::default();
            (self.project, self.week, self.here) = (project, week, false);
            self.asked += 1;
        }
        if !here {
            self.doing.leave();
            (self.error, self.saved) = (None, false);
        } else if !self.here || waits != self.waits {
            self.load(cx);
        }
        (self.here, self.waits) = (here, waits);
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.shared.state.read(cx).digester() else { return };
        self.asked += 1;
        let (asked, week) = (self.asked, self.week);
        let done = cx.background_spawn(async move { source.night(week) });
        cx.spawn(async move |this, cx| {
            let done = done.await;
            // Окно уже закрыто — показывать некому.
            let _ = this.update(cx, |this, cx| {
                if this.asked != asked {
                    return;
                }
                match done {
                    Ok(seen) => this.seen = Some(seen),
                    Err(why) => this.error = Some(why),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn header(&self, c: Theme, cx: &mut Context<Self>) -> gpui::Div {
        let state = self.shared.state.clone();
        let middle = Segmented::new("digest-tabs", &self.shared, usize::from(self.week))
            .choice(words::TAB_NIGHT, Some(Icon::Time))
            .choice(words::TAB_WEEK, Some(Icon::List))
            .on_pick(move |tab, _, cx| {
                state.update(cx, |state, cx| {
                    state.show_week(tab == 1);
                    cx.notify();
                })
            });
        let said = self.seen.as_ref().map_or_else(String::new, |seen| match self.week {
            true => words::week_of(seen.digest.since),
            false => words::night_of(seen.digest.since, seen.digest.until),
        });
        crate::top::screen(&self.shared, c, words::TITLE.into(), said, middle, false, cx)
    }

    fn body(&mut self, c: Theme, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let all = div().flex().flex_col().px(px(14.)).pt(px(12.)).pb(px(12.));
        let all = all.children(self.error.clone().map(|why| {
            named(div().id("digest-error"), Role::Alert, why.clone()).pb(px(8.)).text_color(c.youtx).child(why)
        }));
        let Some(seen) = self.seen.take() else {
            let placed = self.shared.state.read(cx).digester().is_some();
            let missing = if placed { words::READING } else { words::NOTHING };
            return all.when(self.error.is_none(), |d| d.child(div().text_color(c.dim).child(missing)));
        };
        let beside = self.room >= BESIDE;
        let width = self.room - 28. - if beside { ASIDE + 14. } else { 0. };
        let main = match self.week {
            true => self.week_view(c, &seen, cx),
            false => self.night_view(c, &seen, width, window, cx),
        };
        let aside = self.aside(c, &seen, cx);
        let aside = if beside { aside.w(px(ASIDE)).flex_none() } else { aside.mt(px(16.)) };
        let both = div().flex().items_start().gap(px(14.)).when(!beside, |d| d.flex_col().items_stretch());
        self.seen = Some(seen);
        all.child(both.child(main.flex_1().min_w_0()).child(aside))
    }
}

/// Крупная фраза вверху и что под ней.
fn lead(c: Theme, head: String, said: Option<String>) -> gpui::Div {
    let title = named(div().id("digest-head"), Role::Heading, head.clone())
        .text_size(px(22.))
        .line_height(px(27.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(head);
    let said = said.map(|said| {
        let line = named(div().id("digest-said"), Role::Label, said.clone());
        line.pt(px(4.)).text_size(px(size::FONT)).text_color(c.dim).child(said)
    });
    div().flex().flex_col().pb(px(12.)).child(title).children(said)
}

impl Render for Summary {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.shared.theme(window);
        let header = self.header(c, cx);
        let body = self.body(c, window, cx);
        div()
            .size_full()
            .flex()
            .flex_col()
            .pt_3()
            .child(header.px(px(14.)).pb(px(4.)))
            .child(div().flex_1().min_h_0().child(self.scroll.area("digest", &c, body)))
    }
}

impl crate::parts::Part for Summary {}
