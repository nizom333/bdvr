//! Верх окна: заголовок с управлением очередью, переключатель видов и путь выбранной задачи.
mod header;
mod road;
mod status;
mod words;

use gpui::prelude::*;
use gpui::{Context, Window, div, px};

use crate::parts::{Icon, Part, Segmented, Shared, icon};
use crate::side;
use crate::state::Pane;
use crate::theme::Theme;

pub struct Top {
    shared: Shared,
}

impl Top {
    pub fn new(shared: Shared, cx: &mut Context<Self>) -> Self {
        cx.observe(&shared.state, |_, _, cx| cx.notify()).detach();
        Self { shared }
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

fn refusal(why: &str, c: Theme) -> gpui::Div {
    div()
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
        let wide = f32::from(window.viewport_size().width);
        let views = self.views(cx);
        // Колонки по бокам окна; у середины ещё по 14 точек полей.
        let hidden = self.shared.state.read(cx).inspector_hidden();
        let columns = if wide >= 1000. { side::WIDTH + 8. } else { 0. }
            + if wide >= 760. && !hidden { crate::inspector::WIDTH + 6. } else { 0. };
        let room = wide - columns - 28.;
        let header = header::row(&self.shared, c, wide, room, cx);
        let state = self.shared.state.read(cx);
        let refused = state.refused().map(|why| refusal(why, c));
        let banner = state.view().and_then(status::limit).map(|at| status::banner(at, c).mt_3());
        let shown = state.view().zip(state.row()).filter(|(_, row)| !row.steps.is_empty());
        let path = shown.map(|(view, row)| {
            let path = road::Path { view, row, shared: &self.shared, width: room };
            div()
                .flex()
                .flex_col()
                .child(path.render(window).mt_2())
                .child(status::line(view, row, state.card(), c).mt_2())
        });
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
            .child(
                div().flex().mt(px(if state.view().and_then(status::limit).is_some() { 8. } else { 12. })).child(views),
            )
            .children(path)
    }
}
