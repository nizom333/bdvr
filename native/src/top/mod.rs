//! Верх окна: заголовок с управлением очередью, переключатель видов и путь выбранной задачи.
mod header;

/// Заголовок экрана, что не очередь.
pub(crate) fn page(shared: &Shared, c: Theme, title: String, said: String, cx: &gpui::App) -> gpui::Div {
    header::page(shared, c, title, said, cx)
}

/// Шапка очереди на экране «Сессия»: инспектора там нет.
pub(crate) fn row(shared: &Shared, c: Theme, room: f32, cx: &gpui::App) -> gpui::Div {
    header::row(shared, c, room, false, cx)
}

/// Он же с переключателем посередине и без кнопки инспектора.
pub(crate) fn screen(
    shared: &Shared,
    c: Theme,
    title: String,
    said: String,
    middle: Segmented,
    under: bool,
    cx: &gpui::App,
) -> gpui::Div {
    header::screen(shared, c, title, said, middle, under, cx)
}

mod road;
mod status;
mod words;

pub(crate) use road::place_of;
pub(crate) use words::step as step_name;

use gpui::prelude::*;
use gpui::{Context, Window, div, px};

use crate::parts::{Button, Icon, Part, Segmented, Shared, Spot, icon};
use crate::state::{Pane, State};
use crate::theme::{Theme, radius};

pub struct Top {
    shared: Shared,
    /// Ширина середины окна без полей.
    room: f32,
}

impl Top {
    pub fn new(shared: Shared, cx: &mut Context<Self>) -> Self {
        cx.observe(&shared.state, |_, _, cx| cx.notify()).detach();
        Self { shared, room: 0. }
    }

    pub fn fit(&mut self, room: f32) {
        self.room = room;
    }

    /// Только те виды, что уже нарисованы.
    fn views(&self, cx: &mut Context<Self>) -> Segmented {
        let state = self.shared.state.read(cx);
        let panes = state.panes();
        let chosen = panes.iter().position(|p| *p == state.pane()).unwrap_or(0);
        let mut segments = Segmented::new("views", &self.shared, chosen);
        for pane in panes {
            let (words, glyph) = match pane {
                Pane::Scheme => (words::SCHEME, Icon::Scene),
                Pane::Kanban => (words::BOARD, Icon::Board),
                Pane::List => (words::LIST, Icon::List),
            };
            segments = segments.choice(words, Some(glyph));
        }
        let to = self.shared.state.clone();
        segments.on_pick(move |i, _, cx| {
            to.update(cx, |state, cx| {
                state.open(panes[i]);
                cx.notify();
            });
        })
    }

    /// Справа от видов: пустить показ пути, а идущий — листать и закончить.
    fn tour(&self, c: Theme, cx: &mut Context<Self>) -> Option<gpui::Div> {
        use crate::tour::words as say;
        let state = self.shared.state.read(cx);
        let Some(tour) = state.tour() else {
            let shared = self.shared.clone();
            let start = Button::new("tour", &self.shared, say::START)
                .icon(Icon::Play)
                .quiet()
                .on_click(move |_, _, cx| crate::tour::start(&shared, cx));
            return state.can_tour().then(|| div().child(start));
        };
        let (play, at, of) = (tour.play, tour.at, tour.steps.len());
        let live = state.view().is_some_and(|v| v.road.live.is_some());
        let act = |id: &'static str, glyph, name: &'static str, change: fn(&mut State, bool)| {
            let to = self.shared.state.clone();
            Button::new(id, &self.shared, "").icon(glyph).name(name).quiet().on_click(move |_, _, cx| {
                to.update(cx, |state, cx| {
                    change(state, play);
                    cx.notify();
                })
            })
        };
        let group = div()
            .flex()
            .rounded(px(radius::BUTTON))
            .bg(c.tile)
            .p(px(1.))
            .child(act("tour-back", Icon::Left, say::PREVIOUS, |s, _| s.tour_move(-1)).disabled(at == 0))
            .child(act(
                "tour-play",
                if play { Icon::Pause } else { Icon::Play },
                if play { say::PAUSE } else { say::PLAY },
                |s, play| s.tour_play(!play),
            ))
            .child(act("tour-next", Icon::Right, say::NEXT, |s, _| s.tour_move(1)).disabled(at + 1 == of));
        let to = self.shared.state.clone();
        let end = Button::new("tour-end", &self.shared, say::END).primary().on_click(move |_, _, cx| {
            to.update(cx, |state, cx| {
                state.end_tour();
                cx.notify();
            })
        });
        Some(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().text_color(c.dim).child(say::flow(live)))
                .child(div().text_color(c.dim).child(say::count(at, of)))
                .child(group)
                .child(end),
        )
    }
}

impl Part for Top {}

/// Отказ поручения из `State`: очередь говорит его под шапкой, остальные экраны — над собой.
pub(crate) fn refusal(why: &str, shared: &Shared, c: Theme) -> gpui::Div {
    let flow = shared.flow.clone();
    let watch = gpui::canvas(move |bounds, _, _| flow.mark("refused", bounds), |_, _, _, _| {});
    div()
        .relative()
        .child(watch.absolute().top_0().left_0().size_full())
        .flex()
        .items_center()
        .gap_2()
        .mt_2()
        .text_color(c.youtx)
        .child(icon(Icon::Warn, 14., c.youtx))
        .child(div().min_w_0().child(why.to_owned()))
}

impl Render for Top {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.shared.theme(window);
        let views = self.views(cx);
        let tour = self.tour(c, cx);
        let room = self.room;
        let header = header::row(&self.shared, c, room, true, cx);
        let state = self.shared.state.read(cx);
        let empty = state.empty();
        let refused = state.refused().map(|why| refusal(why, &self.shared, c));
        let banner = state.view().and_then(status::limit).map(|at| status::banner(at, c).mt_3());
        let shown = state.view().zip(state.path_row()).filter(|(_, row)| !empty && !row.steps.is_empty());
        let path = shown.map(|(view, row)| {
            let path = road::Path { view, row, shared: &self.shared, width: room };
            div()
                .flex()
                .flex_col()
                .child(div().relative().mt_2().child(path.render(window)).child(self.shared.places.mark(Spot::Road)))
                .child(status::line(view, row, state.card(), c, room).mt_2())
        });
        // У задачи без шагов пути нет, но место его остаётся: середина не прыгает при выборе.
        let others = (state.row().is_some() || state.land().is_some())
            && state.view().is_some_and(|v| v.queue.iter().any(|r| !r.steps.is_empty()));
        let hole = (path.is_none() && others).then(|| div().h(px(8. + road::HIGH + 8. + status::tall(room))));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .pt_3()
            .pb(px(10.))
            .px(px(14.))
            // Заголовок в образце кончается на 4 точки правее остального.
            .child(header.mr(px(-4.)))
            .children(refused)
            .children(banner)
            .when(!empty, |d| {
                let above = if state.view().and_then(status::limit).is_some() { 8. } else { 12. };
                d.child(div().flex().items_center().justify_between().mt(px(above)).child(views).children(tour))
            })
            .children(path)
            .children(hole)
    }
}
