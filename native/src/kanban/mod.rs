//! Доска «Канбан»: колонки по шагам, ждущих переставляют мышью и ⌥↑ ⌥↓, справа — ветки дальше.
mod adding;
mod card;
mod columns;
mod drag;
mod order;
mod slot;
mod stack;
mod words;

use gpui::prelude::*;
use gpui::{
    App, Context, Div, Entity, FocusHandle, FontWeight, Keystroke, Pixels, ScrollHandle, SharedString, Subscription,
    Window, div, point, px,
};

use self::drag::Drag;
use self::order::{COLUMNS, Outrun};
use self::slot::Memory;
use crate::parts::{Icon, Input, Part, Scroll, Shared, Typed};
use crate::theme::{Theme, size};

/// Уже этого колонку не сжать: дальше доска листается вбок.
const NARROWEST: f32 = 140.;
const GAP: f32 = 5.;

pub struct Kanban {
    shared: Shared,
    memory: Memory,
    columns: [Scroll; COLUMNS],
    across: ScrollHandle,
    drag: Option<Drag>,
    /// Щелчок после перетаскивания — не выбор карточки.
    dragged: bool,
    /// Почему не переставилось.
    outrun: Option<Outrun>,
    title: Entity<Input>,
    writing: bool,
    grab_focus: bool,
    back: Option<FocusHandle>,
    adding: bool,
    _typed: Subscription,
}

impl Kanban {
    pub fn new(shared: Shared, cx: &mut Context<Self>) -> Self {
        cx.observe(&shared.state, |board, _, cx| {
            board.answered(cx);
            cx.notify();
        })
        .detach();
        let title = cx.new(|cx| Input::new(&shared, words::NEW_TASK, cx).placeholder(words::NEW_TITLE));
        let typed = cx.subscribe(&title, |board, _, event: &Typed, cx| {
            if *event == Typed::Submit {
                board.add(cx);
            }
        });
        Self {
            shared,
            memory: Memory::default(),
            columns: Default::default(),
            across: ScrollHandle::new(),
            drag: None,
            dragged: false,
            outrun: None,
            title,
            writing: false,
            grab_focus: false,
            back: None,
            adding: false,
            _typed: typed,
        }
    }

    /// Номера задач по колонкам, как они стоят на доске.
    fn shown(&self, cx: &App) -> [Vec<String>; COLUMNS] {
        let state = self.shared.state.read(cx);
        let Some(view) = state.view() else { return Default::default() };
        order::columns(&view.queue, state.order()).map(|rows| rows.into_iter().map(|r| r.id.clone()).collect())
    }

    /// Ждущую `id` — на место `to` в колонке «Ждут».
    fn place(&mut self, id: &str, to: usize, cx: &mut Context<Self>) {
        let state = self.shared.state.read(cx);
        let Some(view) = state.view() else { return };
        let [waiting, ..] = order::columns(&view.queue, state.order());
        if !waiting.iter().any(|r| r.id == id && order::movable(r)) {
            return;
        }
        match order::moved(&waiting, id, to) {
            None => return,
            Some(Err(outrun)) => self.outrun = Some(outrun),
            Some(Ok(ids)) => {
                self.outrun = None;
                self.shared.state.update(cx, |state, cx| state.reorder(ids, cx));
            }
        }
        cx.notify();
    }

    fn pick(&mut self, id: &str, cx: &mut Context<Self>) {
        self.outrun = None;
        self.shared.state.update(cx, |state, cx| {
            state.pick(id.to_owned());
            cx.notify();
        });
    }

    /// Стрелки: вверх и вниз по колонке, вбок — в соседнюю непустую.
    fn walk(&mut self, key: &str, cx: &mut Context<Self>) {
        let columns = self.shown(cx);
        let picked = self.shared.state.read(cx).picked().map(str::to_owned);
        let at = columns
            .iter()
            .enumerate()
            .find_map(|(c, ids)| ids.iter().position(|id| Some(id) == picked.as_ref()).map(|row| (c, row)));
        let to = match at {
            // Выбранной на доске нет — встаём на первую.
            None => columns.iter().position(|c| !c.is_empty()).map(|c| (c, 0)),
            Some((c, row)) => match key {
                "up" => row.checked_sub(1).map(|row| (c, row)),
                "down" => (row + 1 < columns[c].len()).then_some((c, row + 1)),
                _ => {
                    let full = |next: &usize| !columns[*next].is_empty();
                    let next = if key == "left" { (0..c).rev().find(full) } else { (c + 1..COLUMNS).find(full) };
                    next.map(|next| (next, row.min(columns[next].len() - 1)))
                }
            },
        };
        let Some((column, row)) = to else { return };
        let id = columns[column][row].clone();
        self.pick(&id, cx);
        self.reveal(column, &id);
    }

