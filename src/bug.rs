//! Баг одной командой (`bdvr bug`): всё, что можно узнать без модели. Текст и лог — чужие: прежде
//! чем попасть в задачу, они теряют управляющие знаки и строки, похожие на секрет.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use jiff::{SignedDuration, Timestamp};

use crate::model::Issue;
use crate::{forest, places};

/// Чем заменена строка, похожая на секрет.
pub const HIDDEN: &str = "[строка вырезана: похожа на ключ, токен или пароль]";

/// Пределы задачи: она целиком уходит в контекст сессии.
const TEXT: usize = 2000;
const LINE: usize = 300;
const BLOCK: usize = 40;
/// Сколько конца лога показать, когда ошибки в нём не видно.
const TAIL: usize = 20;
/// Как в `places`: больше файлов — снова поиск, частое имя ни на что не указывает.
const FILES: usize = 5;
const COMMON: usize = 5;
const NAMES: usize = 12;

/// Столько багов в одном файле указывают на общую причину; закрытые помнятся 30 дней.
const REPEATS: usize = 3;
const MONTH: SignedDuration = SignedDuration::from_hours(30 * 24);

/// Файлы, что названы в «Where to look» у трёх и больше багов, и эти баги.
pub fn repeated<'a>(issues: impl IntoIterator<Item = &'a Issue>, now: Timestamp) -> BTreeMap<String, Vec<String>> {
    let fresh = |x: &Issue| !x.closed() || x.closed_at.is_some_and(|at| now.duration_since(at) <= MONTH);
    let mut files: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for bug in issues.into_iter().filter(|x| x.issue_type == "bug" && fresh(x)) {
        for file in forest::named(&bug.description).into_iter().collect::<BTreeSet<_>>() {
            files.entry(file).or_default().push(bug.id.clone());
        }
    }
    files.retain(|_, bugs| bugs.len() >= REPEATS);
    files
}

/// Всё, что собрано о баге; чужое в нём уже очищено.
#[derive(Debug, Default)]
pub struct Report {
    pub text: String,
    /// Путь к логу и последняя ошибка из него.
    pub log: Option<(String, String)>,
    /// Путь к снимку.
    pub shot: Option<String>,
    pub branch: Option<String>,
    pub commit: Option<String>,
    pub version: Option<String>,
    pub files: Vec<Found>,
    /// Последние коммиты найденных файлов.
    pub history: Vec<(String, Vec<String>)>,
}

/// Без кодов терминала и управляющих знаков; остаются перевод строки и табуляция. Невидимые и
/// разворачивающие знаки Юникода тоже: ими прячут секрет от проверки и подделывают вывод.
pub fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            match chars.next() {
                // CSI кончается буквой, OSC — BEL или ESC \.
                Some('[') => while chars.next().is_some_and(|c| !('\x40'..='\x7e').contains(&c)) {},
                Some(']') => {
                    while let Some(c) = chars.next() {
                        if c == '\x07' || c == '\x1b' && chars.next_if_eq(&'\\').is_some() {
                            break;
                        }
                    }
                }
                _ => {}
            }
            continue;
        }
        if (!c.is_control() || matches!(c, '\n' | '\t')) && !unseen(c) {
            out.push(c);
        }
    }
    out
}

/// Знак, которого не видно: форматные и те, что Юникод велит пропускать при показе.
fn unseen(c: char) -> bool {
    matches!(c,
        '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}'..='\u{1160}' | '\u{17b4}'..='\u{17b5}' | '\u{180b}'..='\u{180f}'
        | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}'
        | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}' | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}')
}

/// Заменяет на [`HIDDEN`] строки, похожие на секрет. Ошибается в сторону вырезания.
pub fn redact(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let hidden = hidden(&lines);
    let shown = lines.iter().zip(hidden).map(|(line, cut)| if cut { HIDDEN } else { line });
    shown.collect::<Vec<_>>().join("\n")
}

/// Какие строки вырезать. Ключ в формате PEM занимает много строк: вырезается весь.
fn hidden(lines: &[&str]) -> Vec<bool> {
    let mut key = false;
    let one = |line: &&str| {
        key |= line.contains("-----BEGIN") && line.contains("PRIVATE KEY");
        let cut = key || secret(line);
        key &= !(line.contains("-----END") && line.contains("PRIVATE KEY"));
        cut
    };
    lines.iter().map(one).collect()
}

fn secret(line: &str) -> bool {
    kind(line).is_some()
}

/// На что похожа строка: вид называют человеку вместо неё самой.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Secret {
    PrivateKey,
    Webhook,
    Url,
    Token,
    Assigned,
    Random,
}

