//! Рисование дорожек, часов и черты показанного времени.
use gpui::{App, BorderStyle, Bounds, ContentMask, Hsla, Window, px, quad, size};

use super::line::{AXIS, BAR, Line, NAMES, ROW};
use super::model::{Bar, Kind};
use super::words;
use crate::parts::draw::{self, line, plate, put, text};
use crate::parts::{Icon, paint_icon};
use crate::scheme::Point;
use crate::theme::Theme;
use crate::words as say;

/// Что показать кроме самих отрезков.
pub struct Shown {
    /// Настоящее и показанный момент: второй — пока пущено время.
    pub now: i64,
    pub at: Option<i64>,
    pub forecast: bool,
    /// Черта без слова: она не «сейчас».
    pub quiet: bool,
}

fn frame(window: &mut Window, (x, y): Point, (w, h): Point, back: Hsla, edge: Hsla) {
    let bounds = Bounds { origin: draw::at((x, y)), size: size(px(w), px(h)) };
    window.paint_quad(quad(bounds, px(3.), back, px(1.5), edge, BorderStyle::Solid));
}

fn masked(window: &mut Window, (x, y): Point, (w, h): Point, paint: impl FnOnce(&mut Window)) {
    let bounds = Bounds { origin: draw::at((x, y)), size: size(px(w), px(h)) };
    window.with_content_mask(Some(ContentMask { bounds }), paint);
}

/// Яркий — прошлое, бледный — прогноз: заливка и цвет надписи.
fn colors(kind: Kind, ahead: bool, c: &Theme) -> (Hsla, Hsla) {
    match (kind, ahead) {
        (Kind::Agent, false) => (c.blue, c.bluet),
        (Kind::Agent, true) => (c.blue_ahead, c.bluetx),
        (Kind::Program, false) => (c.btn, c.btnt),
        (Kind::Program, true) => (c.ink_ahead, c.ink),
        (Kind::Limit, _) => (c.bluesoft, c.bluetx),
        (Kind::Sleep, _) => (c.hl2, c.dim),
        (Kind::You, false) => (c.you, c.yout),
        (Kind::You, true) | (Kind::Mine, _) => (c.yousoft, c.youtx),
    }
}

/// Лимит штрихом.
fn hatch(window: &mut Window, at: Point, (w, h): Point, c: &Theme) {
    frame(window, at, (w, h), c.bluesoft, c.blue.opacity(0.4));
    masked(window, at, (w, h), |window| {
        let mut x = at.0 - h;
        while x < at.0 + w {
            line(window, &[(x, at.1 + h), (x + h, at.1)], 3., c.blue.opacity(0.25), None);
            x += 11.;
        }
    });
}

/// `seen` — черта показанного времени, в тех же точках, что и отрезок.
fn bar(window: &mut Window, (l, y): Point, (w, h): Point, bar: &Bar, seen: f32, c: &Theme) {
    if bar.kind == Kind::Limit {
        return hatch(window, (l, y), (w, h), c);
    }
    let past = (seen - l).clamp(0., w);
    let (pale, _) = colors(bar.kind, past < w || bar.kind == Kind::Mine, c);
    let (bright, _) = colors(bar.kind, bar.kind == Kind::Mine, c);
    plate(window, (l, y), (w, h), 3., pale);
    if past >= 1. {
        masked(window, (l, y), (past, h), |window| plate(window, (l, y), (w, h), 3., bright));
    }
    if bar.kind == Kind::Mine || (bar.kind == Kind::You && past < w) {
        frame(window, (l, y), (w, h), gpui::transparent_black(), c.you);
    }
}

impl Line {
    fn label(&self, bar: &Bar) -> Vec<String> {
        let number = bar.task.as_deref().map(|id| self.number(id).to_owned());
        match (bar.kind, bar.stage) {
            (Kind::Limit, _) => number.map(|n| vec![words::until(&n, &say::clock(bar.to)), n]).unwrap_or_default(),
            (_, Some(stage)) if !bar.kind.yours() => vec![words::stage(stage).to_owned()],
            (Kind::Program | Kind::Sleep, _) => Vec::new(),
            _ => number.into_iter().collect(),
        }
    }

