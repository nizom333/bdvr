//! Терминал одной сессии: псевдотерминал, его картинка по ячейкам, клавиши и мышь.
use std::sync::Arc;

use bdvr::pane::picture::Line;
use bdvr_desk::act::Refusal;
use bdvr_desk::session::{Input, Terminals};
use gpui::prelude::*;
use gpui::{
    Bounds, ClipboardItem, Context, CursorStyle, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollEvent, Task, Window, canvas, div, fill, point, px, rgb, size,
};

use super::keys::{self, Clip};
use super::mail::Mail;
use super::select::{self, Cell};
use super::source::{Opened, Source};
use super::{cells, words};
use crate::theme::tty;

pub struct Terminal {
    focus: FocusHandle,
    terms: Arc<Terminals>,
    id: Option<u32>,
    /// Программа найдена и ждёт размера окна.
    opened: Option<Opened>,
    mail: Arc<Mail>,
    reading: Option<Task<()>>,
    lines: Vec<Line>,
    cursor: Option<(u16, u16)>,
    /// Сколько строк и столбцов помещается.
    want: Option<(u16, u16)>,
    cols: usize,
    /// Набранные строки: заново набираются только изменившиеся.
    shaped: Vec<Option<cells::Row>>,
    shapes: usize,
    /// Где строки нарисованы в последнем кадре: по ним мышь находит ячейку.
    tops: Vec<f32>,
    area: Bounds<Pixels>,
    cell: f32,
    anchor: Option<Cell>,
    selected: Option<(Cell, Cell)>,
    /// Недокрученное колесом, в строках.
    wheel: f32,
    ended: Option<String>,
    trouble: Option<String>,
    /// Во весь экран `Esc` возвращает список, а не идёт программе.
    pub(super) full: bool,
}

mod pointer;

impl Terminal {
    pub(super) fn new(session: String, source: Option<Arc<dyn Source>>, cx: &mut Context<Self>) -> Self {
        cx.on_release(|this, _| this.close()).detach();
        cx.on_app_quit(|this, _| {
            this.close();
            async {}
        })
        .detach();
        let found = cx.background_spawn(async move { source.map(|source| source.open(&session)) });
        cx.spawn(async move |this, cx| {
            let found = found.await;
            // Терминал уже закрыли — открывать нечего.
            let _ = this.update(cx, |this, cx| {
                match found {
                    Some(Ok(opened)) => this.opened = Some(opened),
                    Some(Err(why)) => this.trouble = Some(why),
                    None => this.trouble = Some(words::NO_PROJECT.into()),
                }
                this.start(cx);
                cx.notify();
            });
        })
        .detach();
        // Окно закрыли вместе с терминалом: программа кончается с ним.
        cx.on_release(|this, _| this.close()).detach();
        Self {
            focus: cx.focus_handle(),
            terms: Arc::default(),
            id: None,
            opened: None,
            mail: Arc::default(),
            reading: None,
            lines: Vec::new(),
            cursor: None,
            want: None,
            cols: 0,
            shaped: Vec::new(),
            shapes: 0,
            tops: Vec::new(),
            area: Bounds::default(),
            cell: 0.,
            anchor: None,
            selected: None,
            wheel: 0.,
            ended: None,
            trouble: None,
            full: false,
        }
    }

    pub fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    /// Строки картинки — для тестов.
    pub fn text(&self) -> Vec<String> {
        self.lines.iter().map(|line| cells::cells(line).concat()).collect()
    }

    /// Сколько раз набирали строку — для тестов.
    pub fn shapes(&self) -> usize {
        self.shapes
    }

    /// Где середина ячейки в окне — для тестов.
    pub fn spot(&self, row: usize, col: usize) -> Option<Point<Pixels>> {
        let top = *self.tops.get(row)?;
        Some(point(self.area.origin.x + px((col as f32 + 0.5) * self.cell), px(top + 3.)))
    }

    pub fn trouble(&self) -> Option<&str> {
        self.trouble.as_deref()
    }

    pub fn ended(&self) -> Option<&str> {
        self.ended.as_deref()
    }

    /// Возвращается, когда программа закончилась. Агента это не останавливает.
    pub(super) fn close(&mut self) {
        self.mail.close();
        self.reading = None;
        self.opened = None;
        self.terms.close_all();
        self.id = None;
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        let (Some(size), None) = (self.want, self.id) else { return };
        let Some(Opened { command, led }) = self.opened.take() else { return };
        let mail = Arc::clone(&self.mail);
        let send = move |frame| mail.send(frame);
        match self.terms.open("session", &command, size, led, || true, send) {
            Ok(id) => self.id = Some(id),
            Err(refusal) => self.trouble = Some(crate::words::refusal(&refusal)),
        }
        let mail = Arc::clone(&self.mail);
        self.reading = Some(cx.spawn(async move |this, cx| {
            loop {
                let frame = mail.next().await;
                if this.update(cx, |this, cx| this.apply(frame, cx)).is_err() {
                    return;
                }
            }
        }));
    }

