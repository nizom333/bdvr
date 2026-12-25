//! Черновик разбора находок: список пунктов и пункт целиком. Что уйдёт в задачи, решает человек.

use std::collections::BTreeSet;

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style, Stylize};
use ratatui::text::Line;
use ratatui::widgets::{List, ListItem, ListState, Paragraph};

use super::{Action, BESIDE, PAGE, READABLE, Shot, Ui, clean, cut, frame, wrap};
use crate::bug;
use crate::found::{Entry, Kind};
use crate::keys;
use crate::words;

/// Открытый черновик.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Review {
    /// Номер выбранного пункта в черновике.
    pub number: usize,
    /// Виден один пункт, целиком.
    pub open: bool,
    /// Название, которое правят.
    pub title: Option<String>,
}

/// Пункты, что ещё не стали задачами и чьи находки на месте, с номерами черновика.
pub(super) fn live(shot: &Shot) -> Vec<(usize, &Entry)> {
    let here: BTreeSet<u64> = shot.notes.iter().map(|f| f.id).collect();
    let all = shot.draft.iter().enumerate().map(|(i, e)| (i + 1, e));
    all.filter(|(_, e)| e.taken.is_none() && e.findings.iter().any(|n| here.contains(n))).collect()
}

/// Сколько находок записано после разбора.
pub(super) fn late(shot: &Shot) -> usize {
    let sorted: BTreeSet<u64> = shot.draft.iter().flat_map(|e| e.findings.iter().copied()).collect();
    shot.notes.iter().filter(|f| !sorted.contains(&f.id)).count()
}

/// Пока не сказано иное, берётся всё, кроме вопросов, как по `--take all`.
fn picked(entry: &Entry) -> bool {
    entry.picked.unwrap_or(entry.kind != Kind::Question)
}

/// Где в `all` выбранный; пропавшего заменяет первый.
fn at(review: &Review, all: &[(usize, &Entry)]) -> usize {
    all.iter().position(|(n, _)| *n == review.number).unwrap_or(0)
}

impl Ui {
    /// `N`: готовый черновик открывается, иначе разбор со второго нажатия.
    pub(super) fn sort_or_review(&mut self, shot: &Shot, confirm: Option<String>) -> Option<Action> {
        if shot.sorting {
            self.flash = Some(words::SORTING.into());
        } else if let Some(&(number, _)) = live(shot).first() {
            self.review = Some(Review { number, ..Review::default() });
            (self.attached, self.whole, self.back) = (None, false, 0);
        } else {
            return self.sort(shot, confirm);
        }
        None
    }

    fn sort(&mut self, shot: &Shot, confirm: Option<String>) -> Option<Action> {
        if shot.sorting {
            self.flash = Some(words::SORTING.into());
        } else if shot.found == 0 {
            self.flash = Some(words::NOTHING_FOUND.into());
        } else if confirm.as_deref() == Some(SORT) {
            return Some(Action::Sort);
        } else {
            let key = shot.key("found").to_ascii_uppercase();
            (self.flash, self.confirm) = (Some(words::sort_ask(shot.found, key)), Some(SORT.into()));
        }
        None
    }

    pub(super) fn reviewing(&mut self, key: KeyEvent, shot: &Shot) -> Option<Action> {
        let all = live(shot);
        let review = self.review.as_mut()?;
        if all.is_empty() {
            self.review = None;
            return None;
        }
        let here = at(review, &all);
        let (number, entry) = all[here];
        review.number = number;
        let edit = |entry: Entry| Some(Action::Draft { number, entry });
        if let Some(title) = review.title.as_mut() {
            self.flash = None;
            match key.code {
                KeyCode::Esc => review.title = None,
                KeyCode::Backspace => drop(title.pop()),
                KeyCode::Char(c) => title.push(c),
                KeyCode::Enter => {
                    let said = words::title(&bug::redact(&bug::clean(&review.title.take()?)));
                    return (!said.is_empty()).then(|| edit(Entry { title: said, ..entry.clone() }))?;
                }
                _ => {}
            }
            return None;
        }
        let code = keys::pressed(&shot.files, key.code);
        // Свои клавиши действий здесь не действуют, поэтому `e` и `d` читаются как нажаты.
        let raw = match key.code {
            KeyCode::Char(c) => Some(keys::latin(c)),
            _ => None,
        };
        let confirm = self.confirm.take();
        self.flash = None;
        match code {
            KeyCode::Esc if confirm.is_some() => {}
            KeyCode::Esc if review.open => (review.open, self.back) = (false, 0),
            KeyCode::Esc => self.review = None,
            KeyCode::Char('q') => return Some(Action::Quit),
            KeyCode::Up | KeyCode::Char('k') => {
                (review.number, self.back) = (all[here.saturating_sub(1)].0, 0);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                (review.number, self.back) = (all[(here + 1).min(all.len() - 1)].0, 0);
            }
            KeyCode::Enter | KeyCode::Right | KeyCode::Char('l') => (review.open, self.back) = (true, 0),
            KeyCode::Left | KeyCode::Char('h') => (review.open, self.back) = (false, 0),
            KeyCode::PageUp => self.back = self.back.min(self.most.unwrap_or(u16::MAX)).saturating_sub(PAGE),
            KeyCode::PageDown => self.back = self.back.saturating_add(PAGE).min(self.most.unwrap_or(u16::MAX)),
            KeyCode::Char('?') => (self.help, self.help_from) = (true, 0),
            KeyCode::Char(' ') => return edit(Entry { picked: Some(!picked(entry)), ..entry.clone() }),
            KeyCode::Char('N') => return self.sort(shot, confirm),
            KeyCode::Char('s') => return self.take_draft(shot, &all, confirm),
            _ if raw == Some('e') => review.title = Some(entry.title.clone()),
            _ if raw == Some('d') => {
                let kind = match entry.kind {
                    Kind::Bug => Kind::Improvement,
                    Kind::Improvement => Kind::Question,
                    Kind::Question => Kind::Bug,
                };
                return edit(Entry { kind, ..entry.clone() });
            }
            _ => {}
        }
        None
    }

