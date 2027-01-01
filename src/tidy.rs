//! Уборка: плохой код агенты берут за образец. Места ищет скрипт, модель выбирает из найденного, а
//! чинят их обычные задачи очереди — после того как человек их вернёт.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, anyhow};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::board::Board;
use crate::claude::{Claude, Question, Reply};
use crate::forest::{self, GROUP_PREFIX};
use crate::model::{Issue, Status};
use crate::places::git;
use crate::review::{self, Finding};
use crate::study::is_test;
use crate::tasks::Door;
use crate::words;
use crate::work::skips;

pub const MODEL: &str = "sonnet";
pub const EFFORT: &str = "medium";

/// Потолок цены в долларах: модель читает не больше `PER_KIND` мест каждого вида.
pub const BUDGET: &str = "3";

/// Форма ответа.
pub const SCHEMA: &str = r#"{"type":"object","properties":{"tasks":{"type":"array","items":{"type":"object","properties":{"title":{"type":"string"},"spots":{"type":"array","items":{"type":"integer"}},"what":{"type":"string"},"check":{"type":"string"}},"required":["title","spots","what","check"]}},"rules":{"type":"array","items":{"type":"object","properties":{"title":{"type":"string"},"defects":{"type":"array","items":{"type":"integer"}},"message":{"type":"string"}},"required":["title","defects","message"]}}},"required":["tasks","rules"]}"#;

/// Больше задач за раз не заводится.
const TASKS: usize = 5;

/// Столько же строк в файле допускает Pylint (max-module-lines).
const LONG_FILE: usize = 1000;

/// И в функции — Clippy (`too_many_lines`).
const LONG_FUNCTION: usize = 100;

/// Сколько значащих строк подряд считать повтором, а не совпадением.
const REPEAT: usize = 12;

/// Столько коммитов за три месяца — файл меняют чаще раза в неделю.
const HOT: usize = 13;
pub(crate) const LATELY: &str = "--since=90.days";

/// Сколько мест каждого вида показать модели.
const PER_KIND: usize = 4;

/// Больше — это данные, а не код.
const BIG: u64 = 1024 * 1024;

const CODE: [&str; 24] = [
    "rs", "js", "mjs", "cjs", "ts", "jsx", "tsx", "vue", "svelte", "php", "py", "go", "java", "kt", "swift", "rb", "c",
    "h", "cc", "cpp", "cs", "sh", "dart", "scala",
];

/// Чужое и порождённое: чистить там нечего.
const FOREIGN: [&str; 8] =
    ["vendor", "node_modules", "dist", "build", "generated", "third_party", "migrations", "fixtures"];

/// Строка описания задачи, по которой уборка узнаёт уже заведённое.
const MARK: &str = "tidy: ";

/// Группа её задач.
pub const GROUP: &str = "tidy";

/// Запись доски: что находили ревью.
const DEFECTS: &str = "defects";

/// Запись доски: через сколько спецификаций убирать самой, и сколько уже прошло.
const EVERY: &str = "tidy every";

/// Сколько последних находок помнить.
const KEPT: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Function,
    Repeat,
    Skipped,
    File,
    Hot,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Function => "function",
            Self::Repeat => "repeat",
            Self::Skipped => "skipped",
            Self::File => "file",
            Self::Hot => "hot",
        }
    }
}

/// Место, которое нашёл скрипт.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spot {
    pub kind: Kind,
    /// Файлы; у повтора их бывает два.
    pub paths: Vec<String>,
    /// Имя функции.
    pub name: String,
    /// Первая строка в каждом файле.
    pub lines: Vec<usize>,
    /// Сколько строк, пропусков или коммитов.
    pub size: usize,
    /// Сколько коммитов меняли файлы за три месяца.
    pub commits: usize,
}

impl Spot {
    /// По этому узнают уже заведённое. Номеров строк здесь нет: они сдвигаются.
    pub fn key(&self) -> String {
        let name = if self.name.is_empty() { String::new() } else { format!(" {}", self.name) };
        format!("{} {}{name}", self.kind.name(), self.paths.join(" + "))
    }
}

/// Дефект, который нашло ревью.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Defect {
    pub at: Timestamp,
    /// Чьё это было ревью: эпика или группы.
    pub name: String,
    pub text: String,
    /// Правило о нём уже предложено.
    #[serde(default)]
    pub ruled: bool,
}

