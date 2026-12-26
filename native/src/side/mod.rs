//! Панель слева: проект, новая задача, разделы, что идёт сейчас и что дальше, лимит подписки.
mod head;
mod limits;
mod next;
mod now;
mod panel;
mod words;

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use bdvr_desk::act::Act;
use bdvr_desk::projects;
use gpui::prelude::*;
use gpui::{
    Bounds, Context, DispatchPhase, Div, Entity, EventEmitter, FocusHandle, Keystroke, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Subscription, Task, Window, canvas, div, px,
};

pub use head::names;
pub use limits::elapsed;
pub use next::when;
pub use now::{Part as BarPart, bar, said};
pub use panel::{MAX, MIN, WIDTH};
pub use words::LAND;

use self::panel::{MARGIN, Panel};
use crate::parts::{Input, Part, Scroll, Shared, Typed};
use crate::state::{State, Writing};
use crate::theme::{radius, size};

/// Как часто смотреть, не сменились ли минуты: в снимке они сами не идут.
const TICK: Duration = Duration::from_secs(5);

/// Ширина панели изменилась: окну пора расставить части заново.
pub struct Resized;

pub struct Side {
    shared: Shared,
    scroll: Scroll,
    panel: Panel,
    /// Край тянут.
    dragging: bool,
    picker_at: Rc<Cell<Bounds<Pixels>>>,
    title: Entity<Input>,
    /// Вместо кнопки «Новая задача» стоит поле.
    writing: bool,
    grab_focus: bool,
    /// Кому вернуть клавиши, когда поле закроется.
    back: Option<FocusHandle>,
    adding: Writing,
    /// Отказ своему поручению и проект, про который он: чужие отказы панель не показывает.
    refused: Option<(PathBuf, String)>,
    /// «сама», пока очередь не ответила: нажатое видно сразу.
    asked_chain: Option<bool>,
    /// Что строки «Сейчас» сказали в последний раз.
    said: Vec<String>,
    _tick: Task<()>,
    _typed: Subscription,
}

impl EventEmitter<Resized> for Side {}

