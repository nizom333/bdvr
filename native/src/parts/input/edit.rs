//! Границы букв и слов и память для отмены.
use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

/// Столько шагов отмены помнится.
const DEPTH: usize = 200;

/// Буква целиком, а не её часть: эмодзи из нескольких знаков — одна.
pub fn left(text: &str, at: usize) -> usize {
    text[..at].grapheme_indices(true).next_back().map_or(0, |(i, _)| i)
}

pub fn right(text: &str, at: usize) -> usize {
    text[at..].graphemes(true).next().map_or(text.len(), |g| at + g.len())
}

/// Начало буквы, внутри которой `at`.
pub fn snap(text: &str, at: usize) -> usize {
    text.grapheme_indices(true)
        .map(|(i, g)| (i, i + g.len()))
        .find(|&(i, end)| i < at && at < end)
        .map_or(at, |(i, _)| i)
}

pub fn word_left(text: &str, at: usize) -> usize {
    text.unicode_word_indices().take_while(|&(i, _)| i < at).last().map_or(0, |(i, _)| i)
}

pub fn word_right(text: &str, at: usize) -> usize {
    text.unicode_word_indices().map(|(i, w)| i + w.len()).find(|&end| end > at).unwrap_or(text.len())
}

/// Что выделяет двойной щелчок: слово или промежуток между словами.
pub fn word_at(text: &str, at: usize) -> Range<usize> {
    text.split_word_bound_indices()
        .map(|(i, w)| i..i + w.len())
        .find(|w| at < w.end)
        .unwrap_or_else(|| left(text, text.len())..text.len())
}

type Snapshot = (String, Range<usize>);

#[derive(Default)]
pub struct History {
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// Где кончился набор подряд: следующая буква там — тот же шаг отмены.
    typing: Option<usize>,
}

impl History {
    pub fn moved(&mut self) {
        self.typing = None;
    }

    pub fn before(&mut self, text: &str, sel: &Range<usize>, range: &Range<usize>, new: &str) {
        let letter = new.graphemes(true).count() == 1 && !new.trim().is_empty();
        if !(letter && range.is_empty() && self.typing == Some(range.start)) {
            self.keep(text, sel);
        }
        // Пробел начинает новый шаг: отменяется по словам.
        self.typing = letter.then_some(range.start + new.len());
    }

    /// Запоминает как есть.
    pub fn keep(&mut self, text: &str, sel: &Range<usize>) {
        self.undo.push((text.to_owned(), sel.clone()));
        if self.undo.len() > DEPTH {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.typing = None;
    }

    /// Назад или снова; `false` — дальше некуда.
    pub fn step(&mut self, again: bool, text: &mut String, sel: &mut Range<usize>) -> bool {
        let (from, to) = if again { (&mut self.redo, &mut self.undo) } else { (&mut self.undo, &mut self.redo) };
        // Отменённый набор букв оставляет шаг, равный тому, что и так есть.
        while let Some((was, at)) = from.pop() {
            if was != *text {
                to.push((std::mem::replace(text, was), std::mem::replace(sel, at)));
                self.typing = None;
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_and_words_are_whole() {
        let text = "Ўзбек o‘zbek 👨‍👩‍👧";
        let family = text.find('👨').unwrap_or_default();
        assert_eq!(left(text, text.len()), family);
        assert_eq!(right(text, family), text.len());
        assert_eq!(snap(text, family + 4), family);
        assert_eq!(word_right(text, 0), "Ўзбек".len());
        assert_eq!(&text[word_left(text, family)..family], "o‘zbek ");
        assert_eq!(&text[word_at(text, "Ўзбек o".len())], "o‘zbek");
        assert_eq!((left("", 0), right("", 0), word_left("", 0), word_at("", 0)), (0, 0, 0, 0..0));
    }
}