/// Задача, которую предлагает завести уборка.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chore {
    pub title: String,
    pub text: String,
    /// Номера дефектов, о которых это правило.
    pub defects: Vec<usize>,
}

/// Ищет места в файлах проекта, которые знает git.
pub fn scan(dir: &Path) -> Vec<Spot> {
    let mut commits: HashMap<String, usize> = HashMap::new();
    for file in git(dir, &["-c", "core.quotePath=false", "log", LATELY, "--format=", "--name-only"]) {
        *commits.entry(file).or_default() += 1;
    }
    let changed = |paths: &[String]| paths.iter().filter_map(|p| commits.get(p)).sum();
    let mut spots = Vec::new();
    let mut texts: Vec<(String, String)> = Vec::new();
    for path in git(dir, &["-c", "core.quotePath=false", "ls-files"]) {
        let at = dir.join(&path);
        let plain = fs::symlink_metadata(&at).is_ok_and(|m| m.is_file() && m.len() <= BIG);
        if !ours(&path) || !plain {
            continue;
        }
        if let Ok(text) = fs::read_to_string(&at) {
            texts.push((path, text));
        }
    }
    let mut add = |kind, paths: Vec<String>, name: &str, lines, size| {
        let commits = changed(&paths);
        spots.push(Spot { kind, paths, name: name.to_owned(), lines, size, commits });
    };
    for (path, text) in &texts {
        // В Rust тесты лежат и рядом с кодом, а в остальном коде похожее — чаще просто слова.
        let off = |l: &str| is_test(path) || l.trim_start().starts_with("#[ignore");
        let skipped: Vec<usize> =
            text.lines().enumerate().filter(|(_, l)| off(l) && skips(l, path)).map(|(i, _)| i + 1).collect();
        if !skipped.is_empty() {
            add(Kind::Skipped, vec![path.clone()], "", vec![skipped[0]], skipped.len());
        }
        // Тест длинный и похожий на соседний — обычное дело.
        if is_test(path) {
            continue;
        }
        let size = text.lines().count();
        if size > LONG_FILE {
            add(Kind::File, vec![path.clone()], "", vec![1], size);
        }
        if let Some(n) = commits.get(path).filter(|n| **n >= HOT) {
            add(Kind::Hot, vec![path.clone()], "", vec![1], *n);
        }
        for (name, line, size) in functions(text) {
            if size > LONG_FUNCTION {
                add(Kind::Function, vec![path.clone()], &name, vec![line], size);
            }
        }
    }
    for ((a, b), (lines, size)) in repeats(&texts) {
        let paths = if a == b { vec![a] } else { vec![a, b] };
        add(Kind::Repeat, paths, "", lines, size);
    }
    // Чаще меняют — чаще и читают; при равных — что больше.
    spots.sort_by(|a, b| {
        a.kind
            .cmp(&b.kind)
            .then((b.size * (b.commits + 1)).cmp(&(a.size * (a.commits + 1))))
            .then(a.paths.cmp(&b.paths))
    });
    spots
}

/// Код самого проекта.
pub(crate) fn ours(path: &str) -> bool {
    let known = path.rsplit_once('.').is_some_and(|(_, ext)| CODE.contains(&ext));
    known && !path.contains(".min.") && !path.split('/').any(|part| FOREIGN.contains(&part))
}

/// Функции, у которых есть слово-начало: имя, строка и длина. Конец виден по отступу — так
/// обходимся без разбора каждого языка; функция без такого слова (стрелка в JS) не находится.
fn functions(text: &str) -> Vec<(String, usize, usize)> {
    let mut out: Vec<(String, usize, usize)> = Vec::new();
    // Ещё не закрытые: отступ и место в `out`. Отступы растут, поэтому файл проходится один раз.
    let mut open: Vec<(usize, usize)> = Vec::new();
    let mut total = 0;
    for (i, line) in text.lines().enumerate() {
        total = i + 1;
        let body = line.trim_start();
        // Заголовок в несколько строк: `) -> T {`, `where`, скобка на своей строке.
        if body.is_empty() || body.starts_with([')', '{']) || body.starts_with("where") {
            continue;
        }
        let indent = line.len() - body.len();
        let own = usize::from(body.starts_with('}') || body == "end");
        while let Some(&(_, at)) = open.last().filter(|(outer, _)| *outer >= indent) {
            out[at].2 = i + own + 1 - out[at].1;
            open.pop();
        }
        if let Some(name) = function(body) {
            open.push((indent, out.len()));
            out.push((name, i + 1, 0));
        }
    }
    for (_, at) in open {
        out[at].2 = total + 1 - out[at].1;
    }
    out
}

