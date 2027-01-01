//! Куда смотрит окно: раздел, выбранная строка и найденное поиском.
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, Context, FocusHandle, ScrollHandle, canvas};

use super::{Row, Settings};
use crate::parts::scroll;

/// Клавиатура и строки: по строке узнают, что под клавиатурой она, и выводят её из-под края.
#[derive(Default)]
pub(super) struct Keyboard {
    /// Опора фокуса строки; под пустым ключом — управление выбранной.
    anchors: RefCell<HashMap<&'static str, FocusHandle>>,
    /// Что под клавиатурой уже показано: колесо потом не дёргают назад.
    shown: Rc<RefCell<Option<FocusHandle>>>,
    /// Найдено клавишей: встать на управление строки, к которой прокрутят.
    pub(super) land: Rc<Cell<bool>>,
}

impl Settings {
    pub(super) fn anchor(&self, key: &'static str, cx: &App) -> FocusHandle {
        self.keyboard.anchors.borrow_mut().entry(key).or_insert_with(|| cx.focus_handle()).clone()
    }

    /// Запоминает, где настройка нарисована, и прокручивает к ней, когда просили или дошли клавишей.
    pub(super) fn watched<E: InteractiveElement + ParentElement>(&self, key: &'static str, row: E, cx: &App) -> E {
        let (anchor, control) = (self.anchor(key, cx), self.anchor("", cx));
        let (drawn, wanted, handle) = (Rc::clone(&self.drawn), Rc::clone(&self.wanted), self.scroll.handle.clone());
        let (shown, land) = (Rc::clone(&self.keyboard.shown), Rc::clone(&self.keyboard.land));
        let inside = anchor.clone();
        let seen = canvas(
            move |bounds, window, cx| {
                drawn.borrow_mut().insert(key, bounds);
                let asked = wanted.get() == Some(key);
                let under = window.focused(cx).filter(|f| inside.contains(f, window));
                let came = under.is_some() && *shown.borrow() != under;
                if came {
                    *shown.borrow_mut() = under;
                }
                if !asked && !came {
                    return;
                }
                if asked {
                    wanted.set(None);
                }
                if asked && land.take() {
                    let (row, control) = (inside.clone(), control.clone());
                    window.defer(cx, move |window, cx| {
                        let from = if row.contains(&control, window) { control } else { row };
                        window.focus(&from, cx);
                        window.focus_next(cx);
                        window.refresh();
                    });
                }
                scroll::reveal(&handle, &ScrollHandle::new(), bounds);
                window.defer(cx, |window, _| window.refresh());
            },
            |_, _, _, _| {},
        );
        row.track_focus(&anchor).child(seen.absolute().top_0().left_0().size_full())
    }

    pub(super) fn clear_search(&mut self, cx: &mut Context<Self>) {
        self.search.update(cx, |field, cx| field.set_text("", cx));
        self.scroll.handle.set_offset(Default::default());
        cx.notify();
    }

    pub(super) fn pick(&mut self, key: &'static str, cx: &mut Context<Self>) {
        (self.picked, self.catching) = (Some(key), None);
        cx.notify();
    }

    /// Открывает раздел, а с `row` — на этой строке.
    pub(super) fn go(&mut self, at: usize, row: Option<&'static str>, cx: &mut Context<Self>) {
        self.clear_search(cx);
        (self.at, self.picked, self.said, self.naming) = (at, row, None, None);
        self.undo_said = None;
        self.catching = None;
        self.wanted.set(row);
        self.reread_usage(cx);
        self.ready = Default::default();
        self.file = Default::default();
        self.reread_project(cx);
        cx.notify();
    }

    pub(super) fn open_found(&mut self, cx: &mut Context<Self>) {
        let rows = self.rows(cx);
        let chosen = rows.iter().find(|(_, r)| self.picked == Some(r.key)).or(rows.first());
        if let Some(&(at, row)) = chosen.filter(|_| !self.asked(cx).is_empty()) {
            self.keyboard.land.set(true);
            self.go(at, Some(row.key), cx);
        }
    }

    pub(super) fn walk(&mut self, by: isize, cx: &mut Context<Self>) {
        let rows = self.rows(cx);
        let now = rows.iter().position(|(_, r)| self.picked == Some(r.key));
        let next = now.map_or(0, |at| at.saturating_add_signed(by).min(rows.len().saturating_sub(1)));
        if let Some((_, row)) = rows.get(next) {
            self.wanted.set(Some(row.key));
            self.pick(row.key, cx);
        }
    }

    /// О какой строке говорят внизу.
    pub(super) fn told_about(&self, cx: &gpui::App) -> Option<&'static Row> {
        let rows = self.rows(cx);
        rows.iter().find(|(_, r)| self.picked == Some(r.key)).or(rows.first()).map(|(_, r)| *r)
    }
}
