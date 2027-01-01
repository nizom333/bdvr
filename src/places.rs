//! Файлы, с которых начать задачу, если в ней не сказано, где смотреть. Без модели: имена из текста
//! задачи ищет git, иначе каждая сессия тратит на тот же поиск свои токены.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::forest::{self, Forest};
use crate::merge;
use crate::model::Issue;
use crate::work::{INERT, REAL};

/// Сколько файлов назвать: длинный список — снова поиск.
const FILES: usize = 5;
/// Имя, которое есть в большем числе файлов, ни на что не указывает.
const COMMON: usize = 5;
/// Сколько имён искать: каждое — запуск git.
const NAMES: usize = 12;
/// Короче — обычно слово языка, а не имя из кода.
const SHORT: usize = 4;
/// Сколько задач назвать у файла из истории.
const TASKS: usize = 3;

/// Файлы проекта `dir`, где встречаются имена из задачи; пусто — задача называет файлы сама или искать нечего.
pub fn find(dir: &Path, is: &Issue) -> Vec<String> {
    let text = [&is.description, &is.acceptance_criteria, &is.notes].map(String::as_str).join("\n");
    let tracked = git(dir, &["ls-files"]);
    if text.contains("Where to look") || tracked.iter().any(|f| f.contains('/') && text.contains(f.as_str())) {
        return Vec::new();
    }
    let mut hits: BTreeMap<String, usize> = BTreeMap::new();
    for name in names(&text) {
        let named: Vec<String> = tracked.iter().filter(|f| f.rsplit('/').next() == Some(name)).cloned().collect();
        let found = if named.is_empty() { git(dir, &["grep", "-lwIF", "-e", name]) } else { named };
        if found.len() <= COMMON {
            found.into_iter().for_each(|f| *hits.entry(f).or_default() += 1);
        }
    }
    let mut files: Vec<(String, usize)> = hits.into_iter().collect();
    // Сортировка устойчивая: при равном числе имён порядок остаётся по алфавиту.
    files.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    files.into_iter().take(FILES).map(|(f, _)| f).collect()
}

/// Строка о найденных файлах для первого сообщения сессии.
pub fn hint(files: &[String]) -> Option<String> {
    (!files.is_empty())
        .then(|| format!("Files with names from the task, found by a script, maybe not all: {}", files.join(", ")))
}

/// Сколько последних коммитов смотреть: весь журнал большого проекта читать незачем.
const HISTORY: &str = "--max-count=2000";

/// Что видно из журнала git одним проходом.
pub(crate) struct Past<'a> {
    /// Файлы, что меняли названные задачи: коммиты, в заголовке которых названа задача (так их
    /// подписывает правило сессии). Удалённых с тех пор нет.
    pub changed: HashMap<&'a str, BTreeSet<String>>,
    /// Что git удалял, кроме переименований; среди этих путей бывают и заведённые заново.
    pub deleted: Vec<String>,
}

/// `present` — файлы проекта из git.
pub(crate) fn history<'a>(dir: &Path, ids: &BTreeSet<&'a str>, present: &[String]) -> Past<'a> {
    let present: BTreeSet<&str> = present.iter().map(String::as_str).collect();
    // Знак \x01 отличает заголовок коммита от имени файла.
    let log = ["-c", "core.quotePath=false", "log", HISTORY, "-M", "--relative", "--name-status", "--format=%x01%s"];
    let mut past = Past { changed: HashMap::new(), deleted: Vec::new() };
    let mut named: Vec<&str> = Vec::new();
    for line in git(dir, &log) {
        if let Some(subject) = line.strip_prefix('\u{1}') {
            let words = subject.split(|c: char| !c.is_alphanumeric() && !"-_.".contains(c));
            named = words.filter_map(|w| ids.get(w.trim_end_matches('.')).copied()).collect();
            continue;
        }
        // «M\tпуть», у переименованного — «R100\tстарый\tновый».
        let Some((status, paths)) = line.split_once('\t') else { continue };
        let path = paths.rsplit('\t').next().unwrap_or(paths);
        if status == "D" {
            past.deleted.push(path.to_owned());
        } else if present.contains(path) {
            for id in &named {
                past.changed.entry(id).or_default().insert(path.to_owned());
            }
        }
    }
    past
}

