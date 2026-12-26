//! Окно целиком: только раскладывает части по местам и отдаёт им клавиши.

mod entry;
mod frame;
mod live;
mod rooms;

pub use live::{Live, Options, follow, pump};

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use bdvr::view::{Card, Row, View};
use gpui::prelude::*;
use gpui::{Bounds, Context, Entity, FocusHandle, KeyDownEvent, Pixels, Subscription, Window};

use crate::access::Access;
use crate::empty::Empty;
use crate::inspector::{self, Inspector};
use crate::kanban::Kanban;
use crate::list::{List, NewTask};
use crate::parts::{Part, Shared};
use crate::scheme::Scheme;
use crate::side::{Resized, Side};
use crate::state::{Pane, Room, State};
use crate::timeline::Timeline;
use crate::top::Top;

pub struct Root {
    shared: Shared,
    side: Entity<Side>,
    top: Entity<Top>,
    scheme: Entity<Scheme>,
    kanban: Entity<Kanban>,
    list: Entity<List>,
    empty: Entity<Empty>,
    access: Entity<Access>,
    rooms: rooms::Rooms,
    timeline: Entity<Timeline>,
    inspector: Entity<Inspector>,
    focus: FocusHandle,
    /// Курсор оставлен в поле, что пропало на время чтения.
    waiting: bool,
    copies: usize,
    layout: Layout,
    /// Где середина нарисована на деле.
    middle: Rc<Cell<Bounds<Pixels>>>,
    entry: entry::Entry,
    /// Следит, не ушло ли окно из активных.
    watch: Option<Subscription>,
    /// Пока оно живо, поток чтения не кончается.
    _alive: Option<Arc<()>>,
}

/// Как окно разделено по ширине в последнем кадре — для тестов и проверки плавности.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Layout {
    /// Панель слева с полем.
    pub side: f32,
    pub middle: f32,
    /// Инспектор рядом с серединой; 0 — его там нет.
    pub inspector: f32,
    /// Инспектор открыт поверх середины.
    pub over: bool,
    /// Внизу полоса выбранной задачи.
    pub bar: bool,
}

