//! Повторное чтение: агент снова читает строки, которые уже получил в этой сессии, а файл с тех пор
//! не менялся, — хук `PostToolUse` заменяет ответ короткой отметкой (`updatedToolOutput`,
//! code.claude.com/docs/en/hooks). Всё непонятное оставляется как есть: молчащий хук ничего не меняет.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{Read as _, Seek, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::words;

/// Длиннее этого Claude Code показывает сессии только начало (`BASH_MAX_OUTPUT_LENGTH`,
/// code.claude.com/docs/en/env-vars): такие строки она не видела.
const SHOWN: usize = 30_000;

#[derive(Deserialize)]
struct Input {
    session_id: String,
    hook_event_name: String,
    #[serde(default)]
    agent_id: Option<String>,
    #[serde(default)]
    cwd: PathBuf,
    #[serde(default)]
    tool_name: String,
    #[serde(default)]
    tool_input: Value,
    #[serde(default)]
    tool_response: Value,
}

/// Что видела одна сессия или её субагент: у каждого свой контекст.
#[derive(Default, Serialize, Deserialize)]
struct Memory {
    files: BTreeMap<PathBuf, Seen>,
}

#[derive(Default, Serialize, Deserialize)]
struct Seen {
    /// Отпечаток всего файла.
    version: u64,
    /// Виденные строки: отрезки по порядку, без пересечений.
    lines: Vec<(usize, usize)>,
}

impl Seen {
    fn covers(&self, from: usize, to: usize) -> bool {
        self.lines.iter().any(|&(a, b)| a <= from && to <= b)
    }

    fn add(&mut self, mut from: usize, mut to: usize) {
        self.lines.retain(|&(a, b)| {
            let apart = b + 1 < from || to + 1 < a;
            if !apart {
                (from, to) = (from.min(a), to.max(b));
            }
            apart
        });
        self.lines.push((from, to));
        self.lines.sort_unstable();
    }

    fn remove(&mut self, from: usize, to: usize) {
        let cut = |&(a, b): &(usize, usize)| {
            [(a, b.min(from.saturating_sub(1))), (a.max(to + 1), b)].into_iter().filter(|(a, b)| a <= b)
        };
        self.lines = self.lines.iter().flat_map(cut).collect();
    }
}

/// Строки какого файла просит вызов. `to` за концом файла — «до конца».
struct Asked {
    path: PathBuf,
    from: usize,
    to: usize,
}

/// Команда хуков `PostToolUse` и `PreCompact` для настроек запуска; `|| true` — как у [`crate::stop::command`].
pub fn command(program: &Path, board: &Path) -> String {
    let quoted = |p: &Path| format!("'{}'", p.display().to_string().replace('\'', r"'\''"));
    format!("{} hook seen {} || true", quoted(program), quoted(board))
}

/// Ответ хука на ввод Claude Code; `None` — ничего не менять. Не смог — тоже `None`.
pub fn hook(board: &Path, input: &str) -> Option<String> {
    let input: Input = serde_json::from_str(input).ok()?;
    let plain = |id: &str| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c));
    let dir = board.join("seen").join(Some(&input.session_id).filter(|id| plain(id))?);
    match input.hook_event_name.as_str() {
        // После сжатия прежних текстов в контексте нет — ни у кого, так проще и безопаснее.
        "PreCompact" => {
            let _ = fs::remove_dir_all(dir);
            None
        }
        "PostToolUse" => {
            let agent = input.agent_id.as_deref().unwrap_or("main");
            replaced(&input, &dir.join(Some(agent).filter(|a| plain(a))?))
        }
        _ => None,
    }
}

