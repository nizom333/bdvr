//! Корень отдельного окна: заголовок и то, что в нём показано.
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{Context, Entity, FocusHandle, FontWeight, KeyDownEvent, Subscription, Task, Window, div, px};

use super::{Kind, Seed, TaskView, Windows, listen, session, words};
use crate::app::{follow, pump};
use crate::commands::{self, Now};
use crate::parts::{Part, Shared};
use crate::session::Session;
use crate::state::State;
use crate::theme;

enum Body {
    Task(Entity<TaskView>),
    Session(Entity<Session>),
}

/// Корень отдельного окна: заголовок и то, что в нём показано.
pub struct Popped {
    pub(super) shared: Shared,
    pub(super) id: String,
    body: Body,
    focus: FocusHandle,
    title: String,
    watch: Option<Subscription>,
    /// Пока оно живо, поток чтения не кончается.
    _alive: Option<Arc<()>>,
    _showing: Option<Task<()>>,
}

impl Popped {
    pub(super) fn new(seed: Seed, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let live = seed.place.clone().and_then(|p| {
            let sources = cx.default_global::<Windows>().sources.clone()?;
            follow(&sources, p.home, p.project).map_err(|e| eprintln!("проект не открылся: {e:#}")).ok()
        });
        let (wake, alive, views) = match live {
            Some((live, views)) => (Some(live.wake), Some(live.alive), Some(views)),
            None => (None, None, None),
        };
        let shared = Shared::new(State::new(wake, seed.place, seed.clock), seed.dark, cx);
        shared.state.update(cx, |state, _| {
            state.pin(seed.id.clone());
            if let Some(source) = seed.terminals {
                state.terminals_by(source);
            }
            if let Some(card) = seed.card {
                state.know(card);
            }
            if let Some(view) = seed.view {
                state.show(view);
            }
        });
        cx.observe(&shared.state, |_, _, cx| cx.notify()).detach();
        listen(&shared, cx);
        let body = match seed.kind {
            Kind::Task => Body::Task(cx.new(|cx| TaskView::new(shared.clone(), cx))),
            Kind::Session => Body::Session(session::open(&shared, window, cx)),
        };
        let showing = views.map(|views| {
            pump(cx.weak_entity(), views, cx, |this: &mut Self, view, cx| {
                this.shared.state.update(cx, |state, cx| {
                    state.show(view);
                    cx.notify();
                });
            })
        });
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self { shared, id: seed.id, body, focus, title: String::new(), watch: None, _alive: alive, _showing: showing }
    }

    pub fn issue(&self) -> &str {
        &self.id
    }

    pub fn kind(&self) -> Kind {
        match self.body {
            Body::Task(_) => Kind::Task,
            Body::Session(_) => Kind::Session,
        }
    }

    /// Заголовок окна.
    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn shared(&self) -> &Shared {
        &self.shared
    }

    /// Терминал окна сессии — для тестов.
    pub fn session(&self) -> Option<&Entity<Session>> {
        match &self.body {
            Body::Session(session) => Some(session),
            Body::Task(_) => None,
        }
    }

    /// Окно задачи — для тестов.
    pub fn task(&self) -> Option<&Entity<TaskView>> {
        match &self.body {
            Body::Task(task) => Some(task),
            Body::Session(_) => None,
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.shared.motion.keyed(cx);
        if let Some(command) = commands::pressed(&event.keystroke, &Now::popped(self, window, cx)) {
            return commands::start(command, window, cx);
        }
        // Клавиши поля ввода и терминала — не клавиши окна.
        if let Body::Session(session) = &self.body
            && self.focus.is_focused(window)
        {
            session.update(cx, |session, cx| session.key(&event.keystroke, cx));
        }
    }
}

impl Render for Popped {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.watch.is_none() {
            // Как в главном окне: курсор из закрытого терминала — снова окну, иначе цифры не отвечают.
            cx.on_focus_lost(window, |this, window, cx| window.focus(&this.shared.keys_to(&this.focus, cx), cx))
                .detach();
            self.watch = Some(cx.observe_window_activation(window, |_, _, cx| cx.notify()));
        }
        commands::watch(window, cx);
        let c = self.shared.theme(window);
        let state = self.shared.state.read(cx);
        let row = state.row();
        // Пока доску читают, пустая очередь ничего не значит.
        let gone = row.is_none() && state.view().is_some_and(|v| !v.reading);
        if let Some(row) = row {
            let title = match self.kind() {
                Kind::Task => words::task(&row.number, &row.title),
                Kind::Session => words::session(&row.number, &row.title),
            };
            if title != self.title {
                window.set_window_title(&title);
                self.title = title;
            }
        }
        let body = match &self.body {
            _ if gone => div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(c.dim)
                .child(words::GONE)
                .into_any_element(),
            Body::Task(task) => task.clone().into_any_element(),
            Body::Session(session) => session.clone().into_any_element(),
        };
        let mac = cfg!(target_os = "macos");
        let title = mac.then(|| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .h(px(40.))
                .pt(px(4.))
                .pl(px(79.))
                .pr(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(div().min_w_0().truncate().child(self.title.clone()))
        });
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(c.win)
            .text_color(c.ink)
            .text_size(px(theme::size::FONT))
            .line_height(px(theme::size::LINE))
            .font_family(".SystemUIFont")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, e, window, cx| this.key(e, window, cx)))
            .on_any_mouse_down(cx.listener(|this, _, window, cx| {
                window.focus(&this.focus, cx);
                this.shared.tip.update(cx, |tip, cx| tip.dismiss(cx));
            }))
            .children(title)
            .child(div().flex_1().min_h_0().flex().flex_col().child(body))
            .child(self.shared.popups.clone())
            .child(self.shared.tip.clone())
    }
}