impl Root {
    pub fn new(live: Option<Live>, options: Options, cx: &mut Context<Self>) -> Self {
        let (wake, alive, place, source) = match live {
            Some(live) => (Some(live.wake), Some(live.alive), Some(live.place), live.source),
            None => (None, None, None, None),
        };
        let shared = Shared::new(State::new(wake, place, options.clock), options.dark, cx);
        cx.observe(&shared.state, |_, _, cx| cx.notify()).detach();
        crate::popped::listen(&shared, cx);
        if let Some(source) = source {
            shared.state.update(cx, |state, _| state.foresee_by(source));
        }
        let part = shared.clone();
        let side = cx.new(|cx| Side::new(part.clone(), options.memory.clone(), cx));
        cx.subscribe(&side, |_, _, _: &Resized, cx| cx.notify()).detach();
        let list = cx.new(|cx| List::new(part.clone(), cx));
        cx.subscribe(&list, |root: &mut Self, _, _: &NewTask, cx| {
            root.side.update(cx, |side, cx| side.write(cx));
        })
        .detach();
        let empty = cx.new(|cx| Empty::new(part.clone(), cx));
        let access = cx.new(|cx| Access::new(part.clone(), cx));
        cx.observe(&access, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&empty, |root: &mut Self, _, _: &NewTask, cx| {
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
            empty,
            access,
            rooms: rooms::Rooms::new(&shared, cx),
            timeline: cx.new(|cx| Timeline::new(part.clone(), cx)),
            inspector,
            shared,
            focus: cx.focus_handle(),
            waiting: false,
            copies: options.copies,
            layout: Layout::default(),
            middle: Rc::default(),
            entry: Default::default(),
            watch: None,
            _alive: alive,
        }
    }

    /// Окно начинает читать другой проект; прежний читать перестают.
    pub fn follow(&mut self, live: Live, cx: &mut Context<Self>) {
        self._alive = Some(live.alive);
        self.shared.state.update(cx, |state, cx| {
            state.moved(live.wake, live.place);
            if let Some(source) = live.source {
                state.foresee_by(source);
            }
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

    pub fn layout(&self) -> Layout {
        self.layout
    }

    /// Где середина нарисована в последнем кадре.
    pub fn middle(&self) -> Bounds<Pixels> {
        self.middle.get()
    }

    /// Карточка, прочитанная раньше, чем её попросили.
    pub fn know(&mut self, card: Card, cx: &mut Context<Self>) {
        self.shared.state.update(cx, |state, _| state.know(card));
    }

    /// Экран «Начать» — для тестов.
    pub fn start(&self) -> &Entity<crate::start::Start> {
        self.rooms.start()
    }

    /// «Изменения» выбранного — для снимка образца.
    pub fn read(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let from = window.viewport_size();
        let from = gpui::point(from.width / 2., from.height / 2.);
        self.inspector.update(cx, |inspector, cx| inspector.open_read(None, from, window, cx));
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
        // Настройки — другое окно: открываются и из поля, и из-под листа.
        if crate::settings::asked(&event.keystroke, cx) {
            crate::settings::open(&self.shared.state, self.shared.dark, cx);
            return cx.stop_propagation();
        }
        // Пока поверх окна открыты лист или меню, клавиши их: ни команд окна, ни смены экрана.
        let popups = self.shared.popups.clone();
        if popups.read(cx).is_open() {
            let key = &event.keystroke;
            if key.key == "tab" && !key.modifiers.platform {
                popups.update(cx, |popups, cx| popups.tab(key.modifiers.shift, window, cx));
                cx.stop_propagation();
            }
            return;
        }
        // ⌥⌘I прячет и показывает инспектор, где бы ни был фокус.
        let mods = event.keystroke.modifiers;
        if event.keystroke.key == "i" && mods.alt && (mods.platform || mods.control) {
            self.inspector.update(cx, |part, cx| part.toggle(cx));
            return;
        }
        let key = &event.keystroke;
        let state = self.shared.state.read(cx);
        // Вид очереди на экране: не другой экран и не пустая очередь.
        let pane = (state.room() == Room::Queue && !state.empty()).then(|| state.pane());
        // Спрятанная шкала помнит указатель над собой с прошлого раза.
        let over = pane.is_some() && self.timeline.read(cx).under_pointer();
        // ← → ходят по доске, «+» «−» — камера «Схемы»; над шкалой все они её. «0» ставит на место обе.
        let time = match key.key.as_str() {
            _ if pane.is_none() || key.modifiers.secondary(cx) || key.modifiers.alt => false,
            "left" | "right" => over || pane != Some(Pane::Kanban),
            "=" | "+" | "-" => over || pane != Some(Pane::Scheme),
            "0" => true,
            _ => false,
        };
        // Под пущенным временем любая клавиша только возвращает настоящее; сочетания системы работают.
        if self.shared.state.read(cx).seeing().is_some() && !time && !key.modifiers.secondary(cx) {
            self.present(cx);
            return;
        }
        // Инспектор поверх середины закрывается и из его поля ответа; поля, что закрываются сами, сюда `Esc` не пускают.
        if key.key == "escape" && self.layout.over {
            window.focus(&self.focus, cx);
            self.shared.state.update(cx, |state, cx| {
                state.close_over();
                cx.notify();
            });
            return;
        }
        if self.session_key(&event.keystroke.clone(), window, cx) {
            return;
        }
        // Клавиши поля ввода и панели — не клавиши окна.
        // Tab ходит по всему, что нажимают и куда пишут; с кнопки клавиши окна идут как обычно.
        if key.key == "tab" && !key.modifiers.platform {
            match key.modifiers.shift {
                true => window.focus_prev(cx),
                false => window.focus_next(cx),
            }
            return cx.stop_propagation();
        }
        let pressable = window.context_stack().iter().any(|context| context.contains(crate::parts::PRESSABLE));
        if !self.focus.is_focused(window) && !pressable {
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
        if by != 0 && pane == Some(Pane::Scheme) {
            self.shared.state.update(cx, |state, cx| {
                state.step(by);
                cx.notify();
            });
        }
        fn give<P: Part>(part: &Entity<P>, key: &gpui::Keystroke, cx: &mut Context<Root>) {
            part.update(cx, |part, cx| part.key(key, cx));
        }
        if self.shared.state.read(cx).room() == Room::Session {
            give(self.rooms.session(), key, cx);
        }
        give(&self.side, key, cx);
        give(&self.top, key, cx);
        // Спрятанный инспектор цифр не берёт: ответ агенту ушёл бы вслепую.
        if self.layout.inspector > 0. || self.layout.over {
            give(&self.inspector, key, cx);
        }
        if self.shared.state.read(cx).room() == Room::Tasks {
            give(&self.rooms.tasks, key, cx);
        }
        if self.shared.state.read(cx).room() == Room::Create {
            give(&self.rooms.create, key, cx);
        }
        match pane {
            Some(Pane::Scheme) => give(&self.scheme, key, cx),
            Some(Pane::Kanban) => give(&self.kanban, key, cx),
            Some(Pane::List) => give(&self.list, key, cx),
            None => {}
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
                // У «Задач» поиск свой: ⌘F достаётся им.
                "f" if state.room() != Room::Tasks => state.find(),
                _ => return false,
            }
            cx.notify();
            true
        })
    }
}
