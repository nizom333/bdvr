//! Как поле рисуется: перенос строк, выделение, курсор и где какая буква.
use std::ops::Range;

use gpui::{
    App, AvailableSpace, Bounds, ContentMask, DispatchPhase, Element, ElementId, ElementInputHandler, Entity,
    GlobalElementId, Hsla, InspectorElementId, LayoutId, MouseMoveEvent, Pixels, Point, SharedString, Style, TextAlign,
    TextRun, TextStyle, UnderlineStyle, Window, WrappedLine, fill, point, px, relative, size,
};

use super::{Input, edit};

const CARET: f32 = 1.5;

/// Кегль и высота строки поля.
type Metrics = (Pixels, Pixels);

fn metrics(window: &Window) -> Metrics {
    (window.text_style().font_size.to_pixels(window.rem_size()), window.line_height())
}

/// Строка на экране: кусок текста между переносами.
struct Row {
    bytes: Range<usize>,
    /// Абзац, его начало в тексте и где в нём (без переносов) начинается строка.
    line: usize,
    start: usize,
    x: Pixels,
    /// Последняя в абзаце: курсор может стоять за её концом.
    last: bool,
}

/// Разложенный текст и где он нарисован.
pub struct Laid {
    pub text: String,
    lines: Vec<WrappedLine>,
    rows: Vec<Row>,
    pub line: Pixels,
    /// Видимое место под текст и точка, где начало текста с учётом прокрутки.
    pub bounds: Bounds<Pixels>,
    pub origin: Point<Pixels>,
}

impl Laid {
    fn shape(text: &str, runs: &[TextRun], wrap: Option<Pixels>, (font, line): Metrics, window: &Window) -> Self {
        let shared: SharedString = text.to_owned().into();
        let lines = window.text_system().shape_text(shared, font, runs, wrap, None).map(|l| l.into_vec());
        let lines = lines.unwrap_or_default();
        let mut rows = Vec::new();
        let mut start = 0;
        for (i, line) in lines.iter().enumerate() {
            let breaks =
                line.wrap_boundaries.iter().map(|b| line.unwrapped_layout.runs[b.run_ix].glyphs[b.glyph_ix].index);
            let mut from = 0;
            for to in breaks.chain([line.len()]) {
                let x = line.unwrapped_layout.x_for_index(from);
                rows.push(Row { bytes: start + from..start + to, line: i, start, x, last: to == line.len() });
                from = to;
            }
            start += line.len() + 1;
        }
        Self { text: text.to_owned(), lines, rows, line, bounds: Bounds::default(), origin: Point::default() }
    }

    pub fn height(&self) -> Pixels {
        self.line * self.rows.len().max(1) as f32
    }

    /// Номер строки с байтом `at`: на переносе — следующая.
    fn row_of(&self, at: usize) -> usize {
        self.rows.iter().rposition(|r| r.bytes.start <= at).unwrap_or(0)
    }

    /// Где в строке может встать курсор.
    fn end(&self, row: &Row) -> usize {
        if row.last { row.bytes.end } else { edit::left(&self.text, row.bytes.end) }
    }

    /// Начало и конец строки, где байт `at`.
    pub fn row(&self, at: usize) -> Range<usize> {
        self.rows.get(self.row_of(at)).map_or(0..0, |r| r.bytes.start..self.end(r))
    }

    fn x(&self, row: &Row, at: usize) -> Pixels {
        self.lines[row.line].unwrapped_layout.x_for_index(at - row.start) - row.x
    }

    /// Левый верхний угол курсора перед байтом `at`, от начала текста.
    pub fn position(&self, at: usize) -> Point<Pixels> {
        let i = self.row_of(at);
        let x = self.rows.get(i).map_or(px(0.), |r| self.x(r, at));
        point(x, self.line * i as f32)
    }

    /// Ближайшее место курсора к точке от начала текста.
    pub fn index(&self, at: Point<Pixels>) -> usize {
        let i = ((at.y / self.line).floor().max(0.) as usize).min(self.rows.len().saturating_sub(1));
        let Some(row) = self.rows.get(i) else { return 0 };
        let near = row.start + self.lines[row.line].unwrapped_layout.closest_index_for_x(at.x + row.x);
        edit::snap(&self.text, near.clamp(row.bytes.start, self.end(row)))
    }

    /// То же для точки окна.
    pub fn at(&self, on: Point<Pixels>) -> usize {
        self.index(point(on.x - self.origin.x, on.y - self.origin.y))
    }

    /// Прямоугольники выделения, по одному на строку.
    fn marks(&self, sel: &Range<usize>) -> Vec<Bounds<Pixels>> {
        let mut all = Vec::new();
        for (i, row) in self.rows.iter().enumerate() {
            let (from, to) = (sel.start.max(row.bytes.start), sel.end.min(row.bytes.end));
            // Выделенный перенос абзаца виден узким хвостом.
            let tail = row.last && sel.start <= row.bytes.end && sel.end > row.bytes.end;
            if from < to || tail {
                let left = self.x(row, from.min(row.bytes.end));
                let right = self.x(row, to.max(from).min(row.bytes.end)) + if tail { px(5.) } else { px(0.) };
                let at = point(self.origin.x + left, self.origin.y + self.line * i as f32);
                all.push(Bounds::new(at, size(right - left, self.line)));
            }
        }
        all
    }
}

