//! Длинный ответ команды Bash: целиком в файл, агенту — начало, конец, строки с ошибками и путь.
//! Это хук `PostToolUse` сессии задачи (`session.long_output`). Упавшая команда идёт мимо: для неё
//! Claude Code зовёт другой хук, а тот ответ не заменяет (code.claude.com/docs/en/hooks).

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::ops::Range;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::{stop, study};

/// Сколько байт ответа Claude Code показывает сам (code.claude.com/docs/en/tools-reference).
const SHOWN: usize = 30_000;
/// Сколько строк после ошибки брать всегда: у паники Rust сообщение и обе стороны — на следующих.
const AFTER: usize = 5;
const BEFORE: usize = 2;
/// Из строки длиннее этого, когда все ошибки не помещаются, берётся кусок вокруг ошибки.
const LINE: usize = 1000;

/// Признаки ошибки в строке без учёта регистра. Лишняя строка дешевле пропущенной.
const ERRORS: [&str; 24] = [
    "error",
    "fail",
    "panic",
    "fatal",
    "exception",
    "traceback",
    "assert",
    "not ok",
    "denied",
    "not found",
    "cannot",
    "can't",
    "undefined",
    "segmentation",
    "killed",
    "timed out",
    "abort",
    "✗",
    "✘",
    "✕",
    "❌",
    "ошибк",
    "упал",
    "не прошл",
];

#[derive(Deserialize)]
struct Input {
    tool_use_id: String,
    transcript_path: PathBuf,
    tool_input: Call,
    tool_response: serde_json::Map<String, Value>,
}

#[derive(Deserialize)]
struct Call {
    command: String,
}

/// Команда хука для настроек запуска. `|| true`: без этой подкоманды прежняя сборка вышла бы с
/// кодом 2, а это сообщение об ошибке после каждого вызова.
pub fn command(program: &Path, limit: u32) -> String {
    format!("{} hook output {limit} || true", stop::quoted(program))
}

/// Что ответить Claude Code; `None` — ответ команды остаётся как есть. Так же при любой неудаче:
/// потерять его хуже, чем не сократить.
pub fn hook(input: &str, limit: usize) -> Option<String> {
    let input: Input = serde_json::from_str(input).ok()?;
    let mut response = input.tool_response;
    let field = |name: &str| response.get(name).and_then(Value::as_str);
    // Чтение файла агент просит целиком: по нему он будет править.
    if response.get("isImage") == Some(&Value::Bool(true)) || study::reads(&input.tool_input.command) {
        return None;
    }
    // Сверх `SHOWN` Claude Code уже сохранил всё сам, а в `stdout` — только начало.
    let native = field("persistedOutputPath").map(PathBuf::from);
    let full = match &native {
        Some(file) => String::from_utf8_lossy(&fs::read(file).ok()?).into_owned(),
        None => {
            let (out, err) = (field("stdout")?, field("stderr").unwrap_or_default());
            let gap = if out.is_empty() || err.is_empty() || out.ends_with('\n') { "" } else { "\n" };
            format!("{out}{gap}{err}")
        }
    };
    let size = full.chars().count();
    if size <= limit {
        return None;
    }
    let file = match &native {
        Some(file) => file.clone(),
        None => file_of(&input.transcript_path, &input.tool_use_id)?,
    };
    let text = shortened(&full, limit, &file, native.is_some())?;
    // Не короче на четверть — файл и повторное чтение не окупятся.
    if native.is_none() && text.chars().count() * 4 > size * 3 {
        return None;
    }
    if native.is_none() {
        save(&file, &full)?;
    }
    response.remove("persistedOutputPath");
    response.remove("persistedOutputSize");
    response.insert("stdout".into(), text.into());
    response.insert("stderr".into(), "".into());
    Some(json!({"hookSpecificOutput": {"hookEventName": "PostToolUse", "updatedToolOutput": response}}).to_string())
}

/// Рядом с тем, что Claude Code сохраняет сам: читать оттуда сессии уже разрешено.
fn file_of(transcript: &Path, call: &str) -> Option<PathBuf> {
    let plain = !call.is_empty() && call.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c));
    let session = transcript.extension().is_some().then(|| transcript.with_extension(""))?;
    plain.then(|| session.join("tool-results").join(format!("bdvr-{call}.txt")))
}

fn save(file: &Path, text: &str) -> Option<()> {
    fs::DirBuilder::new().recursive(true).mode(0o700).create(file.parent()?).ok()?;
    let mut out = OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(file).ok()?;
    out.write_all(text.as_bytes()).ok()
}

