//! «Показать путь»: правая колонка показа и его ход по времени.
pub(crate) mod words;

use std::time::Duration;

use bdvr::view::StepName;
use gpui::prelude::*;
use gpui::{App, Context, Div, FontWeight, ScrollHandle, Task, Window, div, px};

use crate::parts::{Button, Icon, Scroll, Shared, icon, step_icon};
use crate::theme::{Theme, radius, size};
use crate::top;

/// Сколько показ стоит на шаге, пока идёт сам (образец, `docs/private/window/Main.dc.html`).
const STEP: Duration = Duration::from_millis(3400);

/// Пускает показ: при «Уменьшении движения» он стоит и листается только человеком.
pub(crate) fn start(shared: &Shared, cx: &mut App) {
    let play = !cx.reduce_motion();
    shared.state.update(cx, |state, cx| {
        state.start_tour(play);
        cx.notify();
    });
}

pub struct Tour {
    shared: Shared,
    scroll: Scroll,
    /// С какого шага отсчитывается следующий: задача, шаг и идёт ли.
    armed: Option<(String, usize)>,
    timer: Option<Task<()>>,
}

impl Tour {
    pub fn new(shared: Shared, cx: &mut Context<Self>) -> Self {
        cx.observe(&shared.state, |this: &mut Self, _, cx| {
            this.arm(cx);
            cx.notify();
        })
        .detach();
        Self { shared, scroll: Scroll::of(ScrollHandle::new()), armed: None, timer: None }
    }

    /// Новый шаг отсчитывается заново; свежий снимок очереди отсчёт не сбивает.
    fn arm(&mut self, cx: &mut Context<Self>) {
        let tour = self.shared.state.read(cx).tour().filter(|t| t.play);
        let on = tour.map(|t| (t.id.clone(), t.at));
        if on == self.armed {
            return;
        }
        self.armed = on;
        self.timer = self.armed.is_some().then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(STEP).await;
                // Окно закрыто — листать нечего.
                let _ = this.update(cx, |this, cx| {
                    this.shared.state.update(cx, |state, cx| {
                        state.tour_move(1);
                        cx.notify();
                    });
                });
            })
        });
    }

    fn body(&self, c: Theme, cx: &mut Context<Self>) -> Option<Div> {
        let state = self.shared.state.read(cx);
        let tour = state.tour()?;
        let view = state.view()?;
        let (step, at, of, stops) = (tour.name(), tour.at, tour.steps.len(), tour.stops());
        let live = view.road.live.as_deref();
        let (what, wrong) = words::tell(step, words::Told::of(view, stops));
        // Плитка цветом того, кто работает; остановку называют слова.
        let (color, back) = match step {
            StepName::Code | StepName::Review => (c.blue, c.bluet),
            _ => (c.btn, c.btnt),
        };
        let who = match step {
            StepName::Code if stops => words::YOU_AND_AGENT,
            _ if stops => words::YOU_AND_PROGRAM,
            StepName::Code => words::AGENT,
            StepName::Review => words::MODEL,
            _ => words::PROGRAM,
        };
        let (branch, place) = top::place_of(step, view);
        let row = |name: &'static str, mark: gpui::AnyElement, value: gpui::SharedString| {
            div()
                .flex()
                .items_center()
                .gap(px(7.))
                .child(div().w(px(32.)).flex_none().text_color(c.dim).child(name))
                .child(mark)
                .child(div().min_w_0().truncate().child(value))
        };
        let dot = div().size(px(8.)).flex_none().rounded(px(4.)).bg(color).into_any_element();
        let next = tour.steps.get(at + 1).map(|next| (words::next(top::step_name(*next, live.is_some())), *next));
        let state = self.shared.state.clone();
        let button = match next {
            Some((words, next)) => {
                Button::new("tour-on", &self.shared, words).icon(step_icon(next)).on_click(move |_, _, cx| {
                    state.update(cx, |state, cx| {
                        state.tour_move(1);
                        cx.notify();
                    })
                })
            }
            None => Button::new("tour-on", &self.shared, words::END).on_click(move |_, _, cx| {
                state.update(cx, |state, cx| {
                    state.end_tour();
                    cx.notify();
                })
            }),
        };
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(11.))
                .p(px(14.))
                .child(div().text_color(c.dim).child(words::head(live.is_some(), at, of)))
                .child(
                    div().size(px(60.)).flex().items_center().justify_center().rounded(px(17.)).bg(color).child(icon(
                        step_icon(step),
                        28.,
                        back,
                    )),
                )
                .child(
                    div()
                        .text_size(px(size::HERO))
                        .line_height(px(size::HERO_LINE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(top::step_name(step, live.is_some())),
                )
                .child(what)
                .child(row(words::WHO, dot, who.into()))
                .child(row(words::WHERE, icon(branch, 12., c.dim).into_any_element(), place))
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .p(px(10.))
                        .rounded(px(radius::BLOCK))
                        .bg(c.pop)
                        .shadow(c.shs())
                        .child(div().flex_none().pt(px(2.)).child(icon(Icon::Warn, 14., c.youtx)))
                        .child(div().min_w_0().child(wrong)),
                )
                .children(stops.then(|| div().text_color(c.youtx).child(words::STOPS)))
                .child(div().flex().child(button.primary().wide().large()))
                .child(div().text_color(c.dim).text_size(px(size::SMALL)).child(words::SHOW)),
        )
    }
}

impl Render for Tour {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.shared.theme(window);
        let Some(body) = self.body(c, cx) else { return div() };
        let panel = div()
            .id("tour-panel")
            .aria_label(words::PANEL)
            .relative()
            .size_full()
            .overflow_hidden()
            .rounded(px(radius::PANEL))
            .bg(c.side)
            .line_height(px(size::LINE))
            .child(self.scroll.area("tour", &c, body));
        div().size_full().pr(px(crate::inspector::MARGIN)).py(px(crate::inspector::MARGIN)).child(panel)
    }
}
