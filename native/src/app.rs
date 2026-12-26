//! Окно целиком: только раскладывает части по местам и отдаёт им клавиши.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::Sender;

use bdvr::view::{Card, Row, View};
use gpui::prelude::*;
use gpui::{
    AnyView, Context, Entity, FocusHandle, KeyDownEvent, KeyUpEvent, MouseDownEvent, StyleRefinement, Window, div, px,
};
use jiff::Timestamp;

use crate::feed;
use crate::inspector::{self, Inspector};
use crate::kanban::Kanban;
use crate::list::{List, NewTask};
use crate::parts::{Part, Shared};
use crate::scheme::Scheme;
use crate::side::{Resized, Side};
use crate::state::{Pane, Place, State};
use crate::theme::size;
use crate::timeline::Timeline;
use crate::top::Top;

pub struct Root {
    shared: Shared,
    side: Entity<Side>,
    top: Entity<Top>,
    scheme: Entity<Scheme>,
    kanban: Entity<Kanban>,
    list: Entity<List>,
    timeline: Entity<Timeline>,
    inspector: Entity<Inspector>,
    focus: FocusHandle,
    copies: usize,
    /// Пока оно живо, поток чтения не кончается.
    _alive: Option<Arc<()>>,
}

/// Откуда окно берёт живые данные.
pub struct Live {
    pub wake: Sender<feed::Wake>,
    pub alive: Arc<()>,
    pub place: Place,
}

/// Чем окно отличается от обычного.
#[derive(Default)]
pub struct Options {
    /// Сколько кадров измерить и выйти.
    pub bench: Option<u32>,
    /// Во сколько раз размножить задачи очереди.
    pub copies: usize,
    pub clock: Option<Timestamp>,
    pub dark: Option<bool>,
    /// Где помнить ширину панели.
    pub memory: Option<PathBuf>,
}

impl Root {
    pub fn new(live: Option<Live>, options: Options, cx: &mut Context<Self>) -> Self {
        let (wake, alive, place) = match live {
            Some(live) => (Some(live.wake), Some(live.alive), Some(live.place)),
            None => (None, None, None),
        };
        let shared = Shared::new(State::new(wake, place, options.clock), options.dark, cx);
        cx.observe(&shared.state, |_, _, cx| cx.notify()).detach();
        let part = shared.clone();
        let side = cx.new(|cx| Side::new(part.clone(), options.memory.clone(), cx));
        cx.subscribe(&side, |_, _, _: &Resized, cx| cx.notify()).detach();
        let list = cx.new(|cx| List::new(part.clone(), cx));
        cx.subscribe(&list, |root: &mut Self, _, _: &NewTask, cx| {
            root.side.update(cx, |side, cx| side.write(cx));
        })
        .detach();
        let inspector = cx.new(|cx| Inspector::new(part.clone(), options.memory, cx));
        cx.subscribe(&inspector, |_, _, _: &inspector::Resized, cx| cx.notify()).detach();
        Self {
            side,
            top: cx.new(|cx| Top::new(part.clone(), cx)),
            scheme: cx.new(|cx| Scheme::new(part.clone(), options.bench, cx)),
            kanban: cx.new(|cx| Kanban::new(part.clone(), cx)),
            list,
            timeline: cx.new(|cx| Timeline::new(part.clone(), cx)),
            inspector,
            shared,
            focus: cx.focus_handle(),
            copies: options.copies,
            _alive: alive,
        }
    }

    /// Окно начинает читать другой проект; прежний читать перестают.
    pub fn follow(&mut self, live: Live, cx: &mut Context<Self>) {
        self._alive = Some(live.alive);
        self.shared.state.update(cx, |state, cx| {
            state.moved(live.wake, live.place);
            cx.notify();
        });
    }

    /// Сколько места слева занимает панель.
    pub fn panel(&self, wide: f32, cx: &mut Context<Self>) -> f32 {
        self.side.update(cx, |side, _| side.fit(wide))
    }

    pub fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    /// Общее частей окна: состояние и подсказка — для тестов.
    pub fn shared(&self) -> &Shared {
        &self.shared
    }

    /// «Схема» — для тестов: где что нарисовано и куда смотрит камера.
    pub fn scheme(&self) -> &Entity<Scheme> {
        &self.scheme
    }

    /// Шкала времени — для тестов: что на ней видно и где что стоит.
    pub fn timeline(&self) -> &Entity<Timeline> {
        &self.timeline
    }

    /// «Список» — для тестов: что в нём показано.
    pub fn list(&self) -> &Entity<List> {
        &self.list
    }

    /// Карточка, прочитанная раньше, чем её попросили.
    pub fn know(&mut self, card: Card, cx: &mut Context<Self>) {
        self.shared.state.update(cx, |state, _| state.know(card));
    }