    pub fn paint(&self, (origin, size): (Point, Point), c: &Theme, shown: Shown, window: &mut Window, cx: &mut App) {
        let width = size.0;
        let seen = shown.at.unwrap_or(shown.now);
        let edge = origin.0 + self.x(seen as f64, width);
        let (rows, _) = self.stacked();
        let (tall, one, pitch) = self.you_rows();
        let track = (origin.0 + NAMES, width - NAMES);
        for (i, lane) in self.lanes().iter().enumerate() {
            let y = origin.1 + Line::top(i);
            let you = self.is_you(i);
            let name = if you { words::YOU.to_owned() } else { words::place(i + 1) };
            let (glyph, ink) = if you { (Icon::User, c.ink) } else { (Icon::Robot, c.dim) };
            paint_icon(window, glyph, (origin.0 + 6.5, y + 13.), (13. / 24., 0.), (0., 13. / 24.), ink, cx);
            let name = text(window, name, 11.5, you, ink);
            put(&name, (origin.0 + 19., y + 4.), 18., window, cx);
            let high = if you { tall } else { BAR };
            plate(window, (track.0, y), (track.1, high), 4., c.wash);
            masked(window, (track.0, y - 1.), (track.1, high + 2.), |window| {
                for (j, b) in lane.iter().enumerate() {
                    let (l, r) = (self.x(b.from as f64, width), self.x(b.to as f64, width));
                    if r < NAMES || l > width {
                        continue;
                    }
                    let (top, h) = if you { (y + rows[j] as f32 * pitch, one) } else { (y, BAR) };
                    let (l, w) = (origin.0 + l, (r - l - 1.).max(2.));
                    bar(window, (l, top), (w, h), b, edge, c);
                    if self.hovered(width, b, i) {
                        plate(window, (l, top), (w, h), 3., c.win.opacity(0.14));
                    }
                    // Яркой части мало для надписи — она встаёт в бледную.
                    let past = edge - l;
                    let right = past < w && past < 12.;
                    let (_, ink) = colors(b.kind, past < 12. || b.kind == Kind::Mine, c);
                    let from = l.max(track.0) + 5.;
                    let from = if right && past > 0. { from.max(edge + 5.) } else { from };
                    let small = h < BAR;
                    let fits = self.label(b).into_iter().find_map(|word| {
                        let word = text(window, word, if small { 10.5 } else { 11.5 }, false, ink);
                        (from + f32::from(word.width()) + 2. <= l + w).then_some(word)
                    });
                    if let Some(word) = fits {
                        put(&word, (from, top), h, window, cx);
                    }
                }
            });
        }
        let low = origin.1 + self.low();
        if !self.compact {
            self.axis(origin, width, low, c, window, cx);
        }
        self.now_line(origin, width, low, &shown, c, window, cx);
        if let Some(p) = self.pointer.filter(|p| p.0 > NAMES && p.1 >= 0.) {
            let x = origin.0 + p.0;
            line(window, &[(x, origin.1 - 2.), (x, low)], 1., c.dim, Some([2., 3.]));
        }
    }

    fn hovered(&self, width: f32, bar: &Bar, lane: usize) -> bool {
        self.pointer.and_then(|p| self.find(width, p)).is_some_and(|(i, found)| i == lane && std::ptr::eq(found, bar))
    }

    fn axis(&self, origin: Point, width: f32, y: f32, c: &Theme, window: &mut Window, cx: &mut App) {
        let (from, to) = self.span();
        let room = f64::from(((width - NAMES) / 70.).max(1.));
        let every = [60., 120., 300., 600., 900., 1800., 3600., 7200., 14400., 43200., 86400.]
            .into_iter()
            .find(|s| (to - from) / s <= room)
            .unwrap_or(172_800.);
        let mut at = (from / every).ceil() * every;
        while at < to {
            let x = self.x(at, width);
            if x < NAMES + (width - NAMES) * 0.97 {
                line(window, &[(origin.0 + x + 0.5, y + 3.), (origin.0 + x + 0.5, y + 21.)], 1., c.line, None);
                let word = text(window, say::clock(at as i64), 11., false, c.dim);
                put(&word, (origin.0 + x + 5., y + 3.), 18., window, cx);
            }
            at += every;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn now_line(
        &self,
        origin: Point,
        width: f32,
        low: f32,
        shown: &Shown,
        c: &Theme,
        window: &mut Window,
        cx: &mut App,
    ) {
        let x = self.x(shown.at.unwrap_or(shown.now) as f64, width);
        if !(NAMES..=width).contains(&x) {
            return;
        }
        let x = origin.0 + x;
        let bottom = low + if self.compact { 0. } else { AXIS };
        let dash = shown.at.map(|_| [4., 3.]);
        line(window, &[(x, origin.1 - 4.), (x, bottom)], 2., c.ink, dash);
        if shown.quiet {
            return;
        }
        let words = match shown.at {
            Some(at) => words::seen(&say::clock(at), at > shown.now),
            None => words::NOW.into(),
        };
        let word = text(window, words, 11., true, c.btnt);
        let w = f32::from(word.width()) + 10.;
        let end = (x - origin.0 - NAMES) / (width - NAMES) > 0.8;
        let left = if end { x + 1. - w } else { x - 1. };
        plate(window, (left, origin.1 - ROW + 8.), (w, 16.), 4., c.btn);
        put(&word, (left + 5., origin.1 - ROW + 8.), 16., window, cx);
        if shown.at.is_none() && shown.forecast && !end {
            let hint = text(window, words::AHEAD, 11., false, c.dim);
            put(&hint, (left + w + 7., origin.1 - ROW + 8.), 16., window, cx);
        }
    }
}
