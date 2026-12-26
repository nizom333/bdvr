//! Канбан: те же строки списка колонками. Что в какой колонке, решает [`list::board`].

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Style, Stylize};
use ratatui::text::Line;
use ratatui::widgets::{Block, BorderType, Paragraph};

use super::{BESIDE, MARKED, Shot, Ui, clean, cut, cut_words, question, wrap};
use crate::list::{self, Column, Mark, Row};
use crate::spans::{self, Phase};
use crate::theme::{WARN, WORK};
use crate::words;

/// Уже этого название в карточке не прочесть.
const NARROWEST: u16 = 20;

/// Что стоит в колонке сверху вниз.
enum Item {
    /// Название нижней части колонки.
    Part(&'static str),
    Card(usize),
    /// «▸ раньше N».
    More(usize, usize, bool),
}

struct Stack {
    column: Column,
    count: usize,
    items: Vec<Item>,
}

fn stacks(rows: &[Row]) -> Vec<Stack> {
    let stack = |column| {
        let mut items = Vec::new();
        let (mut count, mut earlier, mut part) = (0, None, "");
        for (i, row) in rows.iter().enumerate().filter(|(_, r)| Column::of(r.key().1) == Some(column)) {
            if let Row::More { count: n, open, .. } = row {
                earlier = Some(*n);
                items.push(Item::More(i, *n, *open));
                continue;
            }
            let under = row.key().1;
            if under != part {
                part = under;
                let name = match under {
                    list::OWN => Some(words::BOARD_OWN),
                    list::OUTSIDE => Some(words::BOARD_OUTSIDE),
                    _ => None,
                };
                items.extend(name.map(Item::Part));
            }
            // Свёрнутые под «раньше» уже посчитаны им.
            count += usize::from(earlier.is_none());
            items.push(Item::Card(i));
        }
        Stack { column, count: count + earlier.unwrap_or(0), items }
    };
    Column::ALL.map(stack).into()
}

fn head(stack: &Stack) -> String {
    format!("{} {}", words::column(stack.column), stack.count)
}

pub(super) fn draw(f: &mut Frame, mut area: Rect, shot: &Shot, ui: &Ui, rows: &[Row], at: Option<usize>) {
    if !ui.view.find.is_empty() {
        let [said, rest] = Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(area);
        f.render_widget(Line::from(format!(" поиск «{}»", cut(&ui.view.find, 40))).dim(), said);
        area = rest;
    }
    let stacks = stacks(rows);
    let chosen = at.and_then(|i| rows.get(i)).and_then(|r| Column::of(r.key().1));
    // Узко: пустые колонки сжимаются до заголовка.
    let squeeze = area.width < BESIDE;
    let slim = |s: &Stack| squeeze && s.items.is_empty();
    let taken: u16 = stacks.iter().filter(|s| slim(s)).map(|s| head(s).chars().count() as u16 + 2).sum();
    let full = stacks.iter().filter(|s| !slim(s)).count() as u16;
    if squeeze && full > 0 && area.width.saturating_sub(taken) / full < NARROWEST {
        let [tabs, body] = Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(area);
        let shown = chosen.unwrap_or(Column::Yours);
        let mut line = Line::from(" ‹ ");
        for s in &stacks {
            let said = head(s);
            line.push_span(if s.column == shown { format!("[{said}]").bold() } else { format!(" {said} ").dim() });
        }
        line.push_span(" ›");
        // Все названия не уместились: остаётся выбранное.
        if line.width() > usize::from(tabs.width) {
            let s = stacks.iter().find(|s| s.column == shown);
            line = Line::from(format!(" ‹ {} ›", s.map(head).unwrap_or_default()).bold());
        }
        f.render_widget(line, tabs);
        if let Some(s) = stacks.iter().find(|s| s.column == shown) {
            column(f, body, shot, ui, rows, s, at);
        }
        return;
    }
    let widths = stacks
        .iter()
        .map(|s| if slim(s) { Constraint::Length(head(s).chars().count() as u16 + 2) } else { Constraint::Fill(1) });
    let areas = Layout::horizontal(widths).split(area);
    for (s, area) in stacks.iter().zip(areas.iter()) {
        let [title, body] = Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(*area);
        let said = format!(" {}", head(s));
        let said = cut(&said, usize::from(title.width));
        f.render_widget(
            Line::from(if chosen == Some(s.column) { said.bold().underlined() } else { said.bold() }),
            title,
        );
        column(f, body, shot, ui, rows, s, at);
    }
}

/// Карточки колонки. Не уместившиеся листаются за выбранной, и колонка говорит, сколько их ниже и выше.
fn column(f: &mut Frame, area: Rect, shot: &Shot, ui: &Ui, rows: &[Row], stack: &Stack, at: Option<usize>) {
    let inner = usize::from(area.width).saturating_sub(2);
    let drawn: Vec<(Vec<Line>, u16)> = stack
        .items
        .iter()
        .map(|item| match item {
            Item::Card(i) => {
                let lines = card(shot, ui, &rows[*i], inner);
                let height = lines.len() as u16 + 2;
                (lines, height)
            }
            _ => (Vec::new(), 1),
        })
        .collect();
    let chosen = stack.items.iter().position(|item| match item {
        Item::Card(i) | Item::More(i, ..) => at == Some(*i),
        Item::Part(_) => false,
    });
    // Сколько влезает с `from`, если внизу при остатке нужна строка «ещё».
    let fits = |from: usize| {
        let room = area.height.saturating_sub(u16::from(from > 0));
        let count = |room: u16| {
            let mut used = 0;
            drawn[from..]
                .iter()
                .take_while(|(_, h)| {
                    used += h;
                    used <= room
                })
                .count()
        };
        let all = count(room);
        if from + all == drawn.len() { all } else { count(room.saturating_sub(1)) }
    };
    let mut from = 0;
    if let Some(chosen) = chosen {
        while from < chosen && from + fits(from) <= chosen {
            from += 1;
        }
    }
    // Даже не уместившуюся целиком первую показываем обрезанной: пустая колонка соврала бы.
    let to = from + fits(from).max(usize::from(from < drawn.len()));
    let cards = |range: &[Item]| {
        range
            .iter()
            .map(|i| match i {
                Item::Card(_) => 1,
                _ => 0,
            })
            .sum::<usize>()
    };
    let mut y = area.y;
    let line = |f: &mut Frame, y: u16, line: Line| {
        if y < area.bottom() {
            f.render_widget(line, Rect { y, height: 1, ..area });
        }
    };
    let above = cards(&stack.items[..from]);
    if from > 0 {
        line(f, y, Line::from(format!(" {}", words::above(above))).dim());
        y += 1;
    }
    let below = cards(&stack.items[to..]);
    let bottom = area.bottom().saturating_sub(u16::from(below > 0));
    for (item, (lines, height)) in stack.items.iter().zip(drawn).skip(from).take(to - from) {
        let height = height.min(bottom.saturating_sub(y));
        let place = Rect { y, height, ..area };
        let selected = |i: &usize| at == Some(*i);
        match item {
            Item::Part(name) => line(f, y, Line::from(format!(" {name}")).dim()),
            Item::More(i, count, open) => {
                let said = Line::from(format!(" {} {}", if *open { "▾" } else { "▸" }, words::board_earlier(*count)));
                line(f, y, if selected(i) { said.reversed().bold() } else { said.dim() });
            }
            Item::Card(i) if height > 0 => {
                let Row::Task { mark, .. } = &rows[*i] else { continue };
                let color = match mark {
                    Mark::Yours => Style::new().fg(WARN),
                    Mark::Works => Style::new().fg(WORK),
                    _ => Style::new().dim(),
                };
                // Выбранную видно и без цвета: у неё толстая рамка.
                let border = if selected(i) { BorderType::Thick } else { BorderType::Rounded };
                let block = Block::bordered().border_type(border).border_style(color);
                f.render_widget(Paragraph::new(lines).block(block), place);
            }
            Item::Card(_) => {}
        }
        y += height;
    }
    if below > 0 {
        line(f, area.bottom().saturating_sub(1), Line::from(format!(" {}", words::below(below))).dim());
    }
}

/// Номер и название до двух строк, под ним шаг и время, вопрос или то, чего задача ждёт.
fn card(shot: &Shot, ui: &Ui, row: &Row, width: usize) -> Vec<Line<'static>> {
    let Row::Task { id, number, title, under, words: said, .. } = row else { return Vec::new() };
    let mark = if ui.marked.contains(id) { MARKED } else { "" };
    let mut name = wrap(&clean(&format!("{mark}{number} {title}")), width.max(1));
    if name.len() > 2 {
        let rest = name.split_off(1).join(" ");
        name.push(cut_words(&rest, width));
    }
    let mut lines: Vec<Line> = name.into_iter().map(|l| Line::from(cut(&l, width)).bold()).collect();
    let note = match Column::of(under) {
        Some(Column::Works | Column::Checks) => step(shot, id, under, said),
        Some(Column::Done) => {
            let closed = shot.issue(id).and_then(|x| x.closed_at);
            closed.map_or_else(|| said.clone(), |at| words::done_at(shot.now.duration_since(at)))
        }
        _ => {
            let asked = question(shot, id).0;
            if asked.is_empty() { said.clone() } else { asked }
        }
    };
    lines.push(Line::from(cut(note.lines().next().unwrap_or_default(), width)).dim());
    lines
}

