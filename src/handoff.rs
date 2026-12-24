//! Записка следующей задаче: что сделала влитая и какие файлы тронула. Без модели — из отчёта
//! сессии и git, чтобы следующая сессия не искала заново, где это лежит.

use crate::forest::Forest;

/// Сколько файлов назвать: записка — одна строка, остальное открывают отдельно.
const FILES: usize = 3;
/// Длиннее строка итога уже не строка.
const SUMMARY: usize = 200;

/// Кому записка: открытые задачи, которые ждали эту, а если таких нет — её открытый эпик.
pub fn heirs<'a>(forest: &'a Forest, issue: &str) -> Vec<&'a str> {
    let open = |id: &&str| forest.get(id).is_some_and(|x| !x.closed());
    let waiting: Vec<&str> = forest.blocks(issue).into_iter().filter(open).collect();
    if !waiting.is_empty() {
        return waiting;
    }
    let parent = forest.get(issue).map(|x| x.parent.as_str()).filter(|p| !p.is_empty());
    parent.and_then(|p| forest.get(p)).map(|x| x.id.as_str()).filter(open).into_iter().collect()
}

/// Начало записки о задаче: по нему вторая такая же не дописывается.
pub fn mark(issue: &str) -> String {
    format!("Done in {issue} ")
}

/// Текст записки в одну строку; `None` — сказать нечего.
pub fn note(issue: &str, title: &str, report: &str, files: &[String]) -> Option<String> {
    let said = summary(report);
    if said.is_none() && files.is_empty() {
        return None;
    }
    let title: String = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = format!("{}({title})", mark(issue));
    if let Some(said) = said {
        out.push_str(&format!(": {}", said.trim_end_matches('.')));
    }
    if !files.is_empty() {
        let more = files.len().saturating_sub(FILES);
        let more = if more > 0 { format!(" and {more} more") } else { String::new() };
        out.push_str(&format!(". Files: {}{more}", files[..files.len().min(FILES)].join(", ")));
    }
    Some(format!("{out}. Details: `bdvr log {issue}`"))
}

/// Первая строка раздела «Why» отчёта, а без него — «Changed», без маркеров списка.
pub fn summary(report: &str) -> Option<String> {
    let first = |name| {
        let mut lines = report.lines().skip_while(|l| !is_heading(l, name)).skip(1);
        let mut section = lines.by_ref().take_while(|l| !l.trim_start().starts_with('#'));
        section.find_map(|l| {
            Some(l.trim().trim_start_matches(['-', '*', '•']).trim()).filter(|l| !l.is_empty()).map(str::to_owned)
        })
    };
    let line = first("why").or_else(|| first("changed"))?;
    Some(match line.char_indices().nth(SUMMARY) {
        Some((end, _)) => format!("{}…", &line[..end]),
        None => line,
    })
}

fn is_heading(line: &str, name: &str) -> bool {
    let l = line.trim();
    l.starts_with('#') && l.trim_start_matches('#').trim().trim_end_matches(':').eq_ignore_ascii_case(name)
}
