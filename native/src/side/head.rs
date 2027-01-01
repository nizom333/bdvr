//! Верх панели: кнопка сжатия, выбор проекта, «Новая задача» и разделы.
use crate::parts::reach;
use gpui::Role;
use std::path::Path;
use std::rc::Rc;

use bdvr::list::Mark;
use bdvr_desk::projects::Project;
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, SharedString, Stateful, Window, canvas, div, px};

use super::{Side, words};
use crate::parts::{Button, Icon, Item, Place, icon, menu, tip};
use crate::state::{Room, Switch};
use crate::theme::{Theme, radius, size};

const SETTINGS_HINT: &str = if cfg!(target_os = "macos") { "⌘," } else { "Ctrl ," };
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
            let fold = reach(div().id("fold"), Role::Button, words::FOLD, c.blue.opacity(0.7))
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
        let said = format!("{}: {name}", words::PROJECT);
        let row = reach(div().id("project"), Role::Button, said, c.blue.opacity(0.7))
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

    /// Кнопка «Новая задача».
    pub(super) fn new_task(&mut self, compact: bool, cx: &mut Context<Self>) -> Div {
        let words = if compact { "" } else { words::NEW_TASK };
        let button = Button::new("new", &self.shared, words).icon(Icon::Plus).primary().large();
        let button = if compact { button.name(words::NEW_TASK) } else { button.row(NEW_HINT) };
        let side = cx.weak_entity();
        let button = button.on_click(move |_, _, cx| {
            // Панели уже нет — открывать некому.
            let _ = side.update(cx, |side, cx| side.write(cx));
        });
        div().flex().flex_col().flex_none().px(px(8.)).pt(px(6.)).pb(px(8.)).child(button)
    }

    /// Разделы, у которых есть экран.
    pub(super) fn nav(&self, compact: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let c = self.shared.theme(window);
        let state = self.shared.state.read(cx);
        let tasks = state.view().map(|v| v.sections.iter().map(|s| s.rows.len()).sum());
        let tasks = state.rooms().contains(&Room::Tasks).then_some(tasks);
        let clean = state.rooms().contains(&Room::Clean);
        let digest = state.rooms().contains(&Room::Digest);
        let queue = self.section("queue", Room::Queue, Icon::Queue, words::QUEUE, None, compact, c, cx);
        let tasks =
            tasks.map(|count| self.section("tasks", Room::Tasks, Icon::Tasks, words::TASKS, count, compact, c, cx));
        let clean = clean.then(|| self.section("clean", Room::Clean, Icon::Clean, words::CLEAN, None, compact, c, cx));
        let digest =
            digest.then(|| self.section("digest", Room::Digest, Icon::Digest, words::DIGEST, None, compact, c, cx));
        div().flex().flex_col().mb(px(12.)).child(queue).children(tasks).children(digest).children(clean)
    }

    /// Внизу панели, под лимитом: настройки — отдельное окно, а не экран этого.
    pub(super) fn settings(&self, compact: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let c = self.shared.theme(window);
        let hint = div().ml_auto().font_weight(FontWeight::NORMAL).text_size(px(size::SMALL)).text_color(c.dim);
        let row = reach(div().id("settings"), Role::Button, words::SETTINGS, c.blue.opacity(0.7))
            .flex()
            .items_center()
            .gap(px(9.))
            .h(px(28.))
            .rounded(px(radius::BUTTON_SMALL))
            .hover(move |d| d.bg(c.hl))
            .font_weight(FontWeight::MEDIUM)
            .text_size(px(size::FONT))
            .child(icon(Icon::Settings, 16., c.ink))
            .when(compact, |d| d.justify_center())
            .when(!compact, |d| d.px(px(9.)).child(words::SETTINGS).child(hint.child(SETTINGS_HINT)))
            .on_click(cx.listener(|side, _, _, cx| {
                crate::settings::open(&side.shared.state, side.shared.dark, cx);
            }));
        let row = match compact {
            true => tip::hint(row, &self.shared.tip, vec![words::SETTINGS.into()]),
            false => row,
        };
        // «Настроить» из макета: комната «Автоматика» стоит над настройками.
        let auto = self.shared.state.read(cx).rooms().contains(&Room::Auto).then(|| {
            let title = div().px(px(9.)).pb(px(3.)).text_size(px(size::SMALL)).text_color(c.dim);
            let room = self.section("auto", Room::Auto, Icon::Rule, words::AUTO, None, compact, c, cx);
            div().flex().flex_col().when(!compact, |d| d.child(title.child(words::SET_UP))).child(room)
        });
        div().flex_none().flex().flex_col().px(px(8.)).pb(px(8.)).children(auto).child(row)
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
        reach(div().id(id), Role::Button, name, c.blue.opacity(0.7))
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
