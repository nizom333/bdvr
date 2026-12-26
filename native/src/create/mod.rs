//! «Новая задача»: задача, баг или большая работа — и ответ, когда это будет готово.
mod aside;
mod ask;
mod draft;
mod fields;
mod modes;
mod words;
mod write;

use std::path::PathBuf;

use bdvr_desk::create::Keep;
use gpui::prelude::*;
use gpui::{
    Context, Div, DragMoveEvent, EventEmitter, ExternalPaths, FocusHandle, Focusable, KeyDownEvent, Keystroke,
    PlatformInput, Window, canvas, div, px,
};

pub use draft::{Draft, Kind};

use crate::parts::{Part, Scroll, Segmented, Shared};
use crate::state::Room;
use crate::theme::size;

/// «Открыть её»: уйти к похожей задаче.
pub struct Open(pub String);

pub struct Create {
    pub(crate) shared: Shared,
    draft: Draft,
    project: Option<PathBuf>,
    /// Был ли экран перед глазами: входя, спрашиваем проект заново.
    shown: bool,
    composed: u32,
    /// Попросили новую задачу: курсор в название.
    grab: bool,
    focus: FocusHandle,
    scroll: Scroll,
    side: Scroll,
}

impl EventEmitter<Open> for Create {}

impl Create {
    pub fn new(shared: Shared, cx: &mut Context<Self>) -> Self {
        cx.observe(&shared.state, |create, state, cx| {
            let state = state.read(cx);
            let (shown, composing) = (state.room() == Room::Create, state.composing());
            let project = state.place().map(|p| p.project.clone());
            let entered = shown && !create.shown;
            let moved = project != create.project;
            create.shown = shown;
            if composing != create.composed {
                (create.composed, create.grab) = (composing, true);
            }
            if moved {
                create.project = project;
                create.forget(cx);
            }
            if shown && (entered || moved) {
                create.load(cx);
            }
            cx.notify();
        })
        .detach();
        let project = shared.state.read(cx).place().map(|p| p.project.clone());
        Self {
            draft: Draft::new(&shared, cx),
            project,
            shown: false,
            composed: 0,
            grab: false,
            focus: cx.focus_handle(),
            scroll: Scroll::default(),
            side: Scroll::default(),
            shared,
        }
    }

    /// Что сейчас в форме.
    pub fn draft(&self) -> &Draft {
        &self.draft
    }

    /// Стоит ли курсор где-то в форме.
    pub(crate) fn focused(&self, window: &Window, cx: &gpui::App) -> bool {
        self.focus.contains_focused(window, cx)
    }

    pub fn kind(&mut self, kind: Kind, cx: &mut Context<Self>) {
        (self.draft.kind, self.draft.proposal) = (kind, None);
        let asks = if kind == Kind::Bug { words::BROKEN } else { words::NAME };
        self.draft.title.update(cx, |title, cx| title.set_placeholder(asks, cx));
        self.recheck(cx);
        cx.notify();
    }

    /// Уйти туда, откуда пришли.
    fn leave(&mut self, cx: &mut Context<Self>) {
        self.shared.state.update(cx, |state, cx| {
            if state.room() == Room::Create {
                state.back();
                cx.notify();
            }
        });
    }

    /// ⌘Enter — из любого поля; Esc — назад.
    fn press(&mut self, key: &Keystroke, cx: &mut Context<Self>) -> bool {
        let m = &key.modifiers;
        match key.key.as_str() {
            "enter" if m.secondary(cx) && !m.shift && !m.alt => self.write(Keep::Queue, cx),
            "escape" if !m.modified() => self.leave(cx),
            _ => return false,
        }
        true
    }
}

impl Create {
    /// Запоминает, где нарисовано: по этому месту нажимают проверки.
    fn spot(&self, id: impl Into<String>, element: impl IntoElement) -> Div {
        let (flow, id) = (self.shared.flow.clone(), id.into());
        let watch = canvas(move |bounds, _, _| flow.mark(&id, bounds), |_, _, _, _| {});
        div().relative().flex().flex_col().child(element).child(watch.absolute().top_0().left_0().size_full())
    }
}

impl Part for Create {
    fn key(&mut self, key: &Keystroke, cx: &mut Context<Self>) {
        self.press(key, cx);
    }
}

impl Render for Create {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.shared.theme(window);
        if std::mem::take(&mut self.grab) {
            self.draft.title.focus_handle(cx).focus(window, cx);
        }
        let folder = self.project.as_deref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
        let shown = self.shared.state.read(cx).view().map(|v| v.project.clone());
        let name = folder.or(shown).unwrap_or_default();
        let said = if name.is_empty() { String::new() } else { words::project(&name) };
        let chosen = self.draft.kind as usize;
        let create = cx.weak_entity();
        let kinds = [Kind::Task, Kind::Bug, Kind::Big];
        let icons = [crate::parts::Icon::Tasks, crate::parts::Icon::Bug, crate::parts::Icon::Spec];
        let mut picker = Segmented::new("kind", &self.shared, chosen);
        for (words, icon) in words::KINDS.into_iter().zip(icons) {
            picker = picker.choice(words, Some(icon));
        }
        let picker = picker.on_pick(move |i, _, cx| {
            // Формы уже нет — переключать нечего.
            let _ = create.update(cx, |create, cx| create.kind(kinds[i], cx));
        });
        let header = crate::top::screen(&self.shared, c, words::TITLE.into(), said, picker, cx);
        let fields = self.fields(c, cx);
        let aside = self.aside(c, cx);
        div()
            .size_full()
            .flex()
            .flex_col()
            .pt_3()
            .track_focus(&self.focus)
            // Перетаскивание в gpui не снимает «последней была клавиша», и после набора бросок не
            // замечается: тот же ход мыши повторяется уже настоящим.
            .on_drag_move(cx.listener(|_, e: &DragMoveEvent<ExternalPaths>, window, cx| {
                if window.last_input_was_keyboard() {
                    let moved = PlatformInput::MouseMove(e.event.clone());
                    window.defer(cx, move |window, cx| {
                        window.dispatch_event(moved, cx);
                    });
                }
            }))
            .on_drop(cx.listener(|create, files: &ExternalPaths, _, cx| create.attach(files.paths(), cx)))
            .capture_key_down(cx.listener(|create, e: &KeyDownEvent, _, cx| {
                if create.press(&e.keystroke, cx) {
                    cx.stop_propagation();
                }
            }))
            .child(div().px(px(14.)).child(header))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .pt(px(12.))
                    .child(div().flex_1().min_w_0().child(self.scroll.area("create", &c, fields)))
                    .child(div().flex_none().w(px(size::INSPECTOR)).h_full().mr(px(8.)).child(self.side.area(
                        "create-side",
                        &c,
                        aside,
                    ))),
            )
    }
}