    pub fn show(&mut self, mut view: View, cx: &mut Context<Self>) {
        for i in 1..self.copies {
            let more: Vec<Row> = view.queue.iter().filter(|r| !r.id.contains('#')).cloned().collect();
            view.queue.extend(more.into_iter().map(|r| Row { id: format!("{}#{i}", r.id), ..r }));
        }
        self.shared.state.update(cx, |state, cx| {
            state.show(view);
            cx.notify();
        });
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.shared.motion.keyed(cx);
        // ⌥⌘I прячет и показывает инспектор, где бы ни был фокус.
        let mods = event.keystroke.modifiers;
        if event.keystroke.key == "i" && mods.alt && (mods.platform || mods.control) {
            self.inspector.update(cx, |part, cx| part.toggle(cx));
            return;
        }
        let key = &event.keystroke;
        let pane = self.shared.state.read(cx).pane();
        let over = self.timeline.read(cx).under_pointer();
        // ← → ходят по доске, «+» «−» — камера «Схемы»; над шкалой все они её. «0» ставит на место обе.
        let time = match key.key.as_str() {
            _ if key.modifiers.secondary(cx) || key.modifiers.alt => false,
            "left" | "right" => over || pane != Pane::Kanban,
            "=" | "+" | "-" => over || pane != Pane::Scheme,
            "0" => true,
            _ => false,
        };
        // Под пущенным временем любая клавиша только возвращает настоящее; сочетания системы работают.
        if self.shared.state.read(cx).seeing().is_some() && !time && !key.modifiers.secondary(cx) {
            self.present(cx);
            return;
        }
        // Клавиши поля ввода и панели — не клавиши окна.
        if !self.focus.is_focused(window) {
            return;
        }
        if time {
            self.timeline.update(cx, |part, cx| part.key(key, cx));
            if over || key.key != "0" {
                return;
            }
        }
        // Остальные сочетания с ⌘ достаются частям: у панели слева свои.
        if key.modifiers.secondary(cx) && self.command(&key.key, cx) {
            return;
        }
        let by = match key.key.as_str() {
            "up" if !key.modifiers.alt => -1,
            "down" if !key.modifiers.alt => 1,
            _ => 0,
        };
        // По доске и по списку стрелки ходят сами: там колонки и поиск, а не вся очередь.
        if by != 0 && self.shared.state.read(cx).pane() == Pane::Scheme {
            self.shared.state.update(cx, |state, cx| {
                state.step(by);
                cx.notify();
            });
        }
        fn give<P: Part>(part: &Entity<P>, key: &gpui::Keystroke, cx: &mut Context<Root>) {
            part.update(cx, |part, cx| part.key(key, cx));
        }
        give(&self.side, key, cx);
        give(&self.top, key, cx);
        // Спрятанный инспектор цифр не берёт: ответ агенту ушёл бы вслепую.
        if self.inspector.read(cx).room(f32::from(window.viewport_size().width)) > 0. {
            give(&self.inspector, key, cx);
        }
        match pane {
            Pane::Scheme => give(&self.scheme, key, cx),
            Pane::Kanban => give(&self.kanban, key, cx),
            Pane::List => give(&self.list, key, cx),
        }
    }

    /// Возвращает окно из пущенного времени к настоящему.
    fn present(&mut self, cx: &mut Context<Self>) {
        self.shared.state.update(cx, |state, cx| {
            state.see(None);
            cx.notify();
        });
    }

    /// Сочетания с ⌘ (на Windows с Ctrl): назад, вперёд и виды.
    fn command(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        self.shared.state.update(cx, |state, cx| {
            match key {
                "[" => state.back(),
                "]" => state.forward(),
                "1" => state.open(Pane::Scheme),
                "2" => state.open(Pane::Kanban),
                "3" => state.open(Pane::List),
                "f" => state.find(),
                _ => return false,
            }
            cx.notify();
            true
        })
    }
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.shared.theme(window);
        let wide = f32::from(window.viewport_size().width);
        let tall = f32::from(window.viewport_size().height);
        let fixed = |width: f32| StyleRefinement::default().flex_none().w(px(width)).h_full();
        let middle = match self.shared.state.read(cx).pane() {
            Pane::Scheme => AnyView::from(self.scheme.clone()),
            Pane::Kanban => AnyView::from(self.kanban.clone()),
            Pane::List => AnyView::from(self.list.clone()),
        };
        let side = self.panel(wide, cx);
        let room = self.inspector.read(cx).room(wide);
        // У середины по 14 точек полей с каждой стороны.
        let free = wide - side - room - 28.;
        self.top.update(cx, |top, _| top.fit(free));
        self.list.update(cx, |list, _| list.fit(free));
        let below = self.timeline.update(cx, |part, _| part.fit(tall));
        let line = div().flex_none().h(px(below)).mx(px(14.)).child(self.timeline.clone());
        div()
            .size_full()
            .flex()
            .bg(c.win)
            .text_color(c.ink)
            .text_size(px(size::FONT))
            .font_family(".SystemUIFont")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|r, e, window, cx| r.key(e, window, cx)))
            .on_key_up(cx.listener(|r, e: &KeyUpEvent, _, cx| {
                r.scheme.update(cx, |part, cx| part.released(&e.keystroke, cx));
            }))
            // Нажатое мимо шкалы под пущенным временем ничего не делает: только возвращает настоящее.
            .capture_any_mouse_down(cx.listener(|r, e: &MouseDownEvent, _, cx| {
                if r.shared.state.read(cx).seeing().is_some() && !r.timeline.read(cx).holds(e.position) {
                    r.present(cx);
                    cx.stop_propagation();
                }
            }))
            .on_any_mouse_down(cx.listener(|r, _, window, cx| {
                window.focus(&r.focus, cx);
                r.shared.tip.update(cx, |tip, cx| tip.dismiss(cx));
            }))
            .child(AnyView::from(self.side.clone()).cached(fixed(side)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(self.top.clone())
                    .child(div().flex_1().min_h_0().mx(px(14.)).child(middle))
                    .when(below > 0., |d| d.child(line)),
            )
            .when(room > 0., |d| d.child(AnyView::from(self.inspector.clone()).cached(fixed(room))))
            .child(self.shared.popups.clone())
            .child(self.shared.tip.clone())
    }
}
