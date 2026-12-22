//! Разбор расхода одной сессии: на что ушли запросы. Сводка хранится на доске: журналы Claude Code
//! удаляет через 30 дней (`cleanupPeriodDays`, code.claude.com/docs/en/settings-reference).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Сколько самых больших выводов помнить.
pub const BIGGEST: usize = 3;

/// Программы, которыми сессия пишет файлы из командной строки.
const WRITERS: [&str; 4] = ["cat", "echo", "printf", "tee"];

/// Расширения файлов, по которым имя без папки узнаётся как путь.
const EXTENSIONS: [&str; 32] = [
    "c", "cpp", "cs", "css", "go", "h", "html", "java", "js", "json", "jsx", "kt", "md", "mjs", "php", "py", "rb",
    "rs", "scss", "sh", "sql", "svelte", "swift", "toml", "ts", "tsx", "txt", "vue", "xml", "yaml", "yml", "patch",
];

/// Часть запросов, её цена и токены.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Part {
    pub requests: u32,
    pub micros: u64,
    pub tokens: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tool {
    pub calls: u32,
    pub failed: u32,
}

/// Что сессия меняла в первом запросе с правкой.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Edited {
    Test,
    Code,
    Both,
}

impl Edited {
    pub fn and(self, other: Self) -> Self {
        if self == other { self } else { Self::Both }
    }
}

/// Вывод, который остался в контексте: за него платит каждый следующий запрос.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Output {
    pub what: String,
    pub chars: usize,
    /// Каким запросом получен.
    pub request: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Study {
    /// Запросы самой сессии, без субагентов; ноль — сводки нет.
    pub all: Part,
    /// До первой правки файла; `None` — правок не было.
    pub reading: Option<Part>,
    /// С чего начала править; `None` — правок не было.
    pub first_edit: Option<Edited>,
    /// После отчёта с READY, без просьбы очереди или человека: выброшенные деньги.
    pub after: Part,
    pub helpers: Part,
    /// Токены запросов, сделанных после отчёта по просьбе очереди или человека.
    pub returned: u64,
    /// Запросы, которые не нашли в кеше то, что читал предыдущий, и сколько токенов записали заново.
    pub misses: u32,
    pub missed: u64,
    /// После каких запросов сжимали контекст.
    pub compacted: Vec<u32>,
    pub first: u64,
    pub peak: u64,
    pub tools: BTreeMap<String, Tool>,
    pub biggest: Vec<Output>,
    /// Ходы самой сессии по порядку; вместе они дают `all`.
    pub turns: Vec<Turn>,
}

/// С чего начался ход сессии.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cause {
    /// Запуск сессии.
    #[default]
    Start,
    /// Возврат: сессия замолчала без READY.
    NoReady,
    /// Продолжение после лимита или сбоя.
    Halted,
    /// Слова человека.
    Answer,
    /// Ответ нашёлся в комментариях задачи.
    Hint,
    /// Сжатие контекста.
    Compaction,
    // Возвраты после проверок очереди.
    Uncommitted,
    Conflict,
    NewCode,
    Moved,
    Check,
    Accept,
    Review,
    /// Возврат, причину которого по тексту не узнать.
    Returned,
}

/// Ход: от просьбы продолжать (или сжатия) до следующей.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Turn {
    pub cause: Cause,
    /// Контекст сжали раньше, чем ход сделал первый запрос.
    pub compacted: bool,
    /// Секунды от последнего запроса прежнего хода.
    pub pause: Option<u64>,
    pub requests: u32,
    pub fresh: u64,
    pub answered: u64,
    pub read: u64,
    /// Самый большой контекст хода.
    pub peak: u64,
    /// Сколько первый запрос записал заново: ноль — кеш был тёплый.
    pub again: u64,
}

/// Правит ли вызов файлы проекта. Команду узнаём по виду, поэтому грубо: необычный способ записи
/// пройдёт мимо, и «чтение» выйдет длиннее, чем было.
pub fn edits(tool: &str, command: &str) -> bool {
    if matches!(tool, "Edit" | "Write" | "NotebookEdit") {
        return true;
    }
    if tool != "Bash" {
        return false;
    }
    let script = command.contains("<<") && (command.contains("write_text(") || command.contains(".write("));
    script
        || ["sed -i", "perl -pi", "perl -i", "git apply"].iter().any(|s| command.contains(s))
        || command.lines().any(writes)
}

/// Что меняет вызов, для которого [`edits`] сказал «да»: тест или код. `cwd` — папка сессии: папка
/// `test` выше проекта не делает тестом все его файлы.
pub fn edited(tool: &str, input: &Value, cwd: &str) -> Edited {
    let inside = |path: &str| {
        let path = path.strip_prefix(cwd).filter(|p| !cwd.is_empty() && p.starts_with('/')).unwrap_or(path);
        // Команда из основной папки называет рабочую копию задачи полным путём.
        let path = path.split_once(".claude/worktrees/").and_then(|(_, p)| p.split_once('/')).map_or(path, |(_, p)| p);
        path.trim_start_matches('/').to_owned()
    };
    let kind = |path: &str| if is_test(&inside(path)) { Edited::Test } else { Edited::Code };
    if tool != "Bash" {
        let path = input["file_path"].as_str().or(input["notebook_path"].as_str()).unwrap_or_default();
        return kind(path);
    }
    let command = input["command"].as_str().unwrap_or_default();
    // Ни одного узнанного пути (`sed -i s/a/b/ Makefile`) — это код: тест узнаётся по имени.
    paths(command, cwd).iter().map(|p| kind(p)).reduce(Edited::and).unwrap_or(Edited::Code)
}