fn kind(line: &str) -> Option<Secret> {
    let lower = line.to_lowercase();
    let words = || line.split(|c: char| !(c.is_ascii_alphanumeric() || "_-+=.:/".contains(c)));
    if webhook(&lower) {
        Some(Secret::Webhook)
    } else if in_url(line) {
        Some(Secret::Url)
    } else if words().any(|word| word.split('/').any(token)) {
        Some(Secret::Token)
    } else if assigned(&lower) {
        Some(Secret::Assigned)
    } else {
        words().any(random).then_some(Secret::Random)
    }
}

/// Первая строка текста, похожая на секрет: номер с единицы и вид. Смотрит и на текст как есть, и на
/// очищенный: секрет прячут и внутрь кода терминала, и за невидимые знаки.
pub fn find_secret(text: &str) -> Option<(usize, Secret)> {
    let first = |text: &str| {
        text.lines().enumerate().find_map(|(at, line)| {
            let pem = line.contains("-----BEGIN") && line.contains("PRIVATE KEY");
            Some((at + 1, if pem { Secret::PrivateKey } else { kind(line)? }))
        })
    };
    first(&clean(text)).or_else(|| first(text))
}

/// «password=…», «"api_key": "…"», «Bearer …», «--token …».
fn assigned(lower: &str) -> bool {
    const KEYS: [&str; 20] = [
        "accesskey",
        "accesskeyid",
        "accountkey",
        "privatekey",
        "passphrase",
        "password",
        "passwd",
        "pwd",
        "secret",
        "secretkey",
        "token",
        "apikey",
        "api-key",
        "_key",
        "authorization",
        "cookie",
        "credential",
        "bearer",
        "парол",
        "токен",
    ];
    KEYS.iter().any(|key| {
        lower.match_indices(key).any(|(at, _)| {
            let mut rest = &lower[at + key.len()..];
            // Множественное число и падеж — то же слово, а `tokenizer` — другое.
            if key.is_ascii() {
                rest = rest.strip_prefix('s').unwrap_or(rest);
                if rest.starts_with(|c: char| c.is_alphabetic()) {
                    return false;
                }
            } else {
                rest = rest.trim_start_matches(char::is_alphabetic);
            }
            // Остаток составного имени: `PASSWORD_HASH`, `secret-key`, кавычка после ключа JSON.
            let tail = rest.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || "_-\"']".contains(c));
            let value = match tail.trim_start().strip_prefix(['=', ':']) {
                Some(value) => value.trim_start_matches(['=', '>']),
                // Без знака: только после слова через пробел там, где за ним всегда значение.
                None if *key == "bearer" || lower[..at].ends_with("--") => tail,
                None => return false,
            };
            let value = value.trim_start_matches([' ', '\t', '"', '\'']);
            let value = value.split([' ', '\t', '"', '\'', ',']).next().unwrap_or_default();
            value.chars().count() >= 4
        })
    })
}

/// «схема://имя:пароль@узел» и «схема://токен@узел». `@` в пути веб-адреса — не секрет.
fn in_url(line: &str) -> bool {
    let parts: Vec<&str> = line.split("://").collect();
    parts.windows(2).any(|pair| {
        let web = ["http", "https", "ws", "wss"].iter().any(|s| {
            pair[0].strip_suffix(s).is_some_and(|head| !head.ends_with(|c: char| c.is_ascii_alphanumeric() || c == '+'))
        });
        let rest = pair[1].split([' ', '"', '\'']).next().unwrap_or_default();
        let host = rest.split('/').next().unwrap_or_default();
        if host.contains('@') {
            return true;
        }
        // «/» внутри пароля: до него «имя:начало», а `@` дальше. Отличить это от порта можно только у веб-адреса.
        let Some((name, port)) = host.split_once(':') else { return false };
        let server = name == "localhost" || name.contains('.') || name.starts_with('[');
        let port = name.starts_with('[') || port.parse::<u16>().is_ok();
        rest.contains('@') && !(web && server && port)
    })
}

/// Адрес, по которому пишут без пароля: он сам и есть секрет.
fn webhook(lower: &str) -> bool {
    // У Discord между `api` и `webhooks` бывает версия: `api/v10/webhooks/`.
    let discord = ["discord.com/api/", "discordapp.com/api/"].iter().any(|at| lower.contains(at));
    lower.contains("hooks.slack.com/") || discord && lower.contains("/webhooks/")
}

/// Нет длинных слов из строчных букв: в путях и именах они есть, в случайной строке почти не бывает.
fn wordless(word: &str) -> bool {
    word.split(|c: char| !c.is_ascii_lowercase()).all(|run| run.len() < 6)
}