/// Шаг идущей задачи и сколько он длится.
fn step(shot: &Shot, id: &str, under: &str, said: &str) -> String {
    // Отложенной очередью и молчащей есть что сказать точнее шага.
    let plain = [words::AGENT_WORKS, words::QUEUE_CHECKS, words::TURN_OVER].contains(&said);
    let checks = Column::of(under) == Some(Column::Checks);
    // «проверки» не сказали бы, чего именно ждут.
    if said == words::REVIEWING {
        return said.to_owned();
    }
    let job = shot.queue.as_ref().and_then(|q| q.job(id));
    let Some(job) = job.filter(|_| plain || (checks && shot.parked(id).is_none())) else { return said.to_owned() };
    let marks = shot.marks(id);
    let last = marks.last();
    let phase = last.map_or(Phase::Works, |m| m.phase);
    // Вне колонки проверок отметку проверки оставила прерванная очередь.
    let phase = match (checks, phase) {
        (true, Phase::Accept | Phase::Merge) => phase,
        (true, _) => Phase::Checks,
        (false, Phase::Checks | Phase::Accept | Phase::Merge) => Phase::Works,
        (false, _) => phase,
    };
    let since = last.map_or(job.since, |m| m.at);
    let time = shot.now.duration_since(since) - spans::asleep(&shot.sleeps, since, shot.now);
    let latest = shot.journal(id).map(|j| clean(j.latest())).filter(|l| !checks && !l.trim().is_empty());
    let what = latest.unwrap_or_else(|| words::step(phase).to_owned());
    let time = words::lasted(time);
    format!("{} · {time}", cut(&what, 24))
}