/// Чем закрытая задача `old` похожа на `is`, и насколько: общий эпик — слабее всего.
fn likeness(is: &Issue, old: &Issue) -> Option<(usize, &'static str)> {
    let files = |x: &Issue| forest::named(&x.description).into_iter().collect::<BTreeSet<_>>();
    let title = merge::alike(&is.title, &old.title).map(|_| (2, "alike title"));
    let shared = || (!files(is).is_disjoint(&files(old))).then_some((2, "shared file"));
    let epic = || (!is.parent.is_empty() && is.parent == old.parent).then_some((1, "same epic"));
    title.or_else(shared).or_else(epic)
}

/// Раздел справки: до пяти файлов, которые меняли похожие закрытые задачи, кроме названных в самой
/// задаче. Без модели; `None` — сказать нечего.
pub fn past(dir: &Path, forest: &Forest, is: &Issue) -> Option<String> {
    let closed = forest.issues().filter(|x| x.closed() && x.id != is.id);
    let alike: BTreeMap<&str, (usize, &str)> = closed.filter_map(|x| Some((x.id.as_str(), likeness(is, x)?))).collect();
    if alike.is_empty() {
        return None;
    }
    // История всех закрытых: файл, что меняют все подряд, при равном весе идёт после редкого.
    let ids = forest.issues().filter(|x| x.closed()).map(|x| x.id.as_str()).collect();
    let history = history(dir, &ids, &tracked(dir)).changed;
    let known: BTreeSet<String> = forest::named(&is.description).into_iter().collect();
    let mut files: BTreeMap<&String, (usize, Vec<String>)> = BTreeMap::new();
    for (id, (weight, why)) in &alike {
        for file in history.get(id).into_iter().flatten().filter(|f| !known.contains(*f)) {
            let seen = files.entry(file).or_default();
            seen.0 += weight;
            seen.1.push(format!("{id} ({why})"));
        }
    }
    let mut files: Vec<_> = files.into_iter().collect();
    files.sort_by_cached_key(|(file, (weight, _))| {
        (std::cmp::Reverse(*weight), history.values().filter(|f| f.contains(*file)).count())
    });
    let line = |(file, (_, tasks)): &(&String, (usize, Vec<String>))| {
        let more = tasks.len().saturating_sub(TASKS);
        let more = if more > 0 { format!(" and {more} more") } else { String::new() };
        format!("- {file}: {}{more}", tasks[..tasks.len().min(TASKS)].join(", "))
    };
    let lines: Vec<String> = files.iter().take(FILES).map(line).collect();
    (!lines.is_empty()).then(|| {
        format!(
            "# Files that closed tasks like this one changed\n\nFound by a script in git log (commits with the task \
             id in the subject): a hint where to look, not a list to change.\n\n{}",
            lines.join("\n")
        )
    })
}

/// Сколько байт файлов прикладывать к первому сообщению: 30 КиБ, решение в bdvr-9st. Они остаются в
/// контексте на всю сессию, а окупаются тем, что файл не открывают отдельным запросом.
const ATTACHED: u64 = 30 * 1024;

/// Файл больше этого не режем: такой обычно собран программой.
const LARGEST: u64 = 1024 * 1024;
/// Объявлений одного имени больше — непонятно, какое нужно.
const OFTEN: usize = 3;
/// Сколько строк брать от одного объявления: длиннее сессия дочитает сама.
const LONGEST: usize = 100;

/// Файлы из «Where to look», которые уходят с первым сообщением.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Attached {
    /// Путь в проекте и размер в байтах.
    pub files: Vec<(String, u64)>,
    /// Куски больших файлов.
    pub parts: Vec<Part>,
    /// Не поместились или названное в них не нашлось: их сессия откроет сама.
    pub rest: Vec<String>,
    /// Копии уже приложенного: путь и файл с тем же содержимым.
    pub same: Vec<(String, String)>,
}

/// Куски одного файла.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Part {
    pub path: String,
    /// Номера строк с единицы, концы включительно.
    pub lines: Vec<(usize, usize)>,
    /// Те же строки с номерами.
    pub text: String,
}

