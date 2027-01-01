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

/// На что ушёл вызов. Порядок — старшинство: запрос с несколькими вызовами идёт по первому из них
/// в этом списке.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Purpose {
    Edit,
    Test,
    Read,
    Search,
    Git,
    Other,
    /// Всё после возврата, чем бы запрос ни занимался.
    Returns,
}

impl Purpose {
    pub const ALL: [Self; 7] =
        [Self::Edit, Self::Test, Self::Read, Self::Search, Self::Git, Self::Other, Self::Returns];
}

/// Расход на одно назначение.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Spent {
    pub requests: u32,
    pub micros: u64,
    pub tokens: u64,
    /// Сколько знаков вывода его вызовы оставили в контексте самой сессии.
    pub chars: u64,
}

/// Начало команды Bash и её назначение; чего здесь нет — «прочее». Правку узнаёт [`edits`].
const BASH: [(&str, Purpose); 45] = {
    use Purpose::{Git, Read, Search, Test};
    [
        ("grep", Search),
        ("rg", Search),
        ("find", Search),
        ("fd", Search),
        ("ls", Search),
        ("tree", Search),
        ("cat", Read),
        ("sed", Read),
        ("head", Read),
        ("tail", Read),
        ("nl", Read),
        ("wc", Read),
        ("git", Git),
        ("bd", Git),
        ("bdvr", Git),
        ("cargo test", Test),
        ("cargo build", Test),
        ("cargo check", Test),
        ("cargo clippy", Test),
        ("cargo fmt", Test),
        ("cargo nextest", Test),
        ("make", Test),
        ("npm test", Test),
        ("npm run", Test),
        ("pnpm test", Test),
        ("pnpm run", Test),
        ("yarn test", Test),
        ("npx tsc", Test),
        ("npx jest", Test),
        ("npx vitest", Test),
        ("tsc", Test),
        ("jest", Test),
        ("vitest", Test),
        ("eslint", Test),
        ("pytest", Test),
        ("python -m pytest", Test),
        ("python3 -m pytest", Test),
        ("phpunit", Test),
        ("php artisan test", Test),
        ("composer test", Test),
        ("go test", Test),
        ("go build", Test),
        ("swift test", Test),
        ("swift build", Test),
        ("xcodebuild", Test),
    ]
};

/// Слова перед программой, которые ничего не меняют в назначении.
const BEFORE: [&str; 7] = ["do", "then", "else", "if", "time", "timeout", "nohup"];

/// Назначение вызова.
pub fn purpose(tool: &str, command: &str) -> Purpose {
    if edits(tool, command) {
        return Purpose::Edit;
    }
    match tool {
        "Read" => Purpose::Read,
        "Grep" | "Glob" | "LS" | "LSP" => Purpose::Search,
        "Bash" => statements(command).iter().map(|s| program(s)).min().unwrap_or(Purpose::Other),
        _ => Purpose::Other,
    }
}

/// Команды в тексте: без тел heredoc и без того, что стоит после `|`, — фильтр вывода назначения не
/// меняет. Разделители внутри кавычек не считаются.
fn statements(command: &str) -> Vec<String> {
    let mut all = Vec::new();
    let (mut current, mut quote, mut piped) = (String::new(), None, false);
    let mut body: Option<&str> = None;
    for line in command.lines() {
        if let Some(end) = body {
            if line.trim() == end {
                body = None;
            }
            continue;
        }
        if quote.is_none() {
            body = heredoc(line);
        }
        let mut chars = line.chars().peekable();
        while let Some(c) = chars.next() {
            // Экранированный знак не открывает и не закрывает кавычку и команды не делит; в
            // одинарных кавычках `\` — обычный знак.
            if c == '\\' && quote != Some('\'') {
                current.push(c);
                current.extend(chars.next());
                continue;
            }
            let redirect = c == '&' && (current.ends_with(['>', '<']) || chars.peek() == Some(&'>'));
            match (quote, c) {
                (Some(q), _) if c == q => quote = None,
                (None, '"' | '\'') => quote = Some(c),
                (None, ';' | '|' | '&') if !redirect => {
                    let pipe = c == '|' && chars.next_if_eq(&'|').is_none();
                    if !piped {
                        all.push(std::mem::take(&mut current));
                    }
                    current.clear();
                    piped = pipe;
                    continue;
                }
                _ => {}
            }
            current.push(c);
        }
        if quote.is_none() {
            if !piped {
                all.push(std::mem::take(&mut current));
            }
            current.clear();
            piped = false;
        }
    }
    all
}

/// Программы, которые печатают файл, кроме тех, что числятся чтением в [`BASH`].
const PRINTERS: [&str; 4] = ["awk", "less", "more", "bat"];

/// Читает ли команда файл хотя бы одной из своих частей. `xargs` и `-exec` прячут программу,
/// поэтому с ними — да.
pub(crate) fn reads(command: &str) -> bool {
    command.contains("xargs")
        || command.contains("-exec")
        || statements(command)
            .iter()
            .any(|s| program(s) == Purpose::Read || s.split_whitespace().any(|w| PRINTERS.contains(&w)))
}