fn replaced(input: &Input, memory: &Path) -> Option<String> {
    let response = &input.tool_response;
    let (asked, shown) = match input.tool_name.as_str() {
        "Bash" => (command_asks(input.tool_input["command"].as_str()?, &input.cwd)?, bash_shown(response)?),
        "Read" => {
            let file = &response["file"];
            let from = usize::try_from(file["startLine"].as_u64()?).ok()?;
            let count = usize::try_from(file["numLines"].as_u64()?).ok()?;
            let asked = Asked { path: file["filePath"].as_str()?.into(), from, to: (from + count).checked_sub(1)? };
            (asked, file["content"].as_str().filter(|_| response["type"] == "text" && count > 0)?)
        }
        _ => return None,
    };
    let path = asked.path.canonicalize().ok()?;
    let bytes = fs::read(&path).ok()?;
    let lines: Vec<&str> = std::str::from_utf8(&bytes).ok()?.lines().collect();
    let (from, to) = (asked.from, asked.to.min(lines.len()));
    // Ответ не тот, что лежит в файле, — сессия видела не эти строки.
    if from == 0 || from > to || lines[from - 1..to].join("\n").trim() != shown.trim() {
        return None;
    }
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    let version = hasher.finish();

    fs::create_dir_all(memory.parent()?).ok()?;
    let mut store =
        OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(0o600).open(memory).ok()?;
    // Вызовы одного запроса идут разом, и каждый зовёт свой процесс.
    store.lock().ok()?;
    let mut text = String::new();
    store.read_to_string(&mut text).ok()?;
    let mut known: Memory = serde_json::from_str(&text).unwrap_or_default();
    let seen = known.files.entry(path.clone()).or_default();
    if seen.version != version {
        *seen = Seen { version, lines: Vec::new() };
    }
    let note = seen.covers(from, to).then(|| words::reread(&path, from, to)).filter(|n| n.len() < shown.len());
    match &note {
        // Отметку получают один раз: повторный запрос — это просьба отдать текст.
        Some(_) => seen.remove(from, to),
        None => seen.add(from, to),
    }
    let text = serde_json::to_vec(&known).ok()?;
    store.rewind().ok()?;
    store.set_len(0).ok()?;
    store.write_all(&text).ok()?;

    let note = note?;
    let mut output = response.clone();
    if input.tool_name == "Bash" {
        output["stdout"] = note.into();
    } else {
        output["file"]["content"] = note.into();
        output["file"]["numLines"] = 1.into();
    }
    let said = serde_json::json!({"hookSpecificOutput": {"hookEventName": "PostToolUse", "updatedToolOutput": output}});
    Some(said.to_string())
}

/// Вывод Bash, если он дошёл до сессии целиком и без ошибок.
fn bash_shown(response: &Value) -> Option<&str> {
    let flag = |key: &str| response[key].as_bool().unwrap_or_default();
    let elsewhere = ["persistedOutputPath", "backgroundTaskId"].iter().any(|k| !response[*k].is_null());
    // Это Claude Code дописывает сам, когда `cd` увёл из папки проекта.
    let quiet =
        response["stderr"].as_str()?.lines().all(|l| l.trim().is_empty() || l.starts_with("Shell cwd was reset"));
    let out = response["stdout"].as_str()?;
    (quiet && !elsewhere && !flag("interrupted") && !flag("isImage") && out.len() <= SHOWN).then_some(out)
}

/// Что читает простая команда: `cat f`, `sed -n 'A,Bp' f`, `head -n N f`, перед ними можно `cd d &&`.
/// Конвейеры, несколько команд и подстановки не разбираются: их вывод не сверить со строками файла.
fn command_asks(command: &str, cwd: &Path) -> Option<Asked> {
    let words = words_of(command.trim())?;
    let mut words: Vec<&str> = words.iter().map(String::as_str).collect();
    let mut dir = cwd.to_owned();
    if let ["cd", to, "&&", ..] = words[..] {
        dir = dir.join(to);
        words.drain(..3);
    }
    let number = |text: &str| text.parse::<usize>().ok();
    let (from, to, file) = match words[..] {
        ["cat", file] => (1, usize::MAX, file),
        ["head", "-n", count, file] => (1, number(count)?, file),
        ["head", count, file] => (1, number(count.strip_prefix("-n").or_else(|| count.strip_prefix('-'))?)?, file),
        ["sed", "-n", range, file] => {
            let range = range.strip_suffix('p')?;
            let (from, to) = range.split_once(',').unwrap_or((range, range));
            (number(from)?, number(to)?, file)
        }
        _ => return None,
    };
    (!file.starts_with('-') && file != "&&").then(|| Asked { path: dir.join(file), from, to })
}

/// Слова команды без кавычек. `None` — в ней есть то, что оболочка заменяет или перенаправляет.
fn words_of(command: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut chars = command.chars();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' => words.extend(word.take()),
            '\'' | '"' => loop {
                match chars.next()? {
                    end if end == c => {
                        word.get_or_insert_default();
                        break;
                    }
                    '$' | '`' | '\\' | '!' if c == '"' => return None,
                    inside => word.get_or_insert_default().push(inside),
                }
            },
            '&' if word.is_none() && chars.next() == Some('&') => words.push("&&".to_owned()),
            '|' | ';' | '&' | '<' | '>' | '$' | '`' | '*' | '?' | '[' | '{' | '(' | ')' | '\\' | '~' | '#' | '\n' => {
                return None;
            }
            c => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    Some(words)
}