impl Part {
    /// «3, 10-20».
    pub fn ranges(&self) -> String {
        let one = |&(a, b): &(usize, usize)| if a == b { a.to_string() } else { format!("{a}-{b}") };
        self.lines.iter().map(one).collect::<Vec<_>>().join(", ")
    }
}

/// Что приложить из рабочей копии `dir`. `closed` — папки и файлы, закрытые сессиям.
pub fn attach(dir: &Path, is: &Issue, closed: &[PathBuf]) -> Attached {
    let mut out = Attached::default();
    let mut wanted: Vec<(String, Vec<String>)> = Vec::new();
    for place in forest::places(&is.description) {
        match wanted.iter_mut().find(|(path, _)| *path == place.path) {
            Some((_, names)) => names.extend(place.names),
            None => wanted.push((place.path, place.names)),
        }
    }
    let Ok(root) = dir.canonicalize() else { return out };
    if wanted.is_empty() {
        return out;
    }
    let tracked = tracked(dir);
    let mut left = ATTACHED;
    for (path, names) in wanted {
        if !tracked.contains(&path) {
            continue;
        }
        let Some(size) = plain(&root, &path, closed) else { continue };
        let body = || fs::read(root.join(&path)).ok();
        let copy = |(of, n): &&(String, u64)| {
            *n == size && body().is_some_and(|b| fs::read(root.join(of)).is_ok_and(|o| o == b))
        };
        if let Some((of, _)) = out.files.iter().find(copy) {
            out.same.push((path, of.clone()));
            continue;
        }
        if size <= left {
            left -= size;
            out.files.push((path, size));
            continue;
        }
        let (part, whole) = cut(&root.join(&path), &path, &names, left);
        if !whole {
            out.rest.push(path);
        }
        if let Some(part) = part {
            left -= part.text.len() as u64;
            out.parts.push(part);
        }
    }
    out
}

/// Файлы проекта `dir` из git.
pub fn tracked(dir: &Path) -> Vec<String> {
    git(dir, &["-c", "core.quotePath=false", "ls-files"])
}

/// Куда переехали переименованные файлы `dir`: старый путь — нынешний. Удалённых здесь нет.
pub fn renames(dir: &Path) -> HashMap<String, String> {
    let log = ["-c", "core.quotePath=false", "log", "--diff-filter=R", "-M", "--name-status", "--format="];
    // Сначала новые коммиты: у пути, названного дважды, верен последний переезд.
    let mut next: HashMap<String, String> = HashMap::new();
    for line in git(dir, &log) {
        let mut fields = line.split('\t').skip(1);
        if let (Some(old), Some(new)) = (fields.next(), fields.next()) {
            next.entry(old.to_owned()).or_insert_with(|| new.to_owned());
        }
    }
    let tracked: HashSet<String> = tracked(dir).into_iter().collect();
    let now = |old: &String| {
        let mut at = old;
        // Имя могли вернуть на место: цепочка не длиннее числа переездов.
        for _ in 0..next.len() {
            at = next.get(at)?;
            if tracked.contains(at) {
                return Some(at.clone());
            }
        }
        None
    };
    next.keys().filter_map(|old| Some((old.clone(), now(old)?))).collect()
}

/// В скольких файлах `dir` из git есть `name` целым словом.
pub fn mentioning(dir: &Path, name: &str) -> usize {
    git(dir, &["grep", "-l", "-w", "-F", "-e", name]).len()
}

/// Куски вокруг объявлений `names` не больше `left` байт и все ли имена в них попали.
fn cut(at: &Path, path: &str, names: &[String], left: u64) -> (Option<Part>, bool) {
    let small = at.metadata().is_ok_and(|m| m.len() <= LARGEST);
    let body = small.then(|| fs::read_to_string(at).ok()).flatten().filter(|b| !b.contains('\0'));
    let Some(body) = body else { return (None, false) };
    let lines: Vec<&str> = body.lines().collect();
    let mut part = Part { path: path.to_owned(), ..Part::default() };
    let mut whole = !names.is_empty();
    for name in names {
        let name = bare(name);
        let found: Vec<usize> = (0..lines.len()).filter(|&i| declares(lines[i], name)).collect();
        if found.is_empty() || found.len() > OFTEN {
            whole = false;
            continue;
        }
        let ranges = merged(part.lines.iter().copied().chain(found.into_iter().map(|i| block(&lines, i))));
        let text = numbered(&lines, &ranges);
        if text.len() as u64 <= left {
            (part.lines, part.text) = (ranges, text);
        } else {
            whole = false;
        }
    }
    ((!part.lines.is_empty()).then_some(part), whole)
}