/// Назначение одной команды по таблице [`BASH`].
fn program(statement: &str) -> Purpose {
    let mut all = statement.split_whitespace().peekable();
    let words: Vec<&str> = std::iter::from_fn(|| all.next().map(|w| bare(w, all.peek().is_none())))
        .skip_while(|w| {
            let assigned = w.split_once('=').is_some_and(|(name, _)| !name.contains('/'));
            w.is_empty() || assigned || BEFORE.contains(w) || w.starts_with(|c: char| c.is_ascii_digit())
        })
        .collect();
    let Some(first) = words.first() else { return Purpose::Other };
    let name = first.rsplit('/').next().unwrap_or_default();
    BASH.iter()
        .find(|(start, _)| {
            let mut start = start.split(' ');
            start.next() == Some(name)
                && start.zip(words.iter().skip(1).map(Some).chain(std::iter::repeat(None))).all(|(a, b)| b == Some(&a))
        })
        .map_or(Purpose::Other, |(_, p)| *p)
}

/// Слово без скобок подоболочки и подстановки: в `имя=$(программа)` и `test)` нужны программа и
/// `test`. `last` — после слова в команде ничего нет.
fn bare(word: &str, last: bool) -> &str {
    let word = match word.split_once("$(") {
        // `A=$(pwd) make` — присваивание перед командой: оно закрыто в самом слове, и программа дальше.
        Some((before, inner)) if last || !inner.ends_with([')', '"']) => {
            let before = before.trim_start_matches('"');
            if before.is_empty() || before.trim_end_matches('"').ends_with('=') { inner } else { word }
        }
        _ => word,
    };
    word.trim_start_matches(['(', '{']).trim_end_matches([')', '"'])
}

/// Слово, которым кончается тело heredoc, начатого в этой строке.
fn heredoc(line: &str) -> Option<&str> {
    let (_, after) = line.split_once("<<").filter(|(_, right)| !right.starts_with('<'))?;
    let end = after.trim_start_matches('-').trim_start().split([' ', '>', '|', ';', ')']).next()?;
    Some(end.trim_matches(['"', '\'', '\\'])).filter(|e| !e.is_empty())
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
    /// Все запросы сессии и субагентов по назначениям: токены в сумме дают расход сессии.
    pub purposes: BTreeMap<Purpose, Spent>,
    /// Запросы самой сессии с вызовами инструментов и из них те, где вызов один.
    pub with_calls: u32,
    pub alone: u32,
    pub biggest: Vec<Output>,
    /// Что сама сессия читала не раз подряд с тех пор, как сжали контекст: сколько раз сверх первого.
    pub rereads: BTreeMap<String, u32>,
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
    /// Человек на вопрос не ответил: агент решает сам.
    Unanswered,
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
pub(crate) fn paths<'a>(command: &'a str, cwd: &str) -> Vec<&'a str> {
    let mut found = Vec::new();
    let mut body: Option<&str> = None;
    for line in command.lines() {
        if let Some(end) = body {
            if line.trim() == end {
                body = None;
            }
            continue;
        }
        if line.split_once("<<").is_some_and(|(left, _)| writer(left)) {
            body = heredoc(line);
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
    use super::{Purpose, edits, purpose};

    #[test]
    fn tells_what_a_call_is_for() {
        use Purpose::{Edit, Git, Other, Read, Search, Test};
        for (command, expected) in [
            ("grep -rn 'fn a' src", Search),
            ("cd /p && rg foo | head -5", Search),
            ("ls src", Search),
            ("sed -n '1,9p' a.rs", Read),
            ("cat a.rs | grep x", Read),
            ("sed -i '' 's/a/b/' a.rs", Edit),
            ("cargo test --test engine", Test),
            ("cargo metadata", Other),
            ("make check > $L 2>&1; tail -n 5 $L", Test),
            ("RUST_LOG=1 timeout 60 ./vendor/bin/phpunit", Test),
            ("git log --oneline && ls", Search),
            ("export BEADS_DIR=/p/.beads && bd show x", Git),
            ("bd create --description=\"a; cargo test\"", Git),
            ("bd comments add x -f - <<'EOF'\ncargo test\nEOF", Git),
            ("docker compose up -d", Other),
            ("python3 script.py", Other),
            ("", Other),
            ("bd comments add x \"run \\\"a; make check\\\"\"", Git),
            (r"grep -rn 'don'\''t' src", Search),
            (r"echo a\; make check", Other),
            ("out=$(make check 2>&1); echo \"$out\" | tail -5", Test),
            ("out=\"$(npm test)\"", Test),
            ("(cd web && npm test)", Test),
            ("files=$(ls)", Search),
            ("ROOT=$(pwd) make check", Test),
        ] {
            assert_eq!(purpose("Bash", command), expected, "{command}");
        }
        for (tool, expected) in [("Grep", Search), ("Glob", Search), ("Read", Read), ("Edit", Edit), ("Agent", Other)] {
            assert_eq!(purpose(tool, ""), expected, "{tool}");
        }
    }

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