impl Side {
    pub fn new(shared: Shared, memory: Option<PathBuf>, cx: &mut Context<Self>) -> Self {
        cx.observe(&shared.state, |side, _, cx| {
            side.caught_up(cx);
            cx.notify();
        })
        .detach();
        let title = cx.new(|cx| Input::new(&shared, words::NEW_TASK, cx).placeholder(words::NEW_TITLE));
        let typed = cx.subscribe(&title, |side, _, event: &Typed, cx| {
            if *event == Typed::Submit {
                side.add(cx);
            }
        });
        let tick = cx.spawn(async move |side, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let gone = side.update(cx, |side, cx| {
                    let said = side.saying(cx);
                    if said != side.said {
                        side.said = said;
                        cx.notify();
                    }
                });
                if gone.is_err() {
                    break;
                }
            }
        });
        let mut side = Self {
            shared,
            scroll: Scroll::default(),
            panel: Panel::load(memory),
            dragging: false,
            picker_at: Rc::default(),
            title,
            writing: false,
            grab_focus: false,
            back: None,
            adding: Writing::default(),
            refused: None,
            asked_chain: None,
            said: Vec::new(),
            _tick: tick,
            _typed: typed,
        };
        side.browse(cx);
        side
    }

    /// Подгоняет под окно шириной `wide` и говорит, сколько места занять.
    pub fn fit(&mut self, wide: f32) -> f32 {
        self.panel.fit(wide);
        self.panel.width() + MARGIN
    }

    fn saying(&self, cx: &gpui::App) -> Vec<String> {
        let state = self.shared.state.read(cx);
        let Some(view) = state.view() else { return Vec::new() };
        view.now.iter().map(|t| said(t, now::ahead(view, t), false, state.now()).0).collect()
    }

    /// Читает список проектов в фоне: в нём доски всех папок.
    fn browse(&mut self, cx: &mut Context<Self>) {
        let Some(place) = self.shared.state.read(cx).place().cloned() else { return };
        let found = cx.background_spawn(async move { projects::list(&place.home, Some(&place.project)) });
        let state = self.shared.state.clone();
        cx.spawn(async move |_, cx| match found.await {
            Ok(found) => state.update(cx, |state, cx| {
                state.list(found);
                cx.notify();
            }),
            Err(e) => eprintln!("проекты не прочитаны: {e}"),
        })
        .detach();
    }

    fn resized(&mut self, cx: &mut Context<Self>) {
        cx.emit(Resized);
        cx.notify();
    }

    fn toggle(&mut self, cx: &mut Context<Self>) {
        self.panel.toggle();
        self.resized(cx);
    }

    pub(crate) fn write(&mut self, cx: &mut Context<Self>) {
        if self.panel.compact() {
            self.toggle(cx);
        }
        (self.writing, self.grab_focus) = (true, true);
        cx.notify();
    }

    fn stop_writing(&mut self, cx: &mut Context<Self>) {
        self.title.update(cx, |title, cx| title.set_text("", cx));
        self.writing = false;
        cx.notify();
    }

    fn project(&self, cx: &gpui::App) -> Option<PathBuf> {
        self.shared.state.read(cx).place().map(|p| p.project.clone())
    }

    fn add(&mut self, cx: &mut Context<Self>) {
        let title = self.title.read(cx).text().trim().to_owned();
        let project = self.project(cx);
        // Пока прежняя запись без ответа, второй `Enter` не заводит вторую задачу.
        if title.is_empty() || self.adding.waits(project.as_ref()) {
            return;
        }
        let Some(project) = project else { return };
        let (side, act) = (cx.entity(), Act::New { title: title.clone() });
        let sent = self.adding.next(project.clone(), title);
        let heard = move |written, cx: &mut Context<State>| {
            side.update(cx, |side, cx| {
                if side.adding.answered(&sent, written, side.title.read(cx).text()) {
                    side.stop_writing(cx);
                }
            });
        };
        // Под пущенным временем не уходит: название остаётся в поле, ждать нечего.
        if self.ask(act, cx, heard, |_, _, _| {}) {
            self.adding.went(project);
        }
    }

    fn chain(&mut self, on: bool, cx: &mut Context<Self>) {
        let sent = self.ask(
            Act::Chain { on },
            cx,
            |_, _| {},
            |side, refused, cx| {
                if refused {
                    side.asked_chain = None;
                    cx.notify();
                }
            },
        );
        // Без очереди (снимки макета) переключатель всё равно отвечает на нажатие.
        if sent || self.shared.state.read(cx).place().is_none() {
            self.asked_chain = Some(on);
            cx.notify();
        }
    }

    /// Поручение самой панели: отказ показывает она.
    #[must_use = "`false` — не ушло, ответа не будет: помечайте отправленным только после `true`"]
    fn ask(
        &mut self,
        act: Act,
        cx: &mut Context<Self>,
        heard: impl FnOnce(bool, &mut Context<State>) + 'static,
        then: impl FnOnce(&mut Self, bool, &mut Context<Self>) + 'static,
    ) -> bool {
        let (side, project) = (cx.entity(), self.project(cx));
        let sent = self.shared.state.update(cx, |state, cx| {
            state.perform_heard(act, cx, heard, move |_, refusal, cx| {
                side.update(cx, |side, cx| {
                    let refused = refusal.is_some();
                    side.refused = project.zip(refusal);
                    then(side, refused, cx);
                    cx.notify();
                });
            })
        });
        if sent {
            self.refused = None;
        }
        sent
    }

    /// Пришёл новый снимок: догнал ли он переключатель.
    fn caught_up(&mut self, cx: &mut Context<Self>) {
        let chain = self.shared.state.read(cx).view().map(|v| v.chain);
        if chain.is_none() || chain == self.asked_chain {
            self.asked_chain = None;
        }
    }

    /// Край панели: тянуть — ширина, дважды щёлкнуть — как было.
    fn edge(&self, cx: &mut Context<Self>) -> Div {
        let side = cx.entity();
        let follow = canvas(
            |_, _, _| {},
            move |area, _, window, cx| {
                if !side.read(cx).dragging {
                    return;
                }
                let (moved, left) = (side.clone(), f32::from(area.origin.x));
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    if phase != DispatchPhase::Bubble || e.pressed_button != Some(MouseButton::Left) {
                        return;
                    }
                    moved.update(cx, |side, cx| {
                        side.panel.drag(f32::from(e.position.x) - left);
                        side.resized(cx);
                    });
                });
                let done = side.clone();
                window.on_mouse_event(move |_: &MouseUpEvent, _, _, cx| {
                    done.update(cx, |side, cx| {
                        side.dragging = false;
                        side.panel.save();
                        cx.notify();
                    });
                });
            },
        );
        let grip =
            div().id("edge").absolute().top_0().bottom_0().right_0().w(px(5.)).cursor_col_resize().on_mouse_down(
                MouseButton::Left,
                cx.listener(|side, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if e.click_count > 1 {
                        side.panel.reset();
                        side.resized(cx);
                    } else {
                        side.dragging = true;
                        cx.notify();
                    }
                }),
            );
        // Полотно во всю панель: от её левого края считается ширина.
        div().absolute().top_0().left_0().size_full().child(follow.absolute().size_full()).child(grip)
    }
}

impl Part for Side {
    fn key(&mut self, key: &Keystroke, cx: &mut Context<Self>) {
        let m = &key.modifiers;
        match key.key.as_str() {
            "n" if m.secondary(cx) && !m.shift && !m.alt => self.write(cx),
            "s" if m.control && m.platform => self.toggle(cx),
            _ => {}
        }
    }
}

impl Render for Side {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.shared.theme(window);
        let compact = self.panel.compact();
        self.said = self.saying(cx);
        let project = self.project(cx);
        let refused = self.refused.as_ref().filter(|r| !compact && Some(&r.0) == project.as_ref()).map(|r| r.1.clone());
        let fold = self.fold(compact, window, cx);
        let picker = self.picker(compact, window, cx);
        let new_task = self.new_task(compact, window, cx);
        let nav = self.nav(compact, window, cx);
        let current = now::section(&self.shared, compact, window, cx);
        let next = if compact { None } else { self.next(window, cx) };
        let why = refused.map(|why| div().px(px(9.)).py(px(4.)).text_color(c.youtx).child(why));
        let middle = div().flex().flex_col().px(px(8.)).pb(px(16.)).child(nav).child(current).children(next);
        let state = self.shared.state.read(cx);
        let limit = state.view().and_then(|v| limits::block(v, state.now(), compact, &c));
        let panel = div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(radius::PANEL))
            .bg(c.side)
            .line_height(px(size::LINE))
            .child(fold)
            .child(picker)
            .child(new_task)
            .child(div().flex_1().min_h_0().child(self.scroll.area("side", &c, middle.children(why))))
            .children(limit)
            .child(self.edge(cx));
        div().size_full().pl(px(MARGIN)).py(px(MARGIN)).child(panel)
    }
}
