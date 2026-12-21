//! Слова агента в разметке Markdown — строками экрана. Сырые `**`, обратные кавычки и `|---|`
//! читать тяжело, а агент пишет ими каждый отчёт. Разбирается то немногое, что агенты пишут
//! на деле: заголовки, жирное, код, списки, таблицы; остальное остаётся текстом.

use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};

use crate::words;

const HEADING: Color = Color::LightBlue;
const CODE: Color = Color::Cyan;

/// Кусок текста одного вида.
type Piece = (String, Style);

/// Текст строками не шире `width`. Строка источника — строка или абзац экрана: агенты не
/// переносят строки посреди фразы.
pub fn lines(text: &str, width: usize) -> Vec<Line<'static>> {
    let width = width.max(1);
    let all: Vec<&str> = text.lines().collect();
    let mut out: Vec<Line<'static>> = Vec::new();
    let mut fence = false;
    let mut i = 0;
    while i < all.len() {
        let line = all[i];
        let bare = line.trim();
        i += 1;
        if bare.starts_with("```") {
            fence = !fence;
            continue;
        }
        let pad = " ".repeat((line.len() - line.trim_start_matches(' ').len()).min(width / 2));
        if fence {
            out.extend(fill(vec![(bare.to_owned(), Style::new().fg(CODE))], &pad, &pad, width));
        } else if bare.is_empty() {
            gap(&mut out);
        } else if let Some(title) = heading(bare) {
            gap(&mut out);
            out.extend(fill(inline(&words::heading(title), Style::new().fg(HEADING).bold()), "", "", width));
        } else if bare.starts_with('|') {
            let mut rows = vec![bare];
            while i < all.len() && all[i].trim().starts_with('|') {
                rows.push(all[i].trim());
                i += 1;
            }
            out.extend(table(&rows, width));
        } else if rule(bare) {
            out.push(Line::from("─".repeat(width.min(40))).dim());
        } else {
            let (mark, rest) = item(bare);
            let first = format!("{pad}{mark}");
            let next = " ".repeat(first.chars().count().min(width / 2));
            out.extend(fill(inline(rest, Style::new()), &first, &next, width));
        }
    }
    while out.last().is_some_and(|l| l.width() == 0) {
        out.pop();
    }
    out
}

/// Текст без раздела с этим заголовком: например, без вопроса, который уже показан отдельно.
pub fn without(text: &str, title: &str) -> String {
    let mut out = Vec::new();
    let mut skip = false;
    for line in text.lines() {
        if let Some(name) = heading(line.trim()) {
            skip = name.eq_ignore_ascii_case(title);
        }
        if !skip {
            out.push(line);
        }
    }
    out.join("\n")
}

/// Пустая строка перед абзацем или заголовком, но не две подряд и не в начале.
fn gap(out: &mut Vec<Line<'static>>) {
    if out.last().is_some_and(|l| l.width() > 0) {
        out.push(Line::default());
    }
}

fn heading(bare: &str) -> Option<&str> {
    let hashes = bare.chars().take_while(|c| *c == '#').count();
    let rest = bare[hashes..].strip_prefix(' ')?;
    (1..=6).contains(&hashes).then(|| rest.trim().trim_end_matches('#').trim_end())
}

fn rule(bare: &str) -> bool {
    let first = bare.chars().next().unwrap_or(' ');
    let marks = bare.chars().filter(|c| !c.is_whitespace()).count();
    matches!(first, '-' | '*' | '_') && marks >= 3 && bare.chars().all(|c| c == first || c.is_whitespace())
}

/// Знак пункта списка и текст после него.
fn item(bare: &str) -> (String, &str) {
    if let Some(rest) = bare.strip_prefix("- ").or_else(|| bare.strip_prefix("* ")).or_else(|| bare.strip_prefix("+ "))
    {
        return ("• ".into(), rest);
    }
    let digits = bare.chars().take_while(char::is_ascii_digit).count();
    let after = &bare[digits..];
    match after.strip_prefix(". ").or_else(|| after.strip_prefix(") ")) {
        Some(rest) if digits > 0 => (format!("{}. ", &bare[..digits]), rest),
        _ => (String::new(), bare),
    }
}

/// Жирное и код внутри строки. Непарная звёздочка или кавычка остаётся как есть.
fn inline(text: &str, base: Style) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    let mut now = String::new();
    let mut bold = false;
    let mut rest = text;
    let style = |bold: bool| if bold { base.bold() } else { base };
    while let Some(c) = rest.chars().next() {
        if let Some(after) = rest.strip_prefix('`')
            && let Some(end) = after.find('`')
        {
            out.push((std::mem::take(&mut now), style(bold)));
            out.push((after[..end].to_owned(), style(bold).fg(CODE)));
            rest = &after[end + 1..];
            continue;
        }
        if let Some(after) = rest.strip_prefix("**")
            && (bold || after.contains("**"))
        {
            out.push((std::mem::take(&mut now), style(bold)));
            bold = !bold;
            rest = after;
            continue;
        }
        if let Some(after) = rest.strip_prefix('\\')
            && let Some(next) = after.chars().next().filter(char::is_ascii_punctuation)
        {
            now.push(next);
            rest = &after[next.len_utf8()..];
            continue;
        }
        now.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out.push((now, style(bold)));
    out.retain(|(t, _)| !t.is_empty());
    out
}

