//! «Список»: у каждой задачи её шаги в строке, и видно, где она остановится.
mod epic;
mod heads;
mod menu;
mod rails;
mod row;
mod search;
mod tile;
pub(crate) mod words;

use std::collections::HashMap;
use std::ops::Range;

use bdvr::view::{Row, View};
use gpui::prelude::*;
use gpui::{
    AnyElement, Context, EventEmitter, Keystroke, MouseButton, MouseDownEvent, ScrollStrategy, SharedString,
    UniformListScrollHandle, Window, div, px, uniform_list,
};

pub(crate) use self::epic::column;
pub(crate) use self::heads::heads;
pub use self::row::Widths;
pub(crate) use self::row::{GAP, HIGH, Line, said};
use self::search::Search;
use crate::parts::motion::{E, MOVE, Tween};
use crate::parts::slot::{Memory, Slot};
use crate::parts::{Button, Icon, Part, Scroll, Shared};
use crate::theme::size;

/// Нажали «+ Задача»: строка для названия — в панели слева.
pub struct NewTask;

pub struct List {
    shared: Shared,
    search: Search,
    scroll: UniformListScrollHandle,
    bar: Scroll,
    /// Колонка плитки у задачи и её переезд.
    tiles: HashMap<String, (u8, Tween)>,
    /// Где строки стояли: сменилось место — строка едет, соседи раздвигаются.
    memory: Memory,
    seen: u64,
    /// Ширина середины окна.
    room: f32,
    /// Что нарисовано в последнем кадре.
    drawn: Range<usize>,
}

impl EventEmitter<NewTask> for List {}

impl List {
    pub fn new(shared: Shared, cx: &mut Context<Self>) -> Self {
        cx.observe(&shared.state, |_, _, cx| cx.notify()).detach();
        let search = Search::new(&shared, cx);
        let scroll = UniformListScrollHandle::new();
        let bar = Scroll::of(scroll.0.borrow().base_handle.clone());
        Self {
            shared,
            search,
            scroll,
            bar,
            tiles: HashMap::new(),
            memory: Memory::default(),
            seen: 0,
            room: 0.,
            drawn: 0..0,
        }
    }

    pub fn fit(&mut self, room: f32) {
        self.room = room;
    }

    /// Какие строки нарисованы — для тестов.
    pub fn drawn(&self) -> Range<usize> {
        self.drawn.clone()
    }

    /// Номера задач, что прошли поиск — для тестов.
    pub fn shown(&self, cx: &gpui::App) -> Vec<String> {
        let Some(view) = self.shared.state.read(cx).view() else { return Vec::new() };
        self.search.matching(&view.queue, cx).into_iter().map(|i| view.queue[i].number.clone()).collect()
    }

    /// Слово и время на плитке задачи — для тестов.
    pub fn tile(&self, id: &str, cx: &gpui::App) -> Option<(&'static str, String)> {
        let state = self.shared.state.read(cx);
        let view = state.view()?;
        let row = view.queue.iter().find(|r| r.id == id)?;
        tile::tile(view, row, state.now()).map(|t| (t.word, t.under))
    }

    /// Что под названием задачи — для тестов.
    pub fn said(&self, id: &str, cx: &gpui::App) -> Option<String> {
        let state = self.shared.state.read(cx);
        state.view()?.queue.iter().find(|r| r.id == id).map(|r| row::said(r, state.now()))
    }