/// `Queue::take()`, `Cart.apply` и `Vec<T>` — ищется само имя.
fn bare(name: &str) -> &str {
    let name = name.split(['(', '<']).next().unwrap_or_default().trim().trim_end_matches('!');
    name.rsplit([':', '.']).next().unwrap_or_default()
}

/// Объявляет ли строка имя. Без разбора языка: перед именем слово объявления, а у метода без
/// такого слова (TypeScript, Java) — скобка после имени и «{» в конце строки.
fn declares(line: &str, name: &str) -> bool {
    const WORDS: [&str; 17] = [
        "fn",
        "function",
        "func",
        "def",
        "struct",
        "enum",
        "trait",
        "type",
        "class",
        "interface",
        "const",
        "static",
        "mod",
        "namespace",
        "record",
        "impl",
        "macro_rules!",
    ];
    const NOT_A_METHOD: [&str; 9] = ["if", "while", "for", "switch", "return", "match", "new", "else", "await"];
    let code = line.trim();
    if name.is_empty() || ["//", "/*", "*", "#"].iter().any(|c| code.starts_with(c)) {
        return false;
    }
    let part_of_word = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    code.match_indices(name).any(|(at, _)| {
        let (before, after) = (&code[..at], &code[at + name.len()..]);
        if before.ends_with(part_of_word) || after.starts_with(part_of_word) {
            return false;
        }
        let head = before.trim_end_matches(['*', '&', ' ']);
        let head = head.strip_suffix(" mut").unwrap_or(head);
        let last = head.rsplit(char::is_whitespace).next().unwrap_or_default();
        // Переменная внутри функции — не то объявление, что ищут.
        let top = !line.starts_with(char::is_whitespace) && ["let", "var", "val"].contains(&last);
        // Получатель метода в Go: `func (q *Queue) Step`.
        let receiver = head.starts_with("func (") && head.ends_with(')');
        let method = after.starts_with(['(', '<'])
            && code.ends_with('{')
            && !before.contains(['.', '(', '=', '"', '\''])
            && !NOT_A_METHOD.contains(&before.split_whitespace().next().unwrap_or(name));
        WORDS.contains(&last) || top || receiver || method
    })
}

/// Строки объявления: комментарии над ним и всё, что вложено в него по отступам.
fn block(lines: &[&str], at: usize) -> (usize, usize) {
    let indent = |line: &str| line.len() - line.trim_start().len();
    let above = |line: &str| ["//", "#", "/*", "*", "@"].iter().any(|c| line.trim_start().starts_with(c));
    let mut first = at;
    while first > 0 && at - first < LONGEST && above(lines[first - 1]) {
        first -= 1;
    }
    let base = indent(lines[at]);
    let mut last = at;
    for (i, line) in lines.iter().enumerate().skip(at + 1).take(LONGEST) {
        let code = line.trim();
        if code.is_empty() {
            continue;
        }
        // На отступе объявления его продолжают скобки подписи, а заканчивает закрывающая.
        let goes_on = indent(line) == base && (code.starts_with(['{', ')', ']']) || code == "where");
        if indent(line) > base || goes_on {
            last = i;
            continue;
        }
        if indent(line) == base && (code.starts_with('}') || code == "end") {
            last = i;
        }
        break;
    }
    (first + 1, last + 1)
}

/// Пересекающиеся и соседние — одним куском.
fn merged(ranges: impl Iterator<Item = (usize, usize)>) -> Vec<(usize, usize)> {
    let mut sorted: Vec<(usize, usize)> = ranges.collect();
    sorted.sort_unstable();
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (first, last) in sorted {
        match out.last_mut() {
            Some(before) if first <= before.1 + 1 => before.1 = before.1.max(last),
            _ => out.push((first, last)),
        }
    }
    out
}

