//! Куда смотрит окно: раздел, выбранная строка и найденное поиском.
use gpui::Context;

use super::{Row, Settings};

impl Settings {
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
