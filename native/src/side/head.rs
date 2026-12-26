//! Верх панели: кнопка сжатия, выбор проекта, «Новая задача» и разделы.
use std::path::Path;
use std::rc::Rc;

use bdvr::list::Mark;
use bdvr_desk::projects::Project;
use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, Focusable, FontWeight, KeyDownEvent, SharedString, Stateful, Window, canvas, div, px,
};

use super::{Side, words};
use crate::parts::{Button, Icon, Item, Place, icon, menu, tip};
use crate::state::{Room, Switch};
use crate::theme::{Theme, radius, size};

const NEW_HINT: &str = if cfg!(target_os = "macos") { "⌘N" } else { "Ctrl N" };

fn folder(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// Названия для списка: одноимённые проекты различает папка над ними.
pub fn names(projects: &[Project]) -> Vec<String> {
    let all: Vec<String> = projects.iter().map(|p| folder(&p.path)).collect();
    let named = projects.iter().zip(&all).map(|(project, name)| {
        let twice = all.iter().filter(|n| *n == name).count() > 1;
        match project.path.parent().filter(|_| twice) {
            Some(parent) => format!("{name} — {}", folder(parent)),
            None => name.clone(),
        }
    });
    named.collect()
}

impl Side {
    pub(super) fn fold(&self, compact: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        // Рядом с кнопками системы места нет: развернуть — ⌃⌘S или двойной щелчок по краю.
        let button = (!(compact && cfg!(target_os = "macos"))).then(|| {
            let c = self.shared.theme(window);
            let fold = div()
                .id("fold")
                .aria_label(words::FOLD)
                .flex()
                .items_center()
                .justify_center()
                .size(px(28.))
                .rounded(px(radius::BUTTON))
                .hover(move |d| d.bg(c.wash))
                .active(move |d| d.bg(c.hl2))
                .child(icon(Icon::Side, 16., c.dim))
                .on_click(cx.listener(|side, _, _, cx| side.toggle(cx)));
            tip::hint(fold, &self.shared.tip, vec![words::FOLD.into()])
        });
        let row = div().flex().flex_none().items_center().h(px(42.)).px(px(7.)).children(button);
        if compact { row.justify_center() } else { row.justify_end() }
    }

    pub(super) fn picker(&self, compact: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let c = self.shared.theme(window);
        let state = self.shared.state.read(cx);
        let view = state.view();
        let name = state.place().map(|p| folder(&p.project));
        let name: SharedString = name.or_else(|| view.map(|v| v.project.clone())).unwrap_or_default().into();
        let dot = match view {
            Some(v) if v.now.iter().any(|t| t.mark == Mark::Yours) => c.you,
            Some(v) if v.running => c.blue,
            _ => c.dim,
        };
        let at = Rc::clone(&self.picker_at);
        let watch = canvas(move |bounds, _, _| at.set(bounds), |_, _, _, _| {});
        let row = div()
            .id("project")
            .aria_label(SharedString::from(format!("{}: {name}", words::PROJECT)))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(9.))
            .h(px(30.))
            .mx(px(8.))
            .rounded(px(radius::BUTTON))
            .font_weight(FontWeight::SEMIBOLD)
            .hover(move |d| d.bg(c.hl))
            .child(watch.absolute().top_0().left_0().size_full())
            .child(div().flex_none().size(px(8.)).rounded(px(2.5)).bg(dot))
            .when(compact, |d| d.justify_center())
            .when(!compact, |d| {
                d.px(px(8.)).child(div().flex_1().min_w_0().truncate().child(name.clone())).child(icon(
                    Icon::Chevrons,
                    13.,
                    c.dim,
                ))
            })
            .on_click(cx.listener(|side, _, window, cx| side.choose(window, cx)));
        match compact {
            true => tip::hint(row, &self.shared.tip, vec![name]).into_any_element(),
            false => row.into_any_element(),
        }
    }

    /// Открывает список проектов и перечитывает его для следующего раза.
    fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.shared.state.read(cx);
        let current = state.place().map(|p| p.project.clone());
        let projects = state.projects().to_vec();
        self.browse(cx);
        if projects.is_empty() {
            return;
        }
        let items = names(&projects)
            .into_iter()
            .zip(&projects)
            .map(|(name, p)| Item::new(name).chosen(current.as_ref() == Some(&p.path)));
        let items = items.collect();
        let shown = self.shared.state.clone();
        let pick = move |i: usize, _: &mut Window, cx: &mut gpui::App| {
            let Some(path) = projects.get(i).map(|p| p.path.clone()) else { return };
            if current.as_ref() != Some(&path) {
                shown.update(cx, |_, cx| cx.emit(Switch(path)));
            }
        };
        menu(&self.shared, Place::Under(self.picker_at.get()), items, pick, window, cx);
    }

    /// Кнопка «Новая задача», а после нажатия — строка для названия.
    pub(super) fn new_task(&mut self, compact: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let field = self.title.focus_handle(cx);
        if self.writing {
            if std::mem::take(&mut self.grab_focus) {
                self.back = window.focused(cx);
                window.focus(&field, cx);
            } else if !field.is_focused(window) && self.title.read(cx).text().trim().is_empty() {
                (self.writing, self.back) = (false, None);
            }
        } else if let Some(back) = self.back.take()
            && field.is_focused(window)
        {
            window.focus(&back, cx);
        }
        let slot = div().flex().flex_col().flex_none().px(px(8.)).pt(px(6.)).pb(px(8.));
        if self.writing && !compact {
            let escape = cx.listener(|side, e: &KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" {
                    side.stop_writing(cx);
                    cx.stop_propagation();
                }
            });
            return slot.child(div().on_key_down(escape).child(self.title.clone()));
        }
        let words = if compact { "" } else { words::NEW_TASK };
        let button = Button::new("new", &self.shared, words).icon(Icon::Plus).primary().large();
        let button = if compact { button.name(words::NEW_TASK) } else { button.row(NEW_HINT) };
        let side = cx.weak_entity();
        slot.child(button.on_click(move |_, _, cx| {
            // Панели уже нет — писать некуда.
            let _ = side.update(cx, |side, cx| side.write(cx));
        }))
    }

    /// Разделы, у которых есть экран.
    pub(super) fn nav(&self, compact: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let c = self.shared.theme(window);
        let state = self.shared.state.read(cx);
        let tasks = state.view().map(|v| v.sections.iter().map(|s| s.rows.len()).sum());
        let tasks = state.rooms().contains(&Room::Tasks).then_some(tasks);
        let queue = self.section("queue", Room::Queue, Icon::Queue, words::QUEUE, None, compact, c, cx);
        let tasks =
            tasks.map(|count| self.section("tasks", Room::Tasks, Icon::Tasks, words::TASKS, count, compact, c, cx));
        div().flex().flex_col().mb(px(12.)).child(queue).children(tasks)
    }

    /// Строка раздела: значок, название и сколько в нём.
    #[allow(clippy::too_many_arguments)]
    fn section(
        &self,
        id: &'static str,
        room: Room,
        glyph: Icon,
        name: &'static str,
        count: Option<usize>,
        compact: bool,
        c: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let count = count
            .filter(|_| !compact)
            .map(|count| div().ml_auto().font_weight(FontWeight::NORMAL).text_color(c.dim).child(count.to_string()));
        div()
            .id(id)
            .aria_label(name)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(9.))
            .h(px(28.))
            .rounded(px(radius::BUTTON_SMALL))
            .when(self.shared.state.read(cx).room() == room, |d| d.bg(c.hl2))
            .on_click(cx.listener(move |side, _, _, cx| {
                side.shared.state.update(cx, |state, cx| {
                    state.go_to(room);
                    cx.notify();
                });
            }))
            .font_weight(FontWeight::MEDIUM)
            .text_size(px(size::FONT))
            .child(icon(glyph, 16., c.ink))
            .when(compact, |d| d.justify_center())
            .when(!compact, |d| d.px(px(9.)).child(name))
            .children(count)
    }
}