pub struct Field {
    pub input: Entity<Input>,
    pub placeholder: Hsla,
    pub caret: Hsla,
}

/// Куски текста для рисования: составляемое подчёркнуто.
fn runs(len: usize, marked: Option<&Range<usize>>, style: &TextStyle) -> Vec<TextRun> {
    let color = style.color;
    let run = TextRun { len, font: style.font(), color, background_color: None, underline: None, strikethrough: None };
    let Some(marked) = marked else { return vec![run] };
    let under = UnderlineStyle { color: Some(color), thickness: px(1.), wavy: false };
    vec![
        TextRun { len: marked.start, ..run.clone() },
        TextRun { len: marked.len(), underline: Some(under), ..run.clone() },
        TextRun { len: len - marked.end, ..run },
    ]
}

impl Element for Field {
    type RequestLayoutState = ();
    type PrepaintState = (Option<Laid>, Option<Laid>);

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let input = self.input.read(cx);
        let (text, rows) = (input.text.clone(), input.rows);
        let style = Style { size: size(relative(1.).into(), gpui::Length::Auto), ..Style::default() };
        let text_style = window.text_style();
        let measure = metrics(window);
        let id = window.request_measured_layout(style, move |known, room, window, _| {
            let width = known.width.unwrap_or(match room.width {
                AvailableSpace::Definite(width) => width,
                _ => px(200.),
            });
            let tall = match rows {
                None => 1,
                Some((least, most)) => {
                    let runs = runs(text.len(), None, &text_style);
                    let laid = Laid::shape(&text, &runs, Some(width - px(CARET)), measure, window);
                    laid.rows.len().clamp(least, most)
                }
            };
            size(width, measure.1 * tall as f32)
        });
        (id, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let (style, measure) = (window.text_style(), metrics(window));
        let input = self.input.read(cx);
        let (text, hint) = (input.text.clone(), input.placeholder.clone());
        let (marked, many, cursor) = (input.marked.clone(), input.rows.is_some(), input.cursor());
        let (mut scroll, follow) = (input.scroll, input.follow);
        let wrap = many.then(|| bounds.size.width - px(CARET));
        let mut laid = Laid::shape(&text, &runs(text.len(), marked.as_ref(), &style), wrap, measure, window);
        // Курсор остаётся на виду, а после удаления пустого хвоста не остаётся.
        let at = laid.position(cursor);
        let width = if many { px(0.) } else { laid.lines.first().map_or(px(0.), |l| l.unwrapped_layout.width) };
        if follow {
            scroll.x = scroll.x.clamp((at.x + px(CARET) - bounds.size.width).max(px(0.)), at.x.max(px(0.)));
            scroll.y = scroll.y.clamp((at.y + laid.line - bounds.size.height).max(px(0.)), at.y);
        }
        scroll.x = scroll.x.min((width + px(CARET) - bounds.size.width).max(px(0.)));
        scroll.y = scroll.y.min((laid.height() - bounds.size.height).max(px(0.)));
        if !many {
            scroll.y = px(0.);
        }
        (laid.bounds, laid.origin) = (bounds, point(bounds.origin.x - scroll.x, bounds.origin.y - scroll.y));
        self.input.update(cx, |input, _| input.scroll = scroll);
        let hint = (text.is_empty() && !hint.is_empty()).then(|| {
            let runs = runs(hint.len(), None, &TextStyle { color: self.placeholder, ..style.clone() });
            Laid::shape(&hint, &runs, wrap, measure, window)
        });
        (Some(laid), hint)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        state: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(laid) = state.0.take() else { return };
        let input = self.input.read(cx);
        let (focus, sel, cursor, selecting) = (input.focus.clone(), input.sel.clone(), input.cursor(), input.selecting);
        window.handle_input(&focus, ElementInputHandler::new(bounds, self.input.clone()), cx);
        if selecting {
            let input = self.input.clone();
            // Тянуть можно и за краем поля.
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble && e.pressed_button.is_some() {
                    input.update(cx, |input, cx| input.drag(e.position, window, cx));
                }
            });
        }
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for mark in laid.marks(&sel) {
                window.paint_quad(fill(mark, self.caret.opacity(0.25)));
            }
            let shown = state.1.as_ref().unwrap_or(&laid);
            let mut top = laid.origin;
            for line in &shown.lines {
                // Буквы не нарисовались — рисовать всё равно нечем.
                let _ = line.paint(top, laid.line, TextAlign::Left, None, window, cx);
                top.y += laid.line * (line.wrap_boundaries.len() + 1) as f32;
            }
            if focus.is_focused(window) && sel.is_empty() {
                let at = laid.position(cursor);
                let origin = point(laid.origin.x + at.x, laid.origin.y + at.y + px(1.));
                window.paint_quad(fill(Bounds::new(origin, size(px(CARET), laid.line - px(2.))), self.caret));
            }
        });
        self.input.update(cx, |input, _| input.laid = Some(laid));
    }
}
