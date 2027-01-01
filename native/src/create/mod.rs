//! «Новая задача»: задача, баг или большая работа — и ответ, когда это будет готово.
mod aside;
mod ask;
mod draft;
mod fields;
mod modes;
mod words;
mod write;

use std::collections::HashMap;
use std::path::PathBuf;

use bdvr_desk::create::Keep;
use gpui::prelude::*;
use gpui::{
    Context, Div, DragMoveEvent, EventEmitter, ExternalPaths, FocusHandle, Focusable, KeyDownEvent, Keystroke,
    PlatformInput, Window, canvas, div, px,
};

pub(crate) use draft::led;
pub use draft::{Draft, Kind};
pub(crate) use modes::WAYS;

use crate::parts::{Part, Scroll, Segmented, Shared};
use crate::state::Room;
use crate::theme::size;

/// «Открыть её»: уйти к похожей задаче.
pub struct Open(pub String);

pub struct Create {
    pub(crate) shared: Shared,
    draft: Draft,
    /// Набранное, отложенное, пока в форме черновик, вернувшийся своему проекту.
    loose: Option<Box<Draft>>,
    /// Отправленные и ещё без ответа, по проектам.
    sent: HashMap<PathBuf, Draft>,
    /// Не записанные, что ждут возвращения в свой проект.
    kept: HashMap<PathBuf, Draft>,
    /// Номер последнего вопроса модели.
    asks: u64,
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
                let from = std::mem::replace(&mut create.project, project);
                create.moved(from, cx);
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
            loose: None,
            sent: HashMap::new(),
            kept: HashMap::new(),
            asks: 0,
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

    /// Название задачи этого проекта, пока она пишется: форма на это время закрыта.
    pub fn writing(&self, cx: &gpui::App) -> Option<String> {
        self.sent().map(|sent| sent.named(cx))
    }

    pub fn kind(&mut self, kind: Kind, cx: &mut Context<Self>) {
        if self.sent().is_some() {
            return;
        }
        (self.draft.kind, self.draft.proposal) = (kind, None);
        let asks = if kind == Kind::Bug { words::BROKEN } else { words::NAME };
        self.draft.title.update(cx, |title, cx| title.set_placeholder(asks, cx));
        self.recheck(cx);
        cx.notify();
    }

    /// «Срочный баг»: та же форма, уже с этим выбором.
    pub(crate) fn urgent(&mut self, cx: &mut Context<Self>) {
        if self.sent().is_none() {
            self.draft.urgent = true;
            self.kind(Kind::Bug, cx);
        }
    }

    /// Название из поиска; прежнее набранное вернёт ⌘Z.
    pub(crate) fn titled(&mut self, title: &str, window: &Window, cx: &mut Context<Self>) {
        if self.sent().is_none() {
            self.draft.title.update(cx, |field, cx| field.type_over(title, window, cx));
        }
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
        // Под листом или меню клавиши их: название получит курсор, когда их закроют.
        if !self.shared.popups.read(cx).is_open() && std::mem::take(&mut self.grab) {
            self.draft.title.focus_handle(cx).focus(window, cx);
        }
        let writing = self.writing(cx);
        let folder = self.project.as_deref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
        let shown = self.shared.state.read(cx).view().map(|v| v.project.clone());
        let name = folder.or(shown).unwrap_or_default();
        let said = if name.is_empty() { String::new() } else { words::project(&name) };
        // Пока пишется, переключатель показывает вид отправленного.
        let chosen = self.sent().unwrap_or(&self.draft).kind as usize;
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
        let header = crate::top::screen(&self.shared, c, words::TITLE.into(), said, picker, false, cx);
        let body = div().flex().flex_1().min_h_0().pt(px(12.));
        let body = match writing {
            Some(title) => body.px(px(28.)).text_color(c.dim).child(words::writing(&title)),
            None => {
                let fields = self.fields(c, cx);
                let aside = self.aside(c, cx);
                body.child(div().flex_1().min_w_0().child(self.scroll.area("create", &c, fields))).child(
                    div().flex_none().w(px(size::INSPECTOR)).h_full().mr(px(8.)).child(self.side.area(
                        "create-side",
                        &c,
                        aside,
                    )),
                )
            }
        };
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
            .child(body)
    }
}
