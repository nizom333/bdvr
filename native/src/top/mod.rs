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
    cx: &gpui::App,
) -> gpui::Div {
    header::screen(shared, c, title, said, middle, cx)
}

mod road;
mod status;
mod words;

use gpui::prelude::*;
use gpui::{Context, Window, div, px};

use crate::parts::{Icon, Part, Segmented, Shared, icon};
use crate::state::Pane;
use crate::theme::Theme;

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
                .child(path.render(window).mt_2())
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
                d.child(div().flex().mt(px(above)).child(views))
            })
            .children(path)
            .children(hole)
    }
}
