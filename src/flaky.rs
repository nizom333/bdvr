//! Какая нестабильная проверка мигает снова и снова. Имена тестов у каждого языка свои, поэтому
//! сравниваются строки падения из вывода, а не имена.

use std::collections::BTreeMap;

use anyhow::{Result, ensure};
use jiff::Timestamp;

use crate::board::{Board, Flaky};
use crate::tasks::Door;
use crate::words;

/// Сколько раз строка должна упасть, чтобы завести о ней задачу.
pub const TIMES: usize = 3;

/// Длиннее бывает строка минифицированного файла: в ленту и в задачу идёт её начало.
const LINE: usize = 200;

/// Слова, по которым строку узнают как падение.
const FAILS: [&str; 4] = ["fail", "error", "panicked", "exception"];

/// Знаки, с которых инструменты начинают строку упавшего теста: Jest, Vitest, Pest.
const MARKS: [char; 6] = ['✕', '✗', '×', '●', '⨯', '✘'];

/// Текст без цифр: время, длительности и номера меняются от запуска к запуску.
pub fn undated(text: &str) -> String {
    let mut said = text.replace(|c: char| c.is_ascii_digit(), "0");
    // Одна длительность бывает и в одну цифру, и в две.
    while said.contains("00") {
        said = said.replace("00", "0");
    }
    said
}

/// Строки вывода, которые называют упавшее. Итоги вроде «1 failed, 40 passed» у всех падений
/// одинаковы: по ним разные тесты сошли бы за один. Не нашлось ни одной — весь вывод целиком.
pub fn failures(tail: &str) -> Vec<String> {
    let named = names(tail);
    if named.is_empty() { tail.trim().lines().last().map(short).into_iter().collect() } else { named }
}

fn names(tail: &str) -> Vec<String> {
    tail.lines().map(str::trim).filter(|l| names_failure(l)).map(short).collect()
}

/// Только названные падения и без цифр: для сравнения двух выводов. Обрезанная первая строка хвоста
/// не в счёт.
pub fn named(tail: &str) -> Vec<String> {
    names(tail).iter().filter(|l| !l.starts_with('…')).map(|l| undated(l)).collect()
}

fn names_failure(line: &str) -> bool {
    if names_success(line) {
        return false;
    }
    // PHPUnit: «1) Tests\Cart::testSum».
    let numbered = line.split_once(") ").is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
    if line.starts_with(MARKS) {
        return true;
    }
    let low = line.to_lowercase();
    (numbered || FAILS.iter().any(|f| low.contains(f))) && line.split_whitespace().any(is_name)
}

/// Строка о прошедшем или пропущенном: «error» в ней — часть имени теста или файла.
fn names_success(line: &str) -> bool {
    let mut words = line.split_whitespace();
    let (first, second) = (words.next().unwrap_or_default(), words.next().unwrap_or_default());
    // cargo, TAP и go, Jest и Vitest, pytest; «Running» — cargo называет файл тестов до запуска.
    matches!(first, "ok" | "PASS" | "PASSED" | "SKIPPED" | "✓" | "✔" | "Running")
        || matches!(second, "PASS:" | "SKIP:" | "PASSED" | "SKIPPED")
        || line.ends_with("... ok")
        || line.contains("... ignored")
}

/// Похоже ли слово на имя теста или путь к нему, а не на обычное слово.
fn is_name(word: &str) -> bool {
    let word = word.trim_matches(|c: char| !c.is_alphanumeric());
    let hump = word.chars().zip(word.chars().skip(1)).any(|(a, b)| a.is_lowercase() && b.is_uppercase());
    hump || word.contains("::") || word.contains(['_', '/', '\\'])
}

fn short(line: &str) -> String {
    line.trim().chars().take(LINE).collect()
}

/// То, что нестабильно в третий раз.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repeat {
    /// Строка без цифр: по ней узнают то же падение.
    pub key: String,
    /// Как она выглядела, от старых к новым.
    pub seen: Vec<(Timestamp, String, String)>,
}

