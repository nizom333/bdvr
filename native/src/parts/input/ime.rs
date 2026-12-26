//! Разговор с системой ввода: она считает в UTF-16 и может держать часть текста несобранной.
use std::ops::Range;

use gpui::{Bounds, Context, EntityInputHandler, Pixels, Point, UTF16Selection, Window, point, size};

use super::Input;

fn to16(text: &str, at: usize) -> usize {
    text[..at].encode_utf16().count()
}

/// Смещение внутри буквы или за концом округляется до ближайшей границы после него.
fn from16(text: &str, at: usize) -> usize {
    let mut seen = 0;
    for (i, ch) in text.char_indices() {
        if seen >= at {
            return i;
        }
        seen += ch.len_utf16();
    }
    text.len()
}

impl Input {
    fn range16(&self, range: &Range<usize>) -> Range<usize> {
        to16(&self.text, range.start)..to16(&self.text, range.end)
    }

    fn range8(&self, range: &Range<usize>) -> Range<usize> {
        let start = from16(&self.text, range.start);
        start..from16(&self.text, range.end).max(start)
    }
}

impl EntityInputHandler for Input {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range8(&range);
        actual.replace(self.range16(&range));
        Some(self.text[range].to_owned())
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: self.range16(&self.sel), reversed: self.reversed })
    }

    fn set_selected_text_range(&mut self, range: Range<usize>, window: &mut Window, cx: &mut Context<Self>) {
        (self.sel, self.reversed) = (self.range8(&range), false);
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(to16(&self.text, self.text.len()))
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|r| self.range16(r))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range.map(|r| self.range8(&r)).or(self.marked.clone()).unwrap_or(self.sel.clone());
        let text = self.clean(text);
        self.replace(range, &text, window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        new: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range.map(|r| self.range8(&r)).or(self.marked.clone()).unwrap_or(self.sel.clone());
        if self.marked.is_none() {
            self.history.keep(&self.text, &self.sel);
        }
        let new = self.clean(new);
        self.text.replace_range(range.clone(), &new);
        let end = range.start + new.len();
        self.marked = (!new.is_empty()).then_some(range.start..end);
        let inside = |at: usize| range.start + from16(&new, at);
        self.sel = selected.map_or(end..end, |s| inside(s.start)..inside(s.end));
        (self.reversed, self.goal, self.follow) = (false, None, true);
        self.changed(window, cx);
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let laid = self.laid.as_ref().filter(|l| l.text == self.text)?;
        let start = self.range8(&range).start;
        let at = laid.position(start);
        Some(Bounds::new(point(laid.origin.x + at.x, laid.origin.y + at.y), size(gpui::px(1.), laid.line)))
    }

    fn character_index_for_point(&mut self, at: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        let laid = self.laid.as_ref().filter(|l| l.text == self.text)?;
        Some(to16(&self.text, laid.at(at)))
    }
}