    fn apply(&mut self, frame: bdvr_desk::session::Frame, cx: &mut Context<Self>) {
        let (rows, cols) = (usize::from(frame.rows), usize::from(frame.cols));
        if rows != self.lines.len() || cols != self.cols {
            (self.lines, self.shaped) = (vec![Line::new(); rows], (0..rows).map(|_| None).collect());
            (self.cols, self.selected) = (cols, None);
        }
        for (row, line) in frame.lines {
            let row = usize::from(row);
            // Под выделенным сменились строки — копировалось бы не то, что выделяли.
            if self.selected.map(select::ordered).is_some_and(|(a, b)| (a.0..=b.0).contains(&row)) {
                self.selected = None;
            }
            if let Some(at) = self.lines.get_mut(row) {
                (*at, self.shaped[row]) = (line, None);
            }
        }
        self.cursor = frame.cursor;
        if let Some(ended) = frame.ended {
            let last = ended.last.unwrap_or_else(|| words::code(ended.code));
            self.ended = Some(words::ended(&last));
        }
        cx.notify();
    }

    fn fit(&mut self, area: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.area = area;
        self.cell = cells::advance(window);
        let fits = |space: Pixels, step: f32| (f32::from(space) / step).max(0.) as u16;
        let want = (fits(area.size.height, cells::HIGH).max(2), fits(area.size.width, self.cell).max(20));
        if self.want == Some(want) {
            return;
        }
        self.want = Some(want);
        match self.id {
            Some(_) => self.input(Input::Resize { rows: want.0, cols: want.1 }, cx),
            None => self.start(cx),
        }
    }

    fn draw(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let heights = cells::heights(&self.lines, self.cursor, self.cols);
        let (area, cell) = (self.area, self.cell);
        let mut top = f32::from(area.origin.y);
        self.tops.clear();
        for (row, high) in heights.into_iter().enumerate() {
            let at = Bounds::new(point(area.origin.x, px(top)), size(area.size.width, px(high)));
            self.tops.push(top);
            top += high;
            if at.origin.y + at.size.height > area.origin.y + area.size.height + px(1.) {
                continue;
            }
            if self.shaped[row].is_none() {
                self.shaped[row] = Some(cells::shape(&self.lines[row], self.cols, cell, window));
                self.shapes += 1;
            }
            if let Some(shaped) = &self.shaped[row] {
                shaped.paint(at, cell, window, cx);
            }
            self.marks(row, at, window);
        }
        if let Some(id) = self.id {
            self.terms.drawn(id);
        }
    }

    pub(super) fn input(&mut self, input: Input, cx: &mut Context<Self>) {
        let Some(id) = self.id else { return };
        if let Err(refusal) = self.terms.input(id, input) {
            self.trouble = Some(crate::words::refusal(&refusal));
            cx.notify();
        }
    }

    /// Вставляет строку и жмёт `Enter`.
    /// Строка агенту: `Enter` — только когда она встала в поле ввода, иначе почему нет.
    pub(super) fn say(&mut self, text: String, cx: &mut Context<Self>) -> Task<Result<(), String>> {
        let (terms, id) = (Arc::clone(&self.terms), self.id);
        cx.background_spawn(async move {
            let id = id.ok_or(Refusal::Unsent);
            id.and_then(|id| terms.say(id, &text)).map_err(|e| crate::words::refusal(&e))
        })
    }

    fn key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let stroke = &event.keystroke;
        if let Some(clip) = keys::clipboard(stroke, self.selected.is_some()) {
            match clip {
                Clip::Copy => {
                    if let Some(ends) = self.selected {
                        cx.write_to_clipboard(ClipboardItem::new_string(select::text(&self.lines, ends)));
                    }
                }
                Clip::Paste => {
                    if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        self.input(Input::Paste { text }, cx);
                    }
                }
            }
            cx.stop_propagation();
            return;
        }
        if self.full && stroke.key == "escape" {
            return;
        }
        // Tab и Shift+Tab — агенту, поэтому из терминала уводит Ctrl+Tab: его берёт окно.
        if stroke.key == "tab" && stroke.modifiers.control {
            return;
        }
        if let Some(input) = keys::input(stroke) {
            self.selected = None;
            self.input(input, cx);
            cx.stop_propagation();
            cx.notify();
        }
    }
}

impl Render for Terminal {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (measure, paint) = (cx.entity(), cx.entity());
        let cells = canvas(
            move |area, window, cx| measure.update(cx, |t, cx| t.fit(area, window, cx)),
            move |_, (), window, cx| paint.update(cx, |t, cx| t.draw(window, cx)),
        );
        div()
            .id("terminal")
            .role(gpui::Role::Terminal)
            .aria_label(words::SCREEN)
            .track_focus(&self.focus)
            .size_full()
            .cursor(CursorStyle::IBeam)
            .on_key_down(cx.listener(|t, e, _, cx| t.key(e, cx)))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press))
            .on_mouse_move(cx.listener(Self::drag))
            .on_mouse_up(MouseButton::Left, cx.listener(|_, _: &MouseUpEvent, _, cx| cx.notify()))
            .on_scroll(cx.listener(Self::wheeled))
            .child(cells.size_full())
    }
}