    /// Задачи заводятся вторым нажатием.
    fn take_draft(&mut self, shot: &Shot, all: &[(usize, &Entry)], confirm: Option<String>) -> Option<Action> {
        let numbers: Vec<usize> = all.iter().filter(|(_, e)| picked(e)).map(|(n, _)| *n).collect();
        if numbers.is_empty() {
            self.flash = Some(words::NOTHING_PICKED.into());
            return None;
        }
        // Вопрос помнит сами пункты: черновик могли заменить, пока человек думал.
        let entries: Vec<&Entry> = numbers.iter().filter_map(|n| shot.draft.get(n - 1)).collect();
        let asked = format!("take {numbers:?} {entries:?}");
        if confirm.as_ref() == Some(&asked) {
            return Some(Action::Take { numbers });
        }
        (self.flash, self.confirm) = (Some(words::take_ask(numbers.len(), shot.key("start"))), Some(asked));
        None
    }

    /// Клавиши черновика для нижней строки: важность, клавиша и подпись.
    pub(super) fn review_hints(&self, shot: &Shot) -> Vec<(u8, String, String)> {
        let open = self.review.as_ref().is_some_and(|r| r.open);
        let start = shot.key("start").to_string();
        let keys = [
            (2, "↑↓", "выбор"),
            (1, "Пробел", "отметить"),
            (2, if open { "←" } else { "Enter" }, if open { "к списку" } else { "открыть" }),
            (3, "e", "название"),
            (3, "d", "вид"),
            (0, start.as_str(), "завести задачи"),
            (4, "Esc", "назад"),
        ];
        keys.iter().map(|(weight, key, what)| (*weight, (*key).to_owned(), (*what).to_owned())).collect()
    }
}

const SORT: &str = "sort";

pub(super) fn draw(f: &mut Frame, area: Rect, shot: &Shot, ui: &mut Ui) {
    let all = live(shot);
    let Some(review) = ui.review.as_mut().filter(|_| !all.is_empty()) else { return };
    let here = at(review, &all);
    review.number = all[here].0;
    let (open, wide) = (review.open, area.width >= BESIDE);
    let item = |f: &mut Frame, area: Rect, ui: &mut Ui| draw_item(f, area, shot, ui, all[here]);
    if open {
        item(f, area, ui);
    } else if wide {
        let [side, body] = Layout::horizontal([Constraint::Percentage(55), Constraint::Fill(1)]).areas(area);
        draw_list(f, side, &all, here);
        item(f, body, ui);
    } else {
        draw_list(f, area, &all, here);
    }
}

fn draw_list(f: &mut Frame, area: Rect, all: &[(usize, &Entry)], here: usize) {
    let count = all.iter().filter(|(_, e)| picked(e)).count();
    let block = frame().title(words::draft_title(all.len(), count));
    // Две колонки рамки и отметка с отступом.
    let room = usize::from(area.width.saturating_sub(8));
    let rows = all.iter().map(|(number, entry)| {
        let said = words::found_entry(*number, entry);
        let line = cut(said.lines().next().unwrap_or_default(), room);
        let row = ListItem::new(format!("{} {line}", if picked(entry) { "[x]" } else { "[ ]" }));
        if picked(entry) { row } else { row.style(Style::new().add_modifier(Modifier::DIM)) }
    });
    let list = List::new(rows).block(block).highlight_symbol("▌ ").highlight_style(Style::new().bold());
    f.render_stateful_widget(list, area, &mut ListState::default().with_selected(Some(here)));
}

fn draw_item(f: &mut Frame, area: Rect, shot: &Shot, ui: &mut Ui, (number, entry): (usize, &Entry)) {
    let block = frame().title(words::entry_title(number));
    let inside = block.inner(area);
    f.render_widget(block, area);
    let width = usize::from(inside.width.min(READABLE));
    let folded = |text: &str| wrap(&clean(text), width).into_iter().map(Line::from).collect::<Vec<_>>();
    let mut out: Vec<Line> = Vec::new();
    for (i, line) in words::found_entry(number, entry).lines().enumerate() {
        let lines = folded(line.trim_start());
        out.extend(lines.into_iter().map(|l| if i == 0 { l.bold() } else { l }));
    }
    for one in shot.notes.iter().filter(|f| entry.findings.contains(&f.id)) {
        out.extend([Line::default(), Line::from(words::finding_head(one.id).bold())]);
        out.extend(one.text.lines().flat_map(&folded));
        out.extend(one.shots.iter().flat_map(|s| folded(&words::finding_shot(&s.path))));
    }
    let most = u16::try_from(out.len()).unwrap_or(u16::MAX).saturating_sub(inside.height);
    ui.most = Some(most);
    f.render_widget(Paragraph::new(out).scroll((ui.back.min(most), 0)), inside);
}