/// Что из последнего падения повторилось не меньше `TIMES` раз. `since` — с какого времени считать
/// эту строку: раньше о ней уже была задача. Строк несколько — называется та, что падала чаще.
pub fn repeated(all: &[Flaky], since: impl Fn(&str) -> Option<Timestamp>) -> Option<Repeat> {
    let mut seen: BTreeMap<String, Vec<(Timestamp, String, String)>> = BTreeMap::new();
    for one in all {
        for line in failures(&one.tail) {
            let rows = seen.entry(key(&one.tail, &line)).or_default();
            // Одно падение бывает названо в выводе дважды.
            if rows.last().is_none_or(|(at, ..)| *at != one.at) {
                rows.push((one.at, one.issue.clone(), line));
            }
        }
    }
    let last = all.last()?;
    let mut best: Option<Repeat> = None;
    for line in failures(&last.tail) {
        let key = key(&last.tail, &line);
        let from = since(&key);
        let rows: Vec<_> =
            seen.get(&key)?.iter().filter(|(at, ..)| from.is_none_or(|from| *at > from)).cloned().collect();
        if rows.len() >= TIMES && best.as_ref().is_none_or(|b| rows.len() > b.seen.len()) {
            best = Some(Repeat { key, seen: rows });
        }
    }
    best
}

/// По каким строкам узнают это падение.
pub fn keys(tail: &str) -> Vec<String> {
    failures(tail).iter().map(|line| key(tail, line)).collect()
}

/// Падения `issue`, о которых задачи ещё нет: человек просит завести её, не дожидаясь третьего раза.
pub fn unfiled(all: &[Flaky], issue: &str, filed: impl Fn(&str) -> bool) -> Vec<Repeat> {
    let mut new: Vec<Repeat> = Vec::new();
    for one in all.iter().filter(|f| f.issue == issue) {
        let keys = keys(&one.tail);
        let Some(first) =
            keys.first().filter(|_| !keys.iter().any(|key| filed(key) || new.iter().any(|r| r.key == *key)))
        else {
            continue;
        };
        let line = |f: &Flaky| {
            let lines = failures(&f.tail).into_iter();
            lines.zip(self::keys(&f.tail)).find(|(_, key)| key == first).map(|(line, _)| (f.at, f.issue.clone(), line))
        };
        new.push(Repeat { key: first.clone(), seen: all.iter().filter_map(line).collect() });
    }
    new
}

/// Заводит задачи о проверках, что мигнули у `issue`: записывает их там же, где очередь, и второй задачи не заведёт.
/// Отдаёт номера и названия заведённых.
pub fn file(board: &Board, tasks: &Door, issue: &str) -> Result<Vec<(String, String)>> {
    let filed = |key: &str| board.note::<String>(&note(key)).ok().flatten().is_some();
    let new = unfiled(&board.flaky()?, issue, filed);
    ensure!(!new.is_empty(), "{issue}: нестабильных проверок без своей задачи нет");
    let mut all = Vec::new();
    for repeat in new {
        let (title, text) = words::unstable_task(&repeat);
        let id = tasks.found(None, &title, &text)?;
        board.put(&note(&repeat.key), &id)?;
        all.push((id, title));
    }
    Ok(all)
}

/// Последняя строка без имени («Error 1») ни о чём не говорит: такое падение узнают по всему выводу.
fn key(tail: &str, line: &str) -> String {
    undated(if names_failure(line) { line } else { tail })
}

/// Запись доски: какая задача заведена об этой строке.
pub fn note(key: &str) -> String {
    format!("unstable {key}")
}

#[cfg(test)]
mod tests {
    use super::named;

    #[test]
    fn a_line_about_what_passed_is_not_a_failure() {
        for line in [
            "test cart::returns_error_on_empty ... ok",
            "test cart::fails_on_error - should panic ... ok",
            "test cart::error_on_slow_disk ... ignored, slow",
            "tests/cart.py::test_error PASSED [ 50%]",
            "PASSED tests/cart.py::test_error",
            "--- PASS: TestParseError/empty_input (0.00s)",
            "ok  \texample.com/shop/errors_util\t0.2s",
            "ok 1 - parse_error is reported",
            "PASS src/errorBoundary.test.tsx",
            "✓ src/parse_error.test.ts (3 tests)",
            "✔ Returns error_code",
            "Running tests/error_pages.rs (target/debug/deps/error_pages-1a2b)",
        ] {
            assert!(named(line).is_empty(), "{line}");
        }
        for line in ["test mail::sends_once ... FAILED", "FAILED tests/cart.py::test_sum - assert PASSED == ok"] {
            assert_eq!(named(line).len(), 1, "{line}");
        }
    }
}