/// Пути файлов в тексте команды. То, что `cat` или `tee` получают через heredoc, — содержимое файла:
/// названные в нём пути никто не меняет. Скрипт для `python3` читается весь.
fn paths<'a>(command: &'a str, cwd: &str) -> Vec<&'a str> {
    let mut found = Vec::new();
    let mut body: Option<&str> = None;
    for line in command.lines() {
        if let Some(end) = body {
            if line.trim() == end {
                body = None;
            }
            continue;
        }
        if let Some((_, after)) = line.split_once("<<").filter(|(left, right)| writer(left) && !right.starts_with('<'))
        {
            let end = after.trim_start_matches('-').trim_start().split([' ', '>', '|', ';', ')']).next();
            body = end.map(|e| e.trim_matches(['"', '\'', '\\'])).filter(|e| !e.is_empty());
        }
        let words = line.split(|c: char| c.is_whitespace() || "\"'`();|&<>=,[]".contains(c));
        found.extend(words.filter(|w| (!cwd.is_empty() && w.starts_with(cwd) || !temporary(w)) && is_file(w)));
    }
    found
}

/// Есть ли у последней части пути расширение. Без `/` годятся только знакомые: иначе файлом
/// выглядит и вызов метода `s.replace`.
fn is_file(word: &str) -> bool {
    let name = word.rsplit('/').next().unwrap_or_default();
    let Some((_, extension)) = name.rsplit_once('.') else { return false };
    let plain = extension.chars().all(|c| c.is_ascii_alphanumeric()) && extension.contains(char::is_alphabetic);
    plain && (word.contains('/') || EXTENSIONS.contains(&extension))
}

/// Похож ли путь на тест: по имени папки или файла.
pub fn is_test(path: &str) -> bool {
    path.split('/').any(|part| {
        let lower = part.to_lowercase();
        let words: Vec<&str> = lower.split(['.', '_', '-']).collect();
        // CartTest.php — тест, а Latest.php — нет: слово видно только по заглавной букве.
        words.iter().any(|w| matches!(*w, "test" | "tests" | "spec" | "specs" | "__tests__"))
            || part.ends_with("Test.php")
            || part.ends_with("Tests.swift")
    })
}

/// Код, который стоит прочесть: не документ и не тест.
pub fn is_code(path: &str) -> bool {
    !path.ends_with(".md") && !is_test(path)
}

fn temporary(path: &str) -> bool {
    ["/dev/", "/tmp", "/private/tmp", "/var/", "$TMPDIR", "${TMPDIR"].iter().any(|t| path.starts_with(t))
}

/// Начата ли последняя команда в тексте программой, которая пишет файлы.
fn writer(text: &str) -> bool {
    let last = text.rsplit(['|', ';', '&', '(']).next().unwrap_or_default();
    last.split_whitespace().next().is_some_and(|w| WRITERS.contains(&w))
}

/// Пишет ли строка команды в файл, который не временный.
fn writes(line: &str) -> bool {
    let target = |text: &str| {
        let word = text.split_whitespace().next().unwrap_or_default().trim_matches(['"', '\'']);
        !word.is_empty() && !word.starts_with(['&', '-', '<']) && !temporary(word)
    };
    let tee = line
        .split('|')
        .skip(1)
        .filter_map(|p| p.trim_start().strip_prefix("tee "))
        .any(|p| target(p.trim_start().trim_start_matches("-a ")));
    // «2>» и «->» — не запись файла.
    let redirect = line.match_indices('>').any(|(i, _)| {
        let before = &line[..i];
        !before.ends_with(['2', '&', '-', '=', '>']) && writer(before) && target(line[i..].trim_start_matches('>'))
    });
    tee || redirect
}

#[cfg(test)]
mod tests {
    use super::edits;

    #[test]
    fn tells_an_edit_from_reading() {
        for edit in [
            "cat > src/a.php <<'EOF'\n<?php\nEOF",
            "cd /p/shop && cat <<'EOF' >> \"b.txt\"\nx\nEOF",
            "sed -i '' 's/a/b/' a.txt",
            "printf x | tee -a config/app.php",
            "python3 - <<'EOF'\np.write_text(s)\nEOF",
        ] {
            assert!(edits("Bash", edit), "{edit}");
        }
        for reading in [
            "cat a.php",
            "grep -rn 'a->b' src 2>/dev/null | head",
            "phpunit > storage/out.log 2>&1; tail storage/out.log",
            "cat > $TMPDIR/note <<'EOF'\nDECISION: так\nEOF",
            "cat > /tmp/note <<'EOF'\nx\nEOF",
            "echo готово >&2",
            "sed -n '1,9p' a.txt",
        ] {
            assert!(!edits("Bash", reading), "{reading}");
        }
        assert!(edits("Write", "") && !edits("Read", ""));
    }
}
