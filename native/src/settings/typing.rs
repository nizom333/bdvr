//! Поля с текстом в строках: что в них поставить и когда набранное записать.
use bdvr::settings::Value;
use gpui::prelude::*;
use gpui::{Context, Entity, Focusable, Subscription, Window};

use super::edit::Said;
use super::{Control, Row, Settings, words};
use crate::parts::{Input, Typed};

pub(super) struct Field {
    pub input: Entity<Input>,
    _typed: Subscription,
    _left: Subscription,
}

fn text_of(value: &Value) -> String {
    match value {
        Value::Unset => String::new(),
        value => bdvr::words::shown(value),
    }
}

impl Settings {
    /// Поле строки: у текста и списка слов оно всегда, у выбора — пока набирают своё имя.
    pub(super) fn field(&mut self, row: &'static Row, window: &mut Window, cx: &mut Context<Self>) -> Entity<Input> {
        if let Some(field) = self.fields.get(row.key) {
            return field.input.clone();
        }
        let (name, hint) = match row.control {
            Control::Text(hint) => (row.title.to_owned(), hint),
            Control::Words(hint) => (words::add_to(row.title), hint),
            _ => (row.title.to_owned(), words::OWN_HINT),
        };
        let input = cx.new(|cx| Input::new(&self.shared, name, cx).placeholder(hint).bare());
        if matches!(row.control, Control::Text(_))
            && let Some(now) = self.seen(row)
        {
            input.update(cx, |input, cx| input.set_text(text_of(&now.value), cx));
        }
        let typed = cx.subscribe(&input, move |this: &mut Self, _, event: &Typed, cx| {
            if *event == Typed::Submit {
                this.commit(row, cx);
            }
        });
        let left = cx.on_blur(&input.focus_handle(cx), window, move |this, _, cx| this.commit(row, cx));
        self.fields.insert(row.key, Field { input: input.clone(), _typed: typed, _left: left });
        input
    }

    /// Забирает набранное в поле строки.
    pub(super) fn commit(&mut self, row: &'static Row, cx: &mut Context<Self>) {
        let Some(field) = self.fields.get(row.key).map(|f| f.input.clone()) else { return };
        let text = field.read(cx).text().trim().to_owned();
        let Some(now) = self.seen(row) else { return };
        match row.control {
            Control::Text(_) if text == text_of(&now.value) => {}
            Control::Text(_) if text.is_empty() => self.set(row, None, false, cx),
            Control::Text(_) => self.set_text(row, &text, cx),
            _ if text.is_empty() => self.naming = None,
            Control::Words(_) => {
                field.update(cx, |field, cx| field.set_text("", cx));
                let had = text_of(&now.value);
                let all = if had.is_empty() { text } else { format!("{had},{text}") };
                self.set_text(row, &all, cx);
            }
            _ => {
                self.naming = None;
                self.fields.remove(row.key);
                self.set_text(row, &text, cx);
            }
        }
        cx.notify();
    }

    /// Окно закрывают: набранное, но не отправленное, записать.
    pub(super) fn commit_all(&mut self, cx: &mut Context<Self>) {
        let rows = self.sections.iter().flat_map(|s| s.groups).flat_map(|g| g.rows);
        for row in rows.filter(|r| self.fields.contains_key(r.key)).collect::<Vec<_>>() {
            self.commit(row, cx);
        }
    }

    /// Ставит в поля то, что в файлах: пришло новое или в набранном отказано.
    pub(super) fn refill(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.refill) {
            return;
        }
        let refused = self.said.as_ref().filter(|(_, said)| matches!(said, Said::Refused(_))).map(|(key, _)| *key);
        let rows = self.sections.iter().flat_map(|s| s.groups).flat_map(|g| g.rows);
        for row in rows.filter(|r| matches!(r.control, Control::Text(_))) {
            let (Some(field), Some(now)) = (self.fields.get(row.key), self.seen(row)) else { continue };
            let (input, text) = (field.input.clone(), text_of(&now.value));
            // Под курсором человек набирает своё; отказанное прежним заменить можно и там.
            let typing = input.focus_handle(cx).is_focused(window) && refused != Some(row.key);
            if !typing && input.read(cx).text() != text {
                input.update(cx, |input, cx| input.set_text(text, cx));
            }
        }
    }
}