    /// Что сказано вместо строк.
    pub fn note(&self, cx: &gpui::App) -> Option<&'static str> {
        let view = self.shared.state.read(cx).view();
        let Some(view) = view else { return Some(words::READING) };
        if !self.search.matching(&view.queue, cx).is_empty() {
            return None;
        }
        Some(match () {
            () if view.reading => words::READING,
            () if self.search.typed(cx) => words::NOTHING,
            () if view.progress.is_some() => words::EMPTY,
            () => words::NO_QUEUE,
        })
    }

    /// Колонка, над которой сейчас плитка задачи — для тестов.
    pub fn column(&self, id: &str, cx: &gpui::App) -> Option<f32> {
        self.tiles.get(id).map(|(_, t)| t.value(cx.background_executor().now()))
    }

    fn top(&mut self) {
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
    }

    /// Соседняя из показанных; выбранной среди них нет — первая.
    fn walk(&mut self, by: isize, cx: &mut Context<Self>) {
        self.shared.motion.keyed(cx);
        let state = self.shared.state.read(cx);
        let Some(view) = state.view() else { return };
        let shown = self.search.matching(&view.queue, cx);
        let now = shown.iter().position(|&i| Some(view.queue[i].id.as_str()) == state.picked());
        let to = now.map_or(0, |now| (now as isize + by).clamp(0, shown.len() as isize - 1) as usize);
        let Some(id) = shown.get(to).map(|&i| view.queue[i].id.clone()) else { return };
        self.scroll.scroll_to_item(to, ScrollStrategy::Nearest);
        self.pick(id, cx);
    }

    fn pick(&mut self, id: String, cx: &mut Context<Self>) {
        self.shared.state.update(cx, |state, cx| {
            state.pick(id);
            cx.notify();
        });
    }

    /// Открывает инспектор выбранной.
    fn enter(&mut self, cx: &mut Context<Self>) {
        self.shared.state.update(cx, |state, cx| {
            state.show_inspector();
            cx.notify();
        });
    }

    /// Новый снимок: у кого шаг сменился, плитка едет из прежней колонки.
    fn follow(&mut self, window: &Window, cx: &mut Context<Self>) {
        let state = self.shared.state.read(cx);
        if state.shot() == self.seen {
            return;
        }
        self.seen = state.shot();
        let Some(view) = state.view() else { return };
        let still = self.shared.motion.still(window, cx);
        let now = cx.background_executor().now();
        let mut tiles = HashMap::new();
        for row in &view.queue {
            let Some(column) = tile::current(row) else { continue };
            let (was, mut tween) = self.tiles.remove(&row.id).unwrap_or((column, Tween::new(column.into(), MOVE.0, E)));
            if was != column {
                tween.aim(column.into(), now, still);
            }
            tiles.insert(row.id.clone(), (column, tween));
        }
        self.tiles = tiles;
    }

    fn item(&self, view: &View, shown: &[usize], at: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let c = self.shared.theme(window);
        let w = Widths::of(self.room);
        // Последним в списке стоит «+ Задача».
        let Some(row) = shown.get(at).map(|&i| &view.queue[i]) else { return self.add(&c, cx) };
        let state = self.shared.state.read(cx);
        let line = Line {
            view,
            row,
            now: state.now(),
            widths: w,
            picked: state.picked() == Some(row.id.as_str()),
            at,
            of: shown.len(),
            done: shown.iter().rposition(|&i| view.queue[i].step == Some(4)),
            warn: false,
            column: self.tiles.get(&row.id).map(|(_, t)| t.frame(window, cx)),
        };
        let button = row.session.clone().filter(|_| !w.tight).map(|session| {
            let state = self.shared.state.clone();
            Button::new(SharedString::from(format!("list-session-{}", row.id)), &self.shared, "")
                .icon(Icon::Term)
                .name(words::COPY_SESSION)
                .quiet()
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    state.update(cx, |state, cx| state.copy_session(session.clone(), cx));
                })
                .into_any_element()
        });
        let (id, target): (String, Row) = (row.id.clone(), row.clone());
        let (key, place) = ((0, at), row.id.clone());
        let alpha = self.shared.flow.alpha(&row.id, cx.background_executor().now());
        let still = self.shared.motion.still(window, cx);
        let spoken = words::spoken(&row.number, &row.title, &row.words);
        let line = div()
            .id(SharedString::from(format!("line-{}", row.id)))
            .aria_label(SharedString::from(spoken))
            .h(px(HIGH + GAP))
            .w_full()
            .on_click(cx.listener(move |list, e, _, cx| {
                list.pick(id.clone(), cx);
                list.shared.state.update(cx, |state, cx| state.clicked(&id, e, cx));
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |list, e: &MouseDownEvent, window, cx| {
                    // Иначе окно заберёт клавиши у меню.
                    cx.stop_propagation();
                    menu::open(&list.shared, &target, e.position, window, cx);
                }),
            )
            .when(alpha < 1., |d| d.opacity(alpha))
            .child(line.render(&c, button, window, cx));
        let (memory, flow) = (Memory::clone(&self.memory), self.shared.flow.clone());
        let child = Some(line.into_any_element());
        Slot { id: place, key, held: None, still, memory, flow, child }.into_any_element()
    }
}

impl Part for List {
    fn key(&mut self, key: &Keystroke, cx: &mut Context<Self>) {
        let m = key.modifiers;
        if m.platform || m.control || m.alt || m.shift {
            return;
        }
        match key.key.as_str() {
            "up" => self.walk(-1, cx),
            "down" => self.walk(1, cx),
            "enter" => self.enter(cx),
            _ => {}
        }
    }
}

impl Render for List {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.shared.theme(window);
        let asked = self.shared.state.read(cx).finding();
        self.search.answer(asked, window, cx);
        self.follow(window, cx);
        let search = self.search.open.then(|| self.search.bar(&c, cx));
        let note = self.note(cx);
        let state = self.shared.state.read(cx);
        let now = state.now();
        let count = state.view().map_or(0, |v| self.search.matching(&v.queue, cx).len());
        let epic = state.view().and_then(|v| epic::column(&c, v, self.room < 700., false, now));
        let body = match note {
            Some(note) => {
                let note = div().id("list-note").aria_label(note).child(note);
                div().px(px(12.)).py(px(16.)).text_color(c.dim).child(note).into_any_element()
            }
            None => {
                let adds = usize::from(!self.search.typed(cx));
                let rows = cx.processor(|list: &mut Self, range: Range<usize>, window, cx| {
                    let Some(view) = list.shared.state.read(cx).view().cloned() else { return Vec::new() };
                    let shown = list.search.matching(&view.queue, cx);
                    list.drawn = range.clone();
                    range.map(|at| list.item(&view, &shown, at, window, cx)).collect()
                });
                let lines = uniform_list("list-rows", count + adds, rows).track_scroll(&self.scroll).size_full();
                div().relative().size_full().child(lines).child(self.bar.bar(&c)).into_any_element()
            }
        };
        let tasks = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(heads(&c, Widths::of(self.room)))
            .child(div().flex_1().min_h_0().child(body));
        div()
            .size_full()
            .flex()
            .flex_col()
            .pb(px(8.))
            .text_size(px(size::FONT))
            .line_height(px(size::LINE))
            .children(search)
            .child(div().flex().flex_1().min_h_0().child(tasks).children(epic))
    }
}