/// Случайный ключ: сам по себе, частью пути или со «/» внутри.
fn random(word: &str) -> bool {
    // «=» в конце — добивка base64, а не присваивание: с ней строка бывает короче.
    let padded = word.ends_with('=');
    let whole = |piece: &str| base64(piece.trim_end_matches('.'), padded);
    word.split('/').any(|part| token(part) || base64(part, false))
        || word.split(['/', '=', ':']).any(|part| urlsafe(part.trim_end_matches('.')))
        || word.split(['=', ':']).any(whole)
}

/// Случайная строка base64. Со «/» — от длины секрета AWS; с «/» в начале это путь, если в нём есть слова.
fn base64(word: &str, padded: bool) -> bool {
    let long = match word.contains('/') && !padded && !word.contains('+') {
        true => word.len() >= 40 && (!word.starts_with('/') || wordless(word)),
        false => word.len() >= 32,
    };
    long && !word.contains(['.', ':', '_', '-']) && mixed(word)
}

/// То же с «-» и «_». Так пишут и имена тестов, поэтому здесь слов быть не должно.
fn urlsafe(word: &str) -> bool {
    word.len() >= 32 && word.contains(['-', '_']) && !word.contains(['.', ':', '=']) && mixed(word) && wordless(word)
}

fn mixed(word: &str) -> bool {
    let has = |f: fn(&u8) -> bool| word.bytes().any(|b| f(&b));
    has(u8::is_ascii_uppercase) && has(u8::is_ascii_lowercase) && has(u8::is_ascii_digit)
}

/// Слово, похожее на ключ само по себе: известная приставка или длинная случайная строка.
fn token(word: &str) -> bool {
    const PREFIXES: [&str; 11] =
        ["sk-", "sk_", "rk_", "ghp_", "gho_", "ghs_", "github_pat_", "xox", "AIza", "glpat-", "eyJ"];
    let word = word.trim_matches(['.', ':', '=']);
    let known = word.len() >= 16 && PREFIXES.iter().any(|p| word.starts_with(p));
    let aws = word.len() == 20 && word.starts_with("AKIA");
    let telegram = word
        .strip_prefix("bot")
        .unwrap_or(word)
        .split_once(':')
        .is_some_and(|(id, key)| id.len() >= 8 && id.bytes().all(|b| b.is_ascii_digit()) && key.len() >= 30);
    known || aws || telegram
}

/// Текст человека для задачи: очищен, без секретов, не длиннее предела.
pub fn said(text: &str) -> String {
    let text = redact(&clean(text));
    short(text.trim(), TEXT)
}

fn short(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}

/// Последняя ошибка лога вместе со следом; ошибки не видно — его конец. Уже без секретов.
pub fn last_error(log: &str) -> String {
    let text = clean(log);
    let lines: Vec<&str> = text.trim_end().lines().collect();
    let cut = hidden(&lines);
    let (first, last) = match lines.iter().rposition(|l| failed(l)) {
        Some(at) => around(&lines, at),
        None => (lines.len().saturating_sub(TAIL), lines.len()),
    };
    // Длинный след режется сверху: сама ошибка в конце у Python и в начале у остальных.
    let first = first.max(last.saturating_sub(BLOCK));
    let shown = (first..last).map(|i| if cut[i] { HIDDEN.to_owned() } else { short(lines[i], LINE) });
    shown.collect::<Vec<_>>().join("\n").trim().to_owned()
}

/// Строка последней ошибки лога без секретов; ошибки не видно — `None`.
pub fn error_line(log: &str) -> Option<String> {
    let text = clean(log);
    let lines: Vec<&str> = text.lines().collect();
    let at = lines.iter().rposition(|l| failed(l))?;
    Some(if hidden(&lines)[at] { HIDDEN.to_owned() } else { short(lines[at].trim(), LINE) })
}

fn failed(line: &str) -> bool {
    // Итог прошедшего прогона называет ошибки, которых не было.
    let lower = line.to_lowercase().replace("0 failed", "").replace("0 errors", "");
    ["error", "panic", "exception", "traceback", "fatal", "fail", "ошибка"].iter().any(|w| lower.contains(w))
}

/// Строка следа под ошибкой или над ней.
fn traced(line: &str) -> bool {
    let code = line.trim_start();
    line.starts_with([' ', '\t']) && !code.is_empty()
        || ["at ", "note:", "Caused by", "-->", "|"].iter().any(|s| code.starts_with(s))
}