/// Начало, строки с ошибками и конец. `cut` — Claude Code показал бы только начало, поэтому
/// ошибки, что не поместились, называются числом; иначе такой ответ лучше не трогать — `None`.
fn shortened(full: &str, limit: usize, file: &Path, cut: bool) -> Option<String> {
    let head = front(full, limit / 5);
    let tail = back(full, limit * 2 / 5).max(head);
    let mut lines: Vec<(Range<usize>, &str)> = Vec::new();
    let mut at = 0;
    for line in full.split_inclusive('\n') {
        lines.push((at..at + line.len(), line.trim_end_matches(['\n', '\r'])));
        at += line.len();
    }
    let mut wanted = vec![false; lines.len()];
    let mut block = 0;
    for (i, (_, line)) in lines.iter().enumerate() {
        if is_error(line) {
            wanted[i.saturating_sub(BEFORE)..=i].fill(true);
            block = AFTER + 1;
        }
        // Дальше пяти строк блок тянется, пока идут отступы: стек, список упавших.
        if block > 1 || block == 1 && line.starts_with([' ', '\t']) {
            wanted[i] = true;
            block = (block - 1).max(1);
        } else {
            block = 0;
        }
    }
    // Строки, целиком попавшие в начало или конец, второй раз не нужны.
    let errors: Vec<usize> =
        (0..lines.len()).filter(|&i| wanted[i] && lines[i].0.end > head && lines[i].0.start < tail).collect();

    let path = file.display();
    let mut text = format!(
        "[bdvr: ответ длинный ({} знаков, {} строк), целиком он в {path}]\n{}",
        full.chars().count(),
        lines.len(),
        &full[..head]
    );
    // Место под пометки и под номера строк.
    let room = SHOWN.saturating_sub(head + (full.len() - tail) + 1000);
    let shown: Vec<String> = errors.iter().map(|&i| format!("{}: {}", i + 1, lines[i].1)).collect();
    let fits = shown.iter().map(|l| l.len() + 1).sum::<usize>() <= room;
    if !fits && !cut {
        return None;
    }
    let (mut first, mut last) = (shown.clone(), Vec::new());
    if !fits {
        let short: Vec<String> = errors.iter().map(|&i| format!("{}: {}", i + 1, around(lines[i].1))).collect();
        let half = |all: &mut dyn Iterator<Item = &String>| {
            let mut left = room / 2;
            all.take_while(|l| left.checked_sub(l.len() + 1).map(|rest| left = rest).is_some()).cloned().collect()
        };
        first = half(&mut short.iter());
        last = half(&mut short[first.len()..].iter().rev());
        last.reverse();
    }
    text.push_str("\n[… середина пропущена");
    text.push_str(if shown.is_empty() {
        "; строк с ошибками в ней нет …]"
    } else {
        "; строки с ошибками из неё: …]"
    });
    for line in &first {
        text.push('\n');
        text.push_str(line);
    }
    let lost = shown.len() - first.len() - last.len();
    if lost > 0 {
        text.push_str(&format!("\n[… ещё {lost} строк с ошибками не поместились: ищите их в {path} …]"));
    }
    for line in &last {
        text.push('\n');
        text.push_str(line);
    }
    text.push_str("\n[… конец ответа: …]\n");
    text.push_str(&full[tail..]);
    Some(text)
}

fn is_error(line: &str) -> bool {
    let lower = line.to_lowercase();
    // `E ` — так pytest помечает строки упавшей проверки.
    line.starts_with("E ") || ERRORS.iter().any(|e| lower.contains(e))
}

/// Конец начального куска: по границе строки, а у огромной строки — по знаку.
fn front(text: &str, most: usize) -> usize {
    let end = text.floor_char_boundary(most);
    text[..end].rfind('\n').filter(|&n| n > end / 2).map_or(end, |n| n + 1)
}

/// Начало конечного куска, так же.
fn back(text: &str, most: usize) -> usize {
    let start = text.ceil_char_boundary(text.len().saturating_sub(most));
    let half = start + (text.len() - start) / 2;
    text[start..].find('\n').map(|n| start + n + 1).filter(|&n| n < half).unwrap_or(start)
}

/// Длинная строка — кусок вокруг первой ошибки.
fn around(line: &str) -> &str {
    if line.len() <= LINE {
        return line;
    }
    let lower = line.to_lowercase();
    let found = ERRORS.iter().filter_map(|e| lower.find(e)).min().unwrap_or(0);
    let start = line.floor_char_boundary(found.saturating_sub(LINE / 2));
    &line[start..line.floor_char_boundary(start + LINE)]
}
