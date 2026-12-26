//! Заголовок шкалы: сколько раз позовут, когда вольётся и кнопки времени.
use gpui::prelude::*;
use gpui::{App, Context, FontWeight, div, px};

use super::{Timeline, words};
use crate::parts::{Button, Icon};
use crate::theme::{Theme, size};
use crate::words as say;

impl Timeline {
    /// Заголовок и строка под ним: сколько раз позовут и когда вольётся.
    pub fn heading(&self, cx: &App) -> (String, String) {
        let state = self.shared.state.read(cx);
        let (now, seen) = (state.real_now().as_second(), state.now().as_second());
        let Some(view) = state.real() else { return Default::default() };
        let (asks, later) = self.line.model.calls(seen);
        let [done, .., left] = view.progress.as_ref().map_or([0, 0, 0, 0, 1], |p| p.parts);
        let end = view.forecast.as_ref().and_then(|f| f.end).map(|e| e.on(state.real_now()).as_second());
        let finished = done > 0 && left == 0 && view.now.is_empty() && end.is_none();
        let first = later.first().map(|at| say::clock(*at));
        let title = words::head(asks, later.len(), first, view.forecast.is_some(), finished);
        let note = match (end, &view.forecast) {
            _ if state.seeing().is_some() => (if seen > now { words::FORECAST } else { words::BEFORE }).to_owned(),
            (_, None) if view.running || finished => String::new(),
            (_, None) => words::STOPPED.into(),
            (None, _) => (if view.paused { words::PAUSED } else { words::NO_DATE }).into(),
            (Some(end), _) => words::into(&view.road.base, &say::clock(end)),
        };
        (title, note)
    }

    /// Заголовок с кнопками времени.
    pub(super) fn title(&self, c: &Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (title, note) = self.heading(cx);
        let state = self.shared.state.read(cx);
        let (now, moved) = (state.real_now().as_second(), state.seeing().is_some());
        // Пускать есть что, пока впереди что-то нарисовано или смотрят прошлое.
        let ahead = self.line.model.far().is_some_and(|far| far > now);
        let playing = self.playing.is_some();
        let (entity, back) = (cx.entity(), cx.entity());
        let button =
            |id, words: &str, glyph| Button::new(id, &self.shared, words.to_owned()).icon(glyph).quiet().small();
        let play = (ahead || moved).then(|| {
            let (words, glyph) = if playing { (words::HALT, Icon::Pause) } else { (words::PLAY, Icon::Play) };
            button("time-play", words, glyph).on_click(move |_, _, cx| {
                entity.update(cx, |this, cx| match this.playing.is_some() {
                    true => this.halt(cx),
                    false => this.play(cx),
                })
            })
        });
        let back = moved.then(|| {
            button("time-back", words::BACK, Icon::Undo).on_click(move |_, _, cx| {
                back.update(cx, |this, cx| this.see(None, cx));
            })
        });
        let (pad, row, gap) = self.head();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .mt(px(pad))
            .h(px(row))
            .mb(px(gap))
            .child(div().flex_none().text_size(px(size::TITLE)).font_weight(FontWeight::SEMIBOLD).child(title))
            .child(div().flex_1().min_w_0().truncate().text_color(c.dim).child(note))
            .children(back)
            .children(play)
    }
}