fn function(line: &str) -> Option<String> {
    let line = line.trim_start();
    if line.starts_with(['/', '#', '*', '"', '\'']) {
        return None;
    }
    let mut words = line.split_whitespace();
    // До слова-начала — только `pub`, `async`, `static` и подобные.
    let at = words.position(|w| matches!(w, "fn" | "function" | "func" | "def" | "fun")).filter(|at| *at <= 4)?;
    let mut rest = line.split_whitespace().skip(at + 1).collect::<Vec<_>>().join(" ");
    // Метод в Go: `func (c *Cart) Total()`.
    if rest.starts_with('(') {
        rest = rest.split_once(')')?.1.trim_start().to_owned();
    }
    let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
    (!name.is_empty()).then_some(name)
}

type Repeats = BTreeMap<(String, String), (Vec<usize>, usize)>;

/// Одинаковые куски: пара файлов, первые строки и сколько строк совпало всего.
fn repeats(texts: &[(String, String)]) -> Repeats {
    let files: Vec<(&str, Vec<(usize, &str)>)> = texts
        .iter()
        .filter(|(path, _)| !is_test(path))
        .map(|(path, text)| {
            let lines = text.lines().enumerate().map(|(i, l)| (i + 1, l.trim()));
            (path.as_str(), lines.filter(|(_, l)| telling(l)).collect())
        })
        .collect();
    let mut seen: HashMap<Vec<&str>, (usize, usize)> = HashMap::new();
    let mut out = Repeats::new();
    for (f, (path, lines)) in files.iter().enumerate() {
        let mut i = 0;
        while i + REPEAT <= lines.len() {
            let window: Vec<&str> = lines[i..i + REPEAT].iter().map(|(_, l)| *l).collect();
            let Some(&(g, j)) = seen.get(&window) else {
                seen.insert(window, (f, i));
                i += 1;
                continue;
            };
            let first = &files[g];
            // Кусок не совпадает сам с собой со сдвигом.
            if g == f && j + REPEAT > i {
                i += 1;
                continue;
            }
            let mut n = REPEAT;
            while i + n < lines.len() && first.1.get(j + n).is_some_and(|(_, l)| *l == lines[i + n].1) {
                n += 1;
            }
            let entry = out
                .entry((first.0.to_owned(), (*path).to_owned()))
                .or_insert_with(|| (vec![first.1[j].0, lines[i].0], 0));
            entry.1 += n;
            i += n;
        }
    }
    out
}

/// Скобки, подключения и комментарии похожи везде.
fn telling(line: &str) -> bool {
    let dull = ["//", "/*", "*", "#", "use ", "import ", "from ", "}"];
    line.chars().filter(|c| c.is_alphanumeric()).count() > 2 && !dull.iter().any(|d| line.starts_with(d))
}

/// Что показать модели: без уже заведённого и без файлов, которые сейчас правит другая задача.
pub fn fresh(spots: Vec<Spot>, issues: &[Issue], working: &[String]) -> Vec<Spot> {
    let known: BTreeSet<&str> =
        issues.iter().flat_map(|is| is.description.lines()).filter_map(|l| l.strip_prefix(MARK)).collect();
    let busy: BTreeSet<String> = issues
        .iter()
        .filter(|is| is.status == Status::InProgress || working.contains(&is.id))
        .flat_map(|is| forest::named(&is.description))
        .collect();
    let mut taken: BTreeMap<Kind, usize> = BTreeMap::new();
    let new =
        spots.into_iter().filter(|s| !known.contains(s.key().as_str()) && !s.paths.iter().any(|p| busy.contains(p)));
    new.filter(|s| {
        let n = taken.entry(s.kind).or_default();
        *n += 1;
        *n <= PER_KIND
    })
    .collect()
}

/// Запись доски: места, про которые человек сказал «так и надо».
const HIDDEN: &str = "tidy hidden";