fn numbered(lines: &[&str], ranges: &[(usize, usize)]) -> String {
    let numbers = ranges.iter().flat_map(|&(first, last)| first..=last);
    numbers.map(|n| format!("{n}\t{}\n", lines[n - 1])).collect()
}

/// Размер файла, если это обычный текст внутри `root`, а не ссылка наружу и не закрытое.
fn plain(root: &Path, path: &str, closed: &[PathBuf]) -> Option<u64> {
    let at = root.join(path);
    let real = at.canonicalize().ok()?;
    let shut = |c: &PathBuf| real.starts_with(c.canonicalize().as_ref().unwrap_or(c));
    if !real.starts_with(root) || !fs::symlink_metadata(&at).ok()?.is_file() || closed.iter().any(shut) {
        return None;
    }
    let size = real.metadata().ok()?.len();
    // Большой не приложим в любом случае: читать его незачем.
    let text = size > ATTACHED || fs::read(&real).is_ok_and(|b| !b.contains(&0) && String::from_utf8(b).is_ok());
    (size > 0 && text).then_some(size)
}

impl Attached {
    /// Содержимое файла с кусками; `None` — кусков нет.
    pub fn excerpts(&self) -> Option<String> {
        let part = |p: &Part| format!("\n=== {}, lines {} ===\n{}", p.path, p.ranges(), p.text);
        (!self.parts.is_empty()).then(|| {
            let parts: String = self.parts.iter().map(part).collect();
            format!("Parts of files, not whole files; the number before a line is its number in the file.\n{parts}")
        })
    }

    /// Строки для первого сообщения; `excerpts` — куда положены куски. Содержимое вкладывает сам
    /// Claude Code по `@пути`: тогда файл считается прочитанным и его можно сразу править, а команда
    /// или `@имя` внутри него остаются текстом [проба 22.12.2026]. Содержимое в самом сообщении прошло
    /// бы через подстановки скилла. Файл вне рабочей копии так же читается [проба 23.12.2026].
    pub fn message(&self, dir: &Path, excerpts: &Path) -> Option<String> {
        let mut said = Vec::new();
        if !self.files.is_empty() {
            let paths: Vec<String> =
                self.files.iter().map(|(f, _)| format!("@\"{}\"", dir.join(f).display())).collect();
            said.push(format!(
                "Files from `Where to look`, attached in full from your worktree, no need to open them: {}",
                paths.join(" ")
            ));
        }
        if !self.parts.is_empty() {
            let cut: Vec<String> = self.parts.iter().map(|p| format!("{} (lines {})", p.path, p.ranges())).collect();
            said.push(format!(
                "Parts of bigger files from your worktree, cut around the names in `Where to look`: {}. They are in \
                 @\"{}\". This is not the files themselves: before editing one, Read the lines you are going to change.",
                cut.join(", "),
                excerpts.display()
            ));
        }
        if !self.same.is_empty() {
            let pairs: Vec<String> = self.same.iter().map(|(path, of)| format!("{path} = {of}")).collect();
            said.push(format!("Not attached, byte for byte the same as an attached file: {}", pairs.join(", ")));
        }
        if !self.rest.is_empty() {
            said.push(format!("Too big to attach, open them yourself: {}", self.rest.join(", ")));
        }
        (!said.is_empty()).then(|| said.join("\n"))
    }
}

/// Имена из кода: слова между обратными кавычками, без повторов.
fn names(text: &str) -> BTreeSet<&str> {
    let quoted = text.split('`').skip(1).step_by(2);
    let clean = quoted.map(|q| q.trim().trim_end_matches("()")).map(|q| q.rsplit("::").next().unwrap_or(q));
    clean.filter(|q| q.len() >= SHORT && !q.contains(char::is_whitespace)).take(NAMES).collect()
}

/// Строки ответа git; не ответил — пусто: подсказка не стоит остановки задачи.
pub fn git(dir: &Path, args: &[&str]) -> Vec<String> {
    let out = Command::new("git").envs(REAL).args(INERT).arg("-C").arg(dir).args(args).stdin(Stdio::null()).output();
    out.map(|o| String::from_utf8_lossy(&o.stdout).lines().map(str::to_owned).collect()).unwrap_or_default()
}