/// Границы блока вокруг строки `at`, конец не включён.
fn around(lines: &[&str], at: usize) -> (usize, usize) {
    let mut first = at;
    while first > 0 && at - first < BLOCK && (traced(lines[first - 1]) || failed(lines[first - 1])) {
        first -= 1;
    }
    let mut last = at + 1;
    // Сообщение паники Rust стоит строкой ниже двоеточия.
    if lines[at].ends_with(':') && last < lines.len() {
        last += 1;
    }
    while last < lines.len() && last - at < BLOCK && traced(lines[last]) {
        last += 1;
    }
    (first, last)
}

/// Файл проекта, на который указывает текст.
#[derive(Debug, PartialEq, Eq)]
pub struct Found {
    pub path: String,
    /// Имена из текста, что в нём встретились.
    pub names: Vec<String>,
}

/// Файлы проекта `dir` по путям и именам из текста ошибки; сначала названные путём.
pub fn find(dir: &Path, text: &str) -> Vec<Found> {
    let tracked = places::tracked(dir);
    let mut hits: BTreeMap<String, (usize, Vec<String>)> = BTreeMap::new();
    let mut names: Vec<&str> = Vec::new();
    let words = text.split(|c: char| c.is_whitespace() || "()[]{}<>'\",;`=«»".contains(c));
    for word in words {
        let path = word.split(':').next().unwrap_or_default().trim_end_matches(['.', '!', '?']);
        let path = path.strip_prefix("./").unwrap_or(path);
        if !path.contains(['.', '/']) {
            continue;
        }
        // Путь в логе бывает полным, а в тексте человека — только именем файла.
        let ends = |long: &str, short: &str| long.strip_suffix(short).is_some_and(|head| head.ends_with('/'));
        let named: Vec<&String> =
            tracked.iter().filter(|f| path == f.as_str() || ends(path, f) || ends(f, path)).collect();
        if named.len() <= COMMON {
            named.into_iter().for_each(|f| hits.entry(f.clone()).or_default().0 += NAMES);
        }
    }
    for (at, word) in
        text.match_indices(|c: char| c.is_alphabetic() || c == '_').filter_map(|(at, _)| word_at(text, at))
    {
        let after = &text[at + word.len()..];
        let quoted = text[..at].ends_with('`') && after.starts_with('`');
        // `charge_card`, `CartTotal`, `pay(` — имя из кода, а не слово языка.
        let code = word.contains('_')
            || after.starts_with('(')
            || quoted
            || word.chars().skip(1).any(char::is_uppercase) && word.chars().any(char::is_lowercase);
        if word.len() >= 4 && code && !names.contains(&word) && names.len() < NAMES {
            names.push(word);
        }
    }
    for name in names {
        let found = places::git(dir, &["-c", "core.quotePath=false", "grep", "-lwIF", "-e", name]);
        if found.len() <= COMMON {
            for file in found {
                let hit = hits.entry(file).or_default();
                hit.0 += 1;
                hit.1.push(name.to_owned());
            }
        }
    }
    let mut files: Vec<_> = hits.into_iter().collect();
    files.sort_by_key(|(_, (score, _))| std::cmp::Reverse(*score));
    files.into_iter().take(FILES).map(|(path, (_, names))| Found { path, names }).collect()
}

/// Слово, которое начинается в `at`; из середины слова — ничего.
fn word_at(text: &str, at: usize) -> Option<(usize, &str)> {
    let part = |c: char| c.is_alphanumeric() || c == '_';
    if text[..at].ends_with(part) {
        return None;
    }
    let end = text[at..].find(|c: char| !part(c)).map_or(text.len(), |n| at + n);
    Some((at, &text[at..end]))
}

/// Версия проекта из его манифеста `name`.
pub fn version(name: &str, body: &str) -> Option<String> {
    let found = match name {
        "package.json" => serde_json::from_str::<serde_json::Value>(body).ok()?.get("version")?.as_str()?.to_owned(),
        "VERSION" => body.lines().next()?.to_owned(),
        _ => {
            let mut ours = false;
            body.lines().find_map(|line| {
                let line = line.trim();
                if line.starts_with('[') {
                    ours = ["[package]", "[workspace.package]", "[project]", "[tool.poetry]"].contains(&line);
                }
                let value = line.strip_prefix("version")?.trim_start().strip_prefix('=')?.trim();
                let value = value.strip_prefix(['"', '\''])?;
                ours.then(|| value.split(['"', '\'']).next().unwrap_or_default().to_owned())
            })?
        }
    };
    // Только похожее на версию: в манифесте может оказаться что угодно.
    let found = found.trim();
    let shaped = found.len() <= 40
        && found.contains(|c: char| c.is_ascii_digit())
        && found.chars().all(|c| c.is_ascii_alphanumeric() || ".+-".contains(c));
    (shaped && !secret(found)).then(|| found.to_owned())
}
