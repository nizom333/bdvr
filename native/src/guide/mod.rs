//! «Где что находится»: по очереди подсвечивает настоящие места окна и говорит, что там.
pub(crate) mod words;

use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Keystroke, Pixels, Role, Window, canvas, div, px};

use crate::parts::{Button, Icon, Shared, Spot, named};
use crate::theme::{Theme, size};

/// Порядок обхода.
const ORDER: [Spot; 12] = [
    Spot::NewTask,
    Spot::Nav,
    Spot::Now,
    Spot::Next,
    Spot::Limit,
    Spot::Settings,
    Spot::Call,
    Spot::Road,
    Spot::Middle,
    Spot::Timeline,
    Spot::Inspector,
    Spot::Find,
];
/// Размеры карточки и отступы — по образцу `Guide`.
const WIDE: f32 = 316.;
/// Высота самой длинной карточки: по ней выбирают сторону.
const TALL: f32 = 184.;
const PAD: f32 = 6.;
const GAP: f32 = 14.;
const RING: f32 = 15.;
/// Затемнение с образца `Guide`, одно в обеих темах.
const SHADE: u32 = 0x14161c8c;

pub struct Guide {
    shared: Shared,
    /// Место, о котором рассказывают; `None` — обход закрыт.
    at: Option<Spot>,
}

impl Guide {
    pub fn new(shared: Shared) -> Self {
        Self { shared, at: None }
    }

    pub fn is_open(&self) -> bool {
        self.at.is_some()
    }

    pub fn at(&self) -> Option<Spot> {
        self.at
    }

    pub fn open(&mut self, cx: &mut Context<Self>) {
        self.at = Some(ORDER[0]);
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.at = None;
        cx.notify();
    }

    /// Места, что сейчас на экране.
    pub fn there(&self) -> Vec<Spot> {
        ORDER.into_iter().filter(|s| self.shared.places.last(*s).is_some()).collect()
    }

    /// Которое из них показано: пропавшее с экрана заменяет следующее за ним.
    fn current(&self, there: &[Spot]) -> Option<usize> {
        let order = |spot| ORDER.iter().position(|s| *s == spot);
        let at = order(self.at?)?;
        there.iter().position(|s| order(*s) >= Some(at)).or_else(|| there.len().checked_sub(1))
    }

    /// Вперёд или назад; дальше последнего — конец обхода.
    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let there = self.there();
        let Some(i) = self.current(&there) else { return self.close(cx) };
        let to = if forward { there.get(i + 1) } else { there.get(i.saturating_sub(1)) };
        self.at = to.copied();
        cx.notify();
    }

    /// Пока обход открыт, клавиши его: остальные проглатываются.
    pub fn key(&mut self, key: &Keystroke, cx: &mut Context<Self>) {
        match key.key.as_str() {
            "right" | "down" | "enter" | "space" => self.step(true, cx),
            "left" | "up" => self.step(false, cx),
            "escape" => self.close(cx),
            _ => {}
        }
    }

    fn card(&self, c: Theme, spot: Spot, at: usize, of: usize, cx: &mut Context<Self>) -> Div {
        let shortcut = |id: &str| {
            let stroke = crate::commands::find(id).and_then(|command| command.stroke(cx));
            stroke.map(|k| crate::keys::words::keys(&k, cfg!(target_os = "macos"))).unwrap_or_default()
        };
        let (new_task, find, settings) = (shortcut("new"), shortcut("find"), shortcut("settings"));
        let about = words::About {
            new_task: &new_task,
            find: &find,
            settings: &settings,
            rooms: self.shared.state.read(cx).rooms(),
        };
        let (title, text) = words::step(spot, &about);
        let close = cx.listener(|this, _, _, cx| this.close(cx));
        let next = cx.listener(|this, _, _, cx| this.step(true, cx));
        let last = at + 1 == of;
        div()
            .absolute()
            .w(px(WIDE))
            .flex()
            .flex_col()
            .gap(px(5.))
            .p(px(18.))
            .pt(px(12.))
            .pb(px(14.))
            .rounded(px(16.))
            .bg(c.menu)
            .shadow(c.sh())
            .occlude()
            .line_height(px(size::LINE))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_color(c.dim).child(words::count(at, of)))
                    .child(
                        Button::new("guide-close", &self.shared, "")
                            .icon(Icon::X)
                            .name(words::CLOSE)
                            .quiet()
                            .on_click(close),
                    ),
            )
            .child(div().text_size(px(17.)).line_height(px(22.)).font_weight(FontWeight::SEMIBOLD).child(title))
            .child(named(div().id("guide-said"), Role::Label, text.clone()).child(text))
            .child(
                div().flex().justify_end().mt(px(8.)).child(
                    Button::new("guide-next", &self.shared, if last { words::DONE } else { words::NEXT })
                        .primary()
                        .on_click(next),
                ),
            )
    }
}

/// Куда встать карточке: справа от места, слева, под ним, над ним, а негде — в правый нижний угол.
fn beside(spot: (f32, f32, f32, f32), window: (f32, f32)) -> (f32, f32) {
    let (left, top, right, bottom) = spot;
    let (wide, tall) = window;
    let level = top.min(tall - TALL - PAD).max(PAD);
    let under = left.min(wide - WIDE - PAD).max(PAD);
    if right + GAP + WIDE <= wide {
        (right + GAP, level)
    } else if left - GAP - WIDE >= 0. {
        (left - GAP - WIDE, level)
    } else if bottom + GAP + TALL <= tall {
        (under, bottom + GAP)
    } else if top - GAP - TALL >= 0. {
        (under, top - GAP - TALL)
    } else {
        (wide - WIDE - PAD, tall - TALL - PAD)
    }
}

impl Render for Guide {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.at.is_none() {
            return div();
        }
        let c = self.shared.theme(window);
        // После всех частей: их места уже записаны, и разошедшееся с прошлым кадром рисуется ещё раз.
        let places = self.shared.places.clone();
        let again = canvas(
            move |_, window, cx| {
                if places.moved() {
                    window.defer(cx, |window, _| window.refresh());
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let cover = div().absolute().top_0().left_0().size_full().occlude().child(again);
        let there = self.there();
        let Some(at) = self.current(&there) else { return cover };
        let spot = there[at];
        let Some(area) = self.shared.places.last(spot) else { return cover };
        let px_of = |p: Pixels| f32::from(p);
        let view = window.viewport_size();
        let (wide, tall) = (px_of(view.width), px_of(view.height));
        let left = (px_of(area.origin.x) - PAD).max(0.);
        let top = (px_of(area.origin.y) - PAD).max(0.);
        let right = (px_of(area.right()) + PAD).min(wide);
        let bottom = (px_of(area.bottom()) + PAD).min(tall);
        // Темнит всё кроме самого места: у рамки толстые края, а внутри пусто.
        let edge = wide.max(tall);
        let shade = div()
            .absolute()
            .left(px(left - edge))
            .top(px(top - edge))
            .w(px(right - left + 2. * edge))
            .h(px(bottom - top + 2. * edge))
            .rounded(px(edge + RING))
            .border(px(edge))
            .border_color(gpui::rgba(SHADE));
        let ring = div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(right - left))
            .h(px(bottom - top))
            .rounded(px(RING))
            .border(px(3.))
            .border_color(gpui::white());
        let (x, y) = beside((left, top, right, bottom), (wide, tall));
        cover.child(shade).child(ring).child(self.card(c, spot, at, there.len(), cx).left(px(x)).top(px(y)))
    }
}
