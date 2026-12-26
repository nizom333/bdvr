//! Что сейчас в окне, которому достанется команда: по этому она называется и бывает доступна.
use bdvr::list::Mark;
use bdvr::view::Row;
use bdvr_desk::act::{Act, Way};
use gpui::{AnyView, App, Window};

use super::undo;
use crate::app::Root;
use crate::parts::{FIELD, Shared};
use crate::popped::{Kind, Popped};
use crate::settings::Settings;
use crate::state::{Pane, Place, Room, State};
use crate::tasks::{By, WAYS, way_of};

pub struct Now<'a> {
    pub(super) cx: &'a App,
    pub(super) window: bool,
    /// Главное окно.
    pub(super) root: Option<&'a Root>,
    /// Главное или отдельное: у обоих есть выбранная задача и очередь.
    pub(super) shared: Option<&'a Shared>,
    pub(super) kind: Option<Kind>,
    pub(super) place: Option<&'a Place>,
    /// Поверх окна лист или меню.
    pub(super) covered: bool,
    /// Клавиатура у поля ввода.
    pub(super) field: bool,
}

impl<'a> Now<'a> {
    pub(crate) fn nowhere(cx: &'a App) -> Self {
        Self { cx, window: false, root: None, shared: None, kind: None, place: None, covered: false, field: false }
    }

    /// Окно, у которого своих команд нет.
    pub(crate) fn plain(window: &Window, cx: &'a App) -> Self {
        let field = window.context_stack().iter().any(|context| context.contains(FIELD));
        Self { window: true, field, ..Self::nowhere(cx) }
    }

    pub(crate) fn main(root: &'a Root, window: &Window, cx: &'a App) -> Self {
        Self { root: Some(root), ..Self::working(root.shared(), window, cx) }
    }

    pub(crate) fn popped(popped: &'a Popped, window: &Window, cx: &'a App) -> Self {
        Self { kind: Some(popped.kind()), ..Self::working(popped.shared(), window, cx) }
    }

    fn working(shared: &'a Shared, window: &Window, cx: &'a App) -> Self {
        let covered = shared.popups.read(cx).is_open();
        Self { shared: Some(shared), place: shared.state.read(cx).place(), covered, ..Self::plain(window, cx) }
    }

    /// Своей задачи у настроек нет, а отменить в них есть что.
    pub(crate) fn settings(settings: &'a Settings, window: &Window, cx: &'a App) -> Self {
        let covered = settings.covered(cx);
        Self { place: Some(settings.place()), covered, ..Self::plain(window, cx) }
    }

    pub(super) fn of(view: &AnyView, window: &Window, cx: &'a App) -> Self {
        if let Ok(root) = view.clone().downcast::<Root>() {
            Self::main(root.read(cx), window, cx)
        } else if let Ok(popped) = view.clone().downcast::<Popped>() {
            Self::popped(popped.read(cx), window, cx)
        } else if let Ok(settings) = view.clone().downcast::<Settings>() {
            Self::settings(settings.read(cx), window, cx)
        } else {
            Self::plain(window, cx)
        }
    }

    pub(super) fn state(&self) -> Option<&'a State> {
        Some(self.shared?.state.read(self.cx))
    }

    /// Верно ли это о состоянии окна; нет его — нет.
    pub(super) fn is(&self, ask: impl FnOnce(&State) -> bool) -> bool {
        self.state().is_some_and(ask)
    }

    pub(super) fn root_is(&self, ask: impl FnOnce(&Root, &App) -> bool) -> bool {
        self.root.is_some_and(|root| ask(root, self.cx))
    }

    pub(super) fn room(&self) -> Option<Room> {
        self.root.and(self.state()).map(State::room)
    }

    /// На экране не настоящее: поручать по нему нечего.
    pub(super) fn seeing(&self) -> bool {
        self.is(|s| s.seeing().is_some())
    }

    pub(super) fn undone(&self, again: bool) -> Option<String> {
        undo::next(&self.place?.project, again, self.cx)
    }

    /// Клавиатуре есть откуда копировать и куда вставлять: терминал умеет и то и другое.
    pub(super) fn text(&self) -> bool {
        let terminal = self.room() == Some(Room::Session) || self.kind == Some(Kind::Session);
        self.field || (terminal && !self.covered)
    }

    pub(super) fn pane(&self, pane: Pane) -> bool {
        self.room() == Some(Room::Queue) && self.is(|s| s.pane() == pane)
    }

    /// Так разложены «Задачи».
    pub(super) fn by(&self, by: By) -> bool {
        self.root_is(|root, cx| root.tasks().read(cx).by() == by)
    }

    /// О каких задачах команда: выбранная, а в «Задачах» — все выбранные.
    pub(super) fn rows(&self) -> Vec<&'a Row> {
        let Some(state) = self.state() else { return Vec::new() };
        match (self.room(), self.root, state.view()) {
            // Выбранной в очереди за формой новой задачи не видно.
            (Some(Room::Create), ..) => Vec::new(),
            (Some(Room::Tasks), Some(root), Some(view)) => {
                let find = |id: &String| undo::rows(view).find(|r| r.id == *id);
                root.tasks().read(self.cx).chosen().iter().filter_map(find).collect()
            }
            _ => state.row().into_iter().collect(),
        }
    }

    pub(super) fn row(&self) -> Option<&'a Row> {
        match self.rows()[..] {
            [one] => Some(one),
            _ => None,
        }
    }

    /// Выбранная задача стоит в очереди: у остальных своего окна нет.
    pub(super) fn queued(&self) -> bool {
        self.row().is_some_and(|row| self.is(|s| s.queued(&row.id)))
    }

    /// Поручение обо всех выбранных, если оно годится каждой.
    pub(super) fn each(&self, fits: fn(&Row) -> bool, act: fn(Vec<String>) -> Act) -> Option<Act> {
        let rows = self.rows();
        let fit = !rows.is_empty() && rows.iter().all(|r| fits(r));
        fit.then(|| act(rows.iter().map(|r| r.id.clone()).collect()))
    }

    pub(super) fn open(row: &Row) -> bool {
        row.mark != Mark::Done
    }

    pub(super) fn way(&self, way: Way) -> bool {
        let rows = self.rows();
        !rows.is_empty() && rows.iter().all(|r| Self::open(r) && WAYS[way_of(r)] == way)
    }
}