/// Больше это место не предлагать.
pub fn hide(board: &Board, spot: &Spot) -> Result<()> {
    let mut all = hidden(board)?;
    all.insert(spot.key());
    board.put(HIDDEN, &all)
}

pub fn hidden(board: &Board) -> Result<BTreeSet<String>> {
    Ok(board.note(HIDDEN)?.unwrap_or_default())
}

/// Найденное скриптом, что ещё стоит показать; модель здесь не спрашивают. `working` — задачи в работе.
pub fn places(dir: &Path, issues: &[Issue], working: &[String], hidden: &BTreeSet<String>) -> Vec<Spot> {
    let mut spots = scan(dir);
    spots.retain(|s| !hidden.contains(&s.key()));
    fresh(spots, issues, working)
}

/// Заводит отложенную задачу об одном месте — без модели.
pub fn record(tasks: &Door, spot: &Spot) -> Result<String> {
    let text = words::tidy_task(&words::spot(spot), words::spot_check(spot.kind), &[spot]);
    filed(tasks, &words::spot_title(spot), &format!("{text}\n{MARK}{}", spot.key()))
}

fn filed(tasks: &Door, title: &str, text: &str) -> Result<String> {
    let id = tasks.found(None, title, text)?;
    tasks.label(&id, &format!("{GROUP_PREFIX}{GROUP}"))?;
    Ok(id)
}

/// Уборка моделью: скрипт находит места, модель выбирает, задачи ждут человека.
pub fn up(board: &Board, tasks: &Door, claude: &Claude, say: &dyn Fn(&str)) -> Result<()> {
    let issues = tasks.list()?;
    let working: Vec<String> = board.queue()?.iter().flat_map(|q| &q.jobs).map(|j| j.issue.clone()).collect();
    let spots = places(&claude.project, &issues, &working, &hidden(board)?);
    let defects = defects(board)?;
    if spots.is_empty() && defects.is_empty() {
        say(words::TIDY_NOTHING);
        return Ok(());
    }
    let mark = format!("{:x}", Timestamp::now().as_nanosecond());
    let Reply { answer, spend, .. } = claude.ask(&Question {
        prompt: prompt(&spots, &defects, &mark),
        schema: SCHEMA,
        model: MODEL,
        effort: EFFORT,
        stranger: Some((&claude.project, BUDGET)),
    })?;
    board.reviewed("уборка", spend, Timestamp::now())?;
    say(&format!("уборка: {}", words::amount(&spend)));
    let chores = choose(answer.map_err(|e| anyhow!("{e}"))?, &spots, &defects)?;
    let mut ids = Vec::new();
    for chore in &chores {
        let id = filed(tasks, &chore.title, &chore.text)?;
        let used: Vec<_> = chore.defects.iter().map(|i| &defects[*i]).collect();
        ruled(board, &used)?;
        say(&format!("заведена {id}: {}", chore.title));
        ids.push(id);
    }
    say(&if ids.is_empty() { words::TIDY_NONE.to_owned() } else { words::tidied(&ids) });
    Ok(())
}

/// Запоминает, что нашло ревью работы `name`.
pub fn remember(board: &Board, name: &str, found: &[Finding], at: Timestamp) -> Result<()> {
    // Сделанное сверх задачи — не ошибка, правило из него не выйдет.
    let found: Vec<_> = found.iter().filter(|f| f.kind != review::Kind::Scope).collect();
    if found.is_empty() {
        return Ok(());
    }
    let mut all: Vec<Defect> = board.note(DEFECTS)?.unwrap_or_default();
    all.extend(found.into_iter().map(|f| Defect {
        at,
        name: name.to_owned(),
        text: words::one_line(&f.text()),
        ruled: false,
    }));
    let old = all.len().saturating_sub(KEPT);
    board.put(DEFECTS, &all.split_off(old))
}

/// Дефекты, о которых правила ещё нет. Все из одного ревью — сравнивать не с чем: пусто.
pub fn defects(board: &Board) -> Result<Vec<Defect>> {
    let mut all: Vec<Defect> = board.note(DEFECTS)?.unwrap_or_default();
    all.retain(|d| !d.ruled);
    let names: BTreeSet<&str> = all.iter().map(|d| d.name.as_str()).collect();
    Ok(if names.len() < 2 { Vec::new() } else { all })
}

