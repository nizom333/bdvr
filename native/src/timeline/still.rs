//! Шкала ещё не начатого: тот же прогноз, но стоит на месте и без кнопок времени.
use bdvr::view::View;
use gpui::prelude::*;
use gpui::{Div, FontWeight, canvas, div, px};
use jiff::Timestamp;

use super::draw::Shown;
use super::line::{AXIS, Line};
use super::words;
use crate::theme::{Theme, size};
use crate::words as say;

/// Заголовок прогноза и дорожки под ним; `None` — прогноза нет.
pub(crate) fn still(c: &Theme, view: &View, now: Timestamp) -> Option<Div> {
    let forecast = view.forecast.as_ref()?;
    // Не начатое идёт от своего первого часа, а не от «сейчас»: иначе назначенное на ночь было бы за краем.
    let from = forecast.places.iter().flatten().map(|span| span.from.on(now)).min().unwrap_or(now);
    let mut line = Line::default();
    line.show(view, from);
    line.starting(from.as_second());
    let (asks, later) = line.model.calls(from.as_second());
    let first = later.first().map(|at| say::clock(*at));
    let title = words::head(asks, later.len(), first, true, false);
    let note = forecast.end.map(|end| words::unless(&view.road.base, &say::clock(end.on(now).as_second())));
    let tall = line.low() + AXIS;
    let theme = *c;
    let from = from.as_second();
    let drawn = canvas(
        |_, _, _| {},
        move |area, (), window, cx| {
            let origin = (f32::from(area.origin.x), f32::from(area.origin.y));
            let extent = (f32::from(area.size.width), f32::from(area.size.height));
            let shown = Shown { now: from, at: None, forecast: false, quiet: true };
            line.paint((origin, extent), &theme, shown, window, cx);
        },
    )
    .w_full()
    .h(px(tall));
    let head = div()
        .flex()
        .items_baseline()
        .gap(px(10.))
        .h(px(24.))
        .whitespace_nowrap()
        .child(div().text_size(px(size::TITLE)).font_weight(FontWeight::SEMIBOLD).child(title))
        .children(note.map(|note| div().min_w_0().truncate().text_color(c.dim).child(note)));
    Some(div().flex().flex_col().flex_none().child(head).child(div().pt(px(22.)).child(drawn)))
}
