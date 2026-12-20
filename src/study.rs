//! Разбор расхода одной сессии: на что ушли запросы. Сводка хранится на доске: журналы Claude Code
//! удаляет через 30 дней (`cleanupPeriodDays`, code.claude.com/docs/en/settings-reference).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Сколько самых больших выводов помнить.
pub const BIGGEST: usize = 3;

/// Программы, которыми сессия пишет файлы из командной строки.
const WRITERS: [&str; 4] = ["cat", "echo", "printf", "tee"];

/// Часть запросов и её цена.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Part {
    pub requests: u32,
    pub micros: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tool {
    pub calls: u32,
    pub failed: u32,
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
    /// После отчёта с READY, без просьбы очереди или человека: выброшенные деньги.
    pub after: Part,
    pub helpers: Part,
    /// Запросы, которые не нашли в кеше то, что читал предыдущий, и сколько токенов записали заново.
    pub misses: u32,
    pub missed: u64,
    /// После каких запросов сжимали контекст.
    pub compacted: Vec<u32>,
    pub first: u64,
    pub peak: u64,
    pub tools: BTreeMap<String, Tool>,
    pub biggest: Vec<Output>,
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

/// Пишет ли строка команды в файл, который не временный.
fn writes(line: &str) -> bool {
    let temporary =
        |to: &str| ["/dev/", "/tmp", "/private/tmp", "/var/", "$TMPDIR", "${TMPDIR"].iter().any(|t| to.starts_with(t));
    let target = |text: &str| {
        let word = text.split_whitespace().next().unwrap_or_default().trim_matches(['"', '\'']);
        !word.is_empty() && !word.starts_with(['&', '-', '<']) && !temporary(word)
    };
    let writer = |text: &str| {
        let last = text.rsplit(['|', ';', '&', '(']).next().unwrap_or_default();
        last.split_whitespace().next().is_some_and(|w| WRITERS.contains(&w))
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