/// Правило о дефектах `used` заведено.
pub fn ruled(board: &Board, used: &[&Defect]) -> Result<()> {
    let mut all: Vec<Defect> = board.note(DEFECTS)?.unwrap_or_default();
    for d in &mut all {
        d.ruled |= used.contains(&&*d);
    }
    board.put(DEFECTS, &all)
}

/// Задание модели. `mark` — случайное слово в метках чужого текста: закрыть их он не сможет.
pub fn prompt(spots: &[Spot], defects: &[Defect], mark: &str) -> String {
    let spots: Vec<String> = spots.iter().enumerate().map(|(i, s)| format!("{i}. {}", words::spot(s))).collect();
    let mut out =
        format!("{}\n\n<places-{mark}>\n{}\n</places-{mark}>", include_str!("tidy.md").trim(), spots.join("\n"));
    if !defects.is_empty() {
        let list: Vec<String> =
            defects.iter().enumerate().map(|(i, d)| format!("{i}. review of {}: {}", d.name, d.text)).collect();
        out += &format!("\n\n<defects-{mark}>\n{}\n</defects-{mark}>", list.join("\n"));
    }
    out
}

/// Задачи из ответа модели. Пути, отметки и проверку «поведение прежнее» ставит программа.
pub fn choose(answer: Value, spots: &[Spot], defects: &[Defect]) -> Result<Vec<Chore>> {
    #[derive(Deserialize)]
    struct Task {
        title: String,
        spots: Vec<usize>,
        what: String,
        check: String,
    }
    #[derive(Deserialize)]
    struct Rule {
        title: String,
        defects: Vec<usize>,
        message: String,
    }
    #[derive(Deserialize)]
    struct Answer {
        tasks: Vec<Task>,
        rules: Vec<Rule>,
    }
    let answer: Answer = serde_json::from_value(answer).context("уборка: непонятный ответ")?;
    let mut out = Vec::new();
    let mut used = BTreeSet::new();
    for r in answer.rules {
        let own: Vec<usize> = r.defects.into_iter().filter(|i| *i < defects.len() && used.insert(*i)).collect();
        let names: BTreeSet<&str> = own.iter().map(|i| defects[*i].name.as_str()).collect();
        if names.len() >= 2 {
            let seen: Vec<&Defect> = own.iter().map(|i| &defects[*i]).collect();
            let (title, text) = words::lint_task(&r.title, &r.message, &seen);
            out.push(Chore { title, text, defects: own });
        }
    }
    let mut used = BTreeSet::new();
    for t in answer.tasks {
        let own: Vec<&Spot> = t.spots.iter().filter(|i| used.insert(**i)).filter_map(|i| spots.get(*i)).collect();
        if own.is_empty() {
            continue;
        }
        let mut text = words::tidy_task(&t.what, &t.check, &own);
        for s in &own {
            text += &format!("\n{MARK}{}", s.key());
        }
        out.push(Chore { title: words::title(&t.title), text, defects: Vec::new() });
    }
    out.truncate(TASKS);
    Ok(out)
}

/// Включает уборку после каждых `n` спецификаций; ноль выключает.
pub fn every(board: &Board, n: u32) -> Result<()> {
    counted(board, EVERY, n)
}

/// Через сколько спецификаций уборка; ноль — выключена.
pub fn scheduled(board: &Board) -> Result<u32> {
    step_of(board, EVERY)
}

pub(crate) fn step_of(board: &Board, key: &str) -> Result<u32> {
    Ok(board.note::<(u32, u32)>(key)?.unwrap_or_default().0)
}

/// Ещё одна спецификация влита. Пора ли убирать? По умолчанию — никогда.
pub fn due(board: &Board) -> Result<bool> {
    count(board, EVERY)
}

/// Заводит в записи `key` счётчик спецификаций с шагом `n`.
pub(crate) fn counted(board: &Board, key: &str, n: u32) -> Result<()> {
    board.put(key, &(n, 0u32))
}

/// Считает ещё одну спецификацию; истина — на каждой `n`-й.
pub(crate) fn count(board: &Board, key: &str) -> Result<bool> {
    let (n, done) = board.note::<(u32, u32)>(key)?.unwrap_or_default();
    if n == 0 {
        return Ok(false);
    }
    let now = done + 1 >= n;
    board.put(key, &(n, if now { 0 } else { done + 1 }))?;
    Ok(now)
}