    /// Выбранная клавишей не должна остаться за краем.
    fn reveal(&self, column: usize, id: &str) {
        let memory = self.memory.borrow();
        let Some(card) = memory.get(id).map(|s| s.home) else { return };
        let into = |low: Pixels, high: Pixels, from: Pixels, to: Pixels| {
            if low < from {
                from - low
            } else if high > to {
                to - high
            } else {
                px(0.)
            }
        };
        let list = &self.columns[column].handle;
        let (seen, offset) = (list.bounds(), list.offset());
        let down = into(card.top(), card.bottom(), seen.top(), seen.bottom());
        list.set_offset(point(offset.x, offset.y + down));
        let (seen, offset) = (self.across.bounds(), self.across.offset());
        let along = into(card.left(), card.right(), seen.left(), seen.right());
        self.across.set_offset(point(offset.x + along, offset.y));
    }

    fn head(&self, c: &Theme) -> Div {
        let sub = match &self.outrun {
            Some(o) => div().text_color(c.youtx).child(words::outrun(&o.task, &o.blocker)),
            None => div().text_color(c.dim).child(words::OWN_COPY),
        };
        let spoken = self.outrun.as_ref().map(|o| words::outrun(&o.task, &o.blocker));
        let sub = sub.id("kanban-head").truncate().font_weight(FontWeight::NORMAL);
        let sub = match spoken {
            Some(spoken) => sub.aria_label(SharedString::from(spoken)),
            None => sub,
        };
        stack::heading(c, Icon::Branch, words::TASK_BRANCH).child(sub)
    }
}

impl Part for Kanban {
    fn key(&mut self, key: &Keystroke, cx: &mut Context<Self>) {
        let modifiers = key.modifiers;
        if modifiers.platform || modifiers.control || modifiers.shift {
            return;
        }
        match key.key.as_str() {
            "up" | "down" if modifiers.alt => {
                let Some(id) = self.shared.state.read(cx).picked().map(str::to_owned) else { return };
                let [waiting, ..] = self.shown(cx);
                let Some(from) = waiting.iter().position(|w| *w == id) else { return };
                let to = if key.key == "up" { from.checked_sub(1) } else { Some(from + 1) };
                if let Some(to) = to {
                    self.place(&id, to, cx);
                    self.reveal(0, &id);
                }
            }
            "up" | "down" | "left" | "right" if !modifiers.alt => self.walk(&key.key, cx),
            _ => {}
        }
    }
}

impl Render for Kanban {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.shared.theme(window);
        let state = self.shared.state.read(cx);
        let Some(view) = state.view().filter(|v| !v.queue.is_empty()).cloned() else {
            let words = match state.view() {
                None => words::READING,
                Some(v) if v.reading => words::READING,
                Some(v) if v.progress.is_some() => words::EMPTY,
                _ => words::NO_QUEUE,
            };
            let note = div().id("kanban-empty").aria_label(words).child(words);
            return div().size_full().flex().items_center().justify_center().text_color(c.dim).child(note);
        };
        let now = state.now();
        let left = div()
            .flex()
            .flex_col()
            .flex_1()
            .h_full()
            .min_w(px(NARROWEST * COLUMNS as f32 + 4. * (COLUMNS - 1) as f32))
            .gap(px(4.))
            .child(self.head(&c))
            .child(self.columns(&view, &c, window, cx));
        let board = div()
            .id("kanban")
            .size_full()
            .flex()
            .gap(px(9.))
            // Столько под колонками в макете; заголовок шкалы, что встанет тут, ещё не рисуется.
            .pb(px(32.))
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.across)
            .child(left)
            .child(stack::stack(&c, &view, now));
        div().size_full().text_size(px(size::FONT)).line_height(px(size::LINE)).child(self.watch(cx)).child(board)
    }
}