fn wide(text: &str) -> usize {
    Span::raw(text).width()
}

/// Переносит по словам: первая строка начинается с `first`, следующие — с `next`. Слово может
/// состоять из кусков разного вида; слово длиннее строки режется.
fn fill(pieces: Vec<Piece>, first: &str, next: &str, width: usize) -> Vec<Line<'static>> {
    let mut words: Vec<Vec<Piece>> = Vec::new();
    let mut open = false;
    for (text, style) in pieces {
        for (k, part) in text.split(' ').enumerate() {
            open &= k == 0;
            if part.is_empty() {
                continue;
            }
            match words.last_mut().filter(|_| open) {
                Some(word) => word.push((part.to_owned(), style)),
                None => words.push(vec![(part.to_owned(), style)]),
            }
            open = true;
        }
    }
    let mut out = Vec::new();
    let mut line: Vec<Span<'static>> = vec![Span::raw(first.to_owned())];
    let (mut used, mut start) = (wide(first), wide(first));
    for word in words {
        let size: usize = word.iter().map(|(t, _)| wide(t)).sum();
        if used > start && used + 1 + size > width {
            out.push(Line::from(std::mem::take(&mut line)));
            line.push(Span::raw(next.to_owned()));
            (used, start) = (wide(next), wide(next));
        } else if used > start {
            line.push(" ".into());
            used += 1;
        }
        for (text, style) in word {
            let mut now = String::new();
            for c in text.chars() {
                let size = wide(c.encode_utf8(&mut [0; 4]));
                if used > start && used + size > width {
                    line.push(Span::styled(std::mem::take(&mut now), style));
                    out.push(Line::from(std::mem::take(&mut line)));
                    line.push(Span::raw(next.to_owned()));
                    (used, start) = (wide(next), wide(next));
                }
                now.push(c);
                used += size;
            }
            line.push(Span::styled(now, style));
        }
    }
    out.push(Line::from(line));
    out
}

/// Таблица столбцами, а если не влезает — строка таблицы пунктом, ячейки через тире.
fn table(rows: &[&str], width: usize) -> Vec<Line<'static>> {
    let cells = |row: &str| -> Vec<Vec<Piece>> {
        let inner = row.strip_prefix('|').unwrap_or(row);
        let inner = inner.strip_suffix('|').unwrap_or(inner);
        inner.split('|').map(|c| inline(c.trim(), Style::new())).collect()
    };
    let line = |row: &str| {
        row.trim_matches('|').split('|').all(|c| {
            let c = c.trim();
            !c.is_empty() && c.chars().all(|ch| matches!(ch, '-' | ':'))
        })
    };
    let head = rows.len() > 1 && line(rows[1]);
    let body: Vec<Vec<Vec<Piece>>> = rows.iter().filter(|r| !line(r)).map(|r| cells(r)).collect();
    let size = |cell: &[Piece]| cell.iter().map(|(t, _)| wide(t)).sum::<usize>();
    let n = body.iter().map(Vec::len).max().unwrap_or(0);
    let mut cols = vec![0; n];
    for row in &body {
        for (k, cell) in row.iter().enumerate() {
            cols[k] = cols[k].max(size(cell));
        }
    }
    let strong = |r: usize, s: Style| if head && r == 0 { s.bold() } else { s };
    let mut out = Vec::new();
    if cols.iter().sum::<usize>() + 3 * n.saturating_sub(1) <= width {
        for (r, row) in body.iter().enumerate() {
            let mut spans = Vec::new();
            for (k, &col) in cols.iter().enumerate() {
                if k > 0 {
                    spans.push(" │ ".dim());
                }
                let cell = row.get(k).map_or(&[][..], Vec::as_slice);
                spans.extend(cell.iter().map(|(t, s)| Span::styled(t.clone(), strong(r, *s))));
                if k + 1 < n {
                    spans.push(" ".repeat(col - size(cell)).into());
                }
            }
            out.push(Line::from(spans));
            if head && r == 0 {
                out.push(Line::from(cols.iter().map(|c| "─".repeat(*c)).collect::<Vec<_>>().join("─┼─")).dim());
            }
        }
        return out;
    }
    for (r, row) in body.iter().enumerate() {
        let mut pieces = Vec::new();
        for (k, cell) in row.iter().enumerate() {
            if k > 0 {
                pieces.push((" — ".to_owned(), Style::new().dim()));
            }
            pieces.extend(cell.iter().map(|(t, s)| (t.clone(), strong(r, *s))));
        }
        let mark = if head && r == 0 { "" } else { "• " };
        out.extend(fill(pieces, mark, "  ", width));
    }
    out
}
