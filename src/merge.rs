//! Похожие мелкие задачи — в одну: каждая платит за свой старт, проверки и слияние. Выбор пар и
//! план — без модели и без диска; `apply` пишет план в bd. Правила отбора — из `bdv merge`.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

use anyhow::{Context as _, Result, bail, ensure};

use crate::board::Board;
use crate::forest::{self, Forest, GROUP_PREFIX};
use crate::model::{HUMAN_LABEL, Issue, MERGING_PREFIX, SPLIT_KEPT_PREFIX, Status, URGENT_LABEL};
use crate::rate::{self, Level};
use crate::tasks::Door;
use crate::{accept, words};

/// Почему задачи стоит объединить.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    /// Вторая ждёт только первую.
    Chain,
    /// Оба — баги, и в «Where to look» назван этот файл.
    SharedFile(String),
    /// Общие слова заголовков.
    Similar(Vec<String>),
}

/// Пара: `other` влить в `keep`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pair {
    pub keep: String,
    pub other: String,
    pub reason: Reason,
}

/// Что поменять в bd. Связь — `(задача, блокер)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub keep: String,
    /// Отложить главную до конца записи, чтобы идущая очередь не взяла её на полпути.
    pub hold: bool,
    /// Метки `merging:` главной на это время; пусто — её статус не меняется.
    pub marks: Vec<String>,
    /// Все влитые: их проверки переходят к главной.
    pub sources: Vec<String>,
    /// Кого ещё закрыть: прошлый, оборванный запуск часть уже закрыл.
    pub close: Vec<String>,
    pub description: String,
    /// Что дописано к описанию главной.
    pub added: String,
    pub priority: Option<i64>,
    pub add_labels: Vec<String>,
    pub remove_labels: Vec<String>,
    pub add_blocks: Vec<(String, String)>,
    pub remove_blocks: Vec<(String, String)>,
}

/// Кого вообще можно объединять: открытые посильные задачи, не взятые очередью.
fn pool<'a>(forest: &'a Forest, taken: &HashSet<String>) -> Vec<&'a Issue> {
    forest
        .issues()
        .filter(|x| x.status == Status::Open && x.issue_type != "epic" && x.issue_type != "event" && !x.is_template)
        .filter(|x| Level::of(x) != Some(Level::Hard) && !taken.contains(&x.id))
        .collect()
}

fn human(x: &Issue) -> bool {
    x.labels.iter().any(|l| l == HUMAN_LABEL)
}

fn fits(forest: &Forest, a: &Issue, b: &Issue, taken: &HashSet<String>) -> bool {
    a.parent == b.parent
        && human(a) == human(b)
        && rate::criteria(a) + rate::criteria(b) <= rate::CRITERIA
        && plan(forest, &a.id, std::slice::from_ref(&b.id), taken).is_ok()
}

/// Пары задач, что меняют один файл: главная, вливаемая, файл. Задача входит только в одну пару —
/// так все пары можно объединить подряд.
pub fn sharing(forest: &Forest, taken: &HashSet<String>) -> Vec<(String, String, String)> {
    let mut pool = pool(forest, taken);
    pool.retain(|x| !human(x));
    pool.sort_by(|a, b| order(a).cmp(&order(b)));
    let mut used = HashSet::new();
    let mut out = Vec::new();
    for (i, &a) in pool.iter().enumerate() {
        let ours = forest::changing(&a.description);
        for &b in &pool[i + 1..] {
            if used.contains(a.id.as_str()) || used.contains(b.id.as_str()) {
                continue;
            }
            let theirs = forest::changing(&b.description);
            if let Some(path) = ours.intersection(&theirs).next()
                && fits(forest, a, b, taken)
            {
                used.extend([a.id.as_str(), b.id.as_str()]);
                out.push((a.id.clone(), b.id.clone(), path.clone()));
            }
        }
    }
    out
}

/// Пары задач одного эпика: сначала цепочки, за ними баги с общим файлом. `taken` — задачи, взятые очередью.
pub fn suggest(forest: &Forest, taken: &HashSet<String>) -> Vec<Pair> {
    let pool = pool(forest, taken);
    let fits = |a: &Issue, b: &Issue| fits(forest, a, b, taken);
    let pair = |a: &Issue, b: &Issue, reason| Pair { keep: a.id.clone(), other: b.id.clone(), reason };

    let mut out = Vec::new();
    for b in &pool {
        let open: BTreeSet<&str> = b.blockers().filter(|id| forest.get(id).is_none_or(|x| !x.closed())).collect();
        let [only] = Vec::from_iter(open)[..] else { continue };
        if let Some(a) = pool.iter().find(|a| a.id == only)
            && fits(a, b)
        {
            out.push(pair(a, b, Reason::Chain));
        }
    }
    let bugs: HashMap<&str, BTreeSet<String>> = pool
        .iter()
        .filter(|x| x.issue_type == "bug")
        .map(|x| (x.id.as_str(), forest::named(&x.description).into_iter().collect()))
        .collect();
    let (mut shared_file, mut similar) = (Vec::new(), Vec::new());
    for (i, &x) in pool.iter().enumerate() {
        for &y in &pool[i + 1..] {
            let (a, b) = if order(y) < order(x) { (y, x) } else { (x, y) };
            let chained = |p: &Pair| (p.keep == a.id && p.other == b.id) || (p.keep == b.id && p.other == a.id);
            if out.iter().any(chained) {
                continue;
            }
            let file = bugs.get(a.id.as_str()).zip(bugs.get(b.id.as_str()));
            if let Some(file) = file.and_then(|(ours, theirs)| ours.intersection(theirs).next())
                && fits(a, b)
            {
                shared_file.push(pair(a, b, Reason::SharedFile(file.clone())));
            } else if let Some(shared) = alike(&a.title, &b.title)
                && fits(a, b)
            {
                similar.push((shared.len(), pair(a, b, Reason::Similar(shared))));
            }
        }
    }
    similar.sort_by_key(|(words, _)| Reverse(*words));
    out.extend(shared_file);
    out.extend(similar.into_iter().map(|(_, pair)| pair));
    out
}

/// Общие слова двух похожих заголовков. Меньше двух или меньше 30% всех — совпадение случайно
/// (`bdv merge`).
pub fn alike(a: &str, b: &str) -> Option<Vec<String>> {
    let (share, shared) = likeness(a, b);
    (share >= ALIKE).then_some(shared)
}

/// С какой доли общих слов заголовки похожи, в процентах.
pub const ALIKE: usize = 30;

/// Доля общих слов двух заголовков в процентах и сами слова; меньше двух общих — ноль.
pub fn likeness(a: &str, b: &str) -> (usize, Vec<String>) {
    common(&stems(a), &stems(b))
}

/// Название, разобранное для сравнения: разбирать заново в каждой паре из сотен задач долго.
pub struct Title {
    flat: String,
    stems: BTreeMap<String, String>,
}

impl Title {
    pub fn of(title: &str) -> Self {
        Self { flat: title.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase(), stems: stems(title) }
    }

    /// Насколько похожи, в процентах; то же название без учёта регистра и пробелов — 100, даже из одного слова.
    pub fn likeness(&self, other: &Self) -> usize {
        if self.flat == other.flat { 100 } else { common(&self.stems, &other.stems).0 }
    }
}

fn common(ours: &BTreeMap<String, String>, theirs: &BTreeMap<String, String>) -> (usize, Vec<String>) {
    let both = ours.iter().filter(|(stem, _)| theirs.contains_key(*stem));
    let shared: Vec<String> = both.map(|(_, word)| word.clone()).collect();
    let all = ours.len() + theirs.len() - shared.len();
    (if shared.len() < 2 { 0 } else { shared.len() * 100 / all }, shared)
}

/// Кто из пары главный: выше приоритет, затем раньше создана.
fn order(x: &Issue) -> (i64, jiff::Timestamp, &str) {
    (x.priority, x.created_at, &x.id)
}

/// Основы слов заголовка от четырёх букв и сами слова: по пяти буквам «пароля» и «пароль» — одно.
fn stems(title: &str) -> BTreeMap<String, String> {
    title
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 4)
        .map(|w| (w.chars().take(5).collect(), w.to_owned()))
        .collect()
}

/// Взятые очередью: их сессии уже прочитали описание.
pub fn taken(board: &Board) -> Result<HashSet<String>> {
    Ok(board.queue()?.map_or_else(HashSet::new, |q| {
        q.jobs.into_iter().map(|j| j.issue).chain(q.parked.into_iter().map(|p| p.issue)).collect()
    }))
}

/// План влить `others` в `keep`; отказ — ничего объединять нельзя.
pub fn plan(forest: &Forest, keep: &str, others: &[String], taken: &HashSet<String>) -> Result<Plan> {
    let get = |id: &str| forest.get(id).ok_or_else(|| anyhow::anyhow!("нет задачи {id}"));
    let main = get(keep)?;
    ensure!(!others.is_empty(), words::MERGE_NOTHING);
    let mut group = HashSet::from([keep]);
    let mut description = main.description.trim_end().to_owned();
    let (mut sources, mut close, mut added) = (Vec::new(), Vec::new(), String::new());
    let mut all = vec![main];
    let busy = |x: &Issue| x.status == Status::InProgress || taken.contains(&x.id);
    ensure!(!main.closed(), words::merge_refused(keep, "закрыта"));
    ensure!(main.issue_type != "epic", words::merge_refused(keep, "это эпик"));
    ensure!(!busy(main), words::merge_refused(keep, "уже в работе"));
    // Задачу с подзадачами очередь не берёт и после их закрытия: влитая работа пропала бы.
    ensure!(!forest.has_children(keep), words::merge_refused(keep, "у неё есть подзадачи"));
    ensure!(!dividing(main), words::split_unfinished(keep));
    for id in others.iter().map(String::as_str) {
        let x = get(id)?;
        // Раздел уже есть: прошлый запуск записал текст и оборвался позже.
        let written = description.lines().any(|l| l.starts_with(&heading(id)));
        if x.closed() && id != keep && written && group.insert(id) {
            sources.push(id.to_owned());
            continue;
        }
        ensure!(!x.closed(), words::merge_refused(id, "закрыта"));
        ensure!(x.issue_type != "epic", words::merge_refused(id, "это эпик"));
        ensure!(!busy(x), words::merge_refused(id, "уже в работе"));
        ensure!(group.insert(id), words::merge_refused(id, "названа дважды"));
        ensure!(x.merging().next().is_none(), unfinished(x));
        ensure!(!dividing(x), words::split_unfinished(id));
        // Подзадачи остались бы открытыми под закрытой задачей.
        let kids = forest.children(id).into_iter().any(|c| forest.get(c).is_some_and(|c| !c.closed()));
        ensure!(!kids, words::merge_refused(id, "у неё открытые подзадачи"));
        sources.push(id.to_owned());
        close.push(id.to_owned());
        all.push(x);
        if !written {
            added.push_str(&section(x));
        }
    }
    // Без них главная вернулась бы в очередь, а их работа так и осталась бы отложенной.
    let lost = |id: &str| !group.contains(id) && forest.get(id).is_some_and(|x| !x.closed());
    ensure!(!main.merging().any(lost), unfinished(main));
    let mut marks: Vec<String> = main.merging().map(mark).collect();
    let fresh: Vec<String> = close.iter().map(|id| mark(id)).filter(|m| !marks.contains(m)).collect();
    // Отложенную человеком или со своим статусом очередь и так не возьмёт: такой она и останется.
    let hold = !close.is_empty() && main.status == Status::Open || main.held() && !fresh.is_empty();
    if hold {
        marks.extend(fresh);
    }
    description.push_str(&added);
    let description = format!("{}\n", description.trim_start_matches('\n'));

    let priority = all.iter().map(|x| x.priority).min().filter(|&p| p < main.priority);
    let has = |label: &str| main.labels.iter().any(|l| l == label);
    let level = all.iter().filter_map(|x| Level::of(x)).max().map(Level::label);
    let mut add_labels = BTreeSet::new();
    let mut remove_labels = Vec::new();
    if let Some(level) = &level {
        let stale = |l: &&String| Level::ALL.iter().any(|x| x.label() == **l) && *l != level;
        remove_labels.extend(main.labels.iter().filter(stale).cloned());
        add_labels.insert(level.clone());
    }
    for label in all.iter().flat_map(|x| &x.labels) {
        if label.starts_with(GROUP_PREFIX)
            || label == HUMAN_LABEL
            || label == URGENT_LABEL
            || label == rate::RISK
            || label == rate::STOP
            || label == rate::STEPS
            || label == rate::AUTO
            || label == rate::MINE
        {
            add_labels.insert(label.clone());
        }
    }
    let add_labels = add_labels.into_iter().filter(|l| !has(l)).collect();

    // Блокеры влитых — главной; кто ждал влитую — ждёт главную. Что у главной уже есть, не ставится.
    let open = |id: &str| forest.get(id).is_none_or(|x| !x.closed());
    let edges = || {
        let tasks = forest.issues().filter(|x| !x.closed());
        tasks.flat_map(|x| x.blockers().map(|on| (x.id.as_str(), on)))
    };
    let mut seen: HashSet<(&str, &str)> =
        edges().filter(|&(t, on)| (t == keep && !group.contains(on)) || (on == keep && !group.contains(t))).collect();
    let (mut add_blocks, mut remove_blocks) = (Vec::new(), Vec::new());
    for (task, on) in edges() {
        let (inside, blocked_by_group) = (group.contains(task), group.contains(on));
        let moved = match (inside, blocked_by_group) {
            (true, true) => None,
            (true, false) if task != keep => open(on).then_some((keep, on)),
            (false, true) if on != keep => Some((task, keep)),
            _ => continue,
        };
        remove_blocks.push((task.to_owned(), on.to_owned()));
        if let Some(edge) = moved
            && seen.insert(edge)
        {
            add_blocks.push((edge.0.to_owned(), edge.1.to_owned()));
        }
    }
    let name = |id| if group.contains(id) { keep } else { id };
    let mut waits: HashMap<&str, Vec<&str>> = HashMap::new();
    for (task, on) in edges().filter(|&(_, on)| open(on)) {
        if name(task) != name(on) {
            waits.entry(name(task)).or_default().push(name(on));
        }
    }
    let mut todo = vec![keep];
    let mut visited = HashSet::new();
    while let Some(id) = todo.pop() {
        for &next in waits.get(id).into_iter().flatten() {
            if next == keep {
                bail!(words::MERGE_LOOP);
            }
            if visited.insert(next) {
                todo.push(next);
            }
        }
    }
    Ok(Plan {
        keep: keep.to_owned(),
        hold,
        marks,
        sources,
        close,
        description,
        added,
        priority,
        add_labels,
        remove_labels,
        add_blocks,
        remove_blocks,
    })
}

/// Начатое `bdvr split` не доделано: его части посчитаны по тексту, который слияние поменяет.
fn dividing(x: &Issue) -> bool {
    x.splitting() || x.labels.iter().any(|l| l.starts_with(SPLIT_KEPT_PREFIX))
}

fn mark(id: &str) -> String {
    format!("{MERGING_PREFIX}{id}")
}

fn unfinished(x: &Issue) -> String {
    let others: Vec<String> = x.merging().map(str::to_owned).collect();
    format!("{}: {}", x.id, words::merge_unfinished(&x.id, &others))
}

/// Начало заголовка раздела влитой задачи; по нему видно, что текст уже перенесён.
fn heading(id: &str) -> String {
    format!("## {}", words::merged_from(id))
}

/// Влитая задача разделом описания: её заголовки — на уровень ниже.
fn section(x: &Issue) -> String {
    let demoted = |text: &str| {
        let lines = text.trim().lines().map(|l| if l.starts_with('#') { format!("#{l}") } else { l.to_owned() });
        lines.collect::<Vec<_>>().join("\n")
    };
    let title: String = x.title.chars().filter(|c| !c.is_control()).collect();
    let mut out = format!("\n\n{} {title}", heading(&x.id));
    for (head, text) in [("", &x.description), ("Acceptance criteria", &x.acceptance_criteria), ("Notes", &x.notes)] {
        if text.trim().is_empty() {
            continue;
        }
        if !head.is_empty() {
            out.push_str(&format!("\n\n### {head}"));
        }
        out.push_str(&format!("\n\n{}", demoted(text)));
    }
    out
}

/// Пишет план. Сначала откладываются влитые и главная: очередь читает задачи и во время этих шагов.
/// Влитые — первыми: взятую очередью влитую уже не объединить, и помеченная главная ждала бы вечно.
/// Главная без чужих блокеров началась бы раньше времени, а у влитой связь снимается до закрытия:
/// `bd duplicate` отказывает, пока она ждёт главную. Потом текст и проверки — к главной, связи,
/// закрытие, и последней возвращается главная: сбой на любом шаге ничего не теряет, а повтор
/// команды узнаёт её по меткам и доделывает остальное.
pub fn apply(tasks: &Door, checks: &Path, tree: &Path, plan: &Plan) -> Result<()> {
    // Изменённую проверку переносить нельзя: с новым отпечатком она сошла бы за записанную.
    for id in &plan.sources {
        for c in accept::list(checks, tree, id)? {
            ensure!(!c.changed(), "{id}: проверка {} изменена после записи", c.name);
        }
    }
    let begin = || {
        for id in &plan.close {
            tasks.defer(id)?;
        }
        if plan.hold {
            tasks.hide(&plan.keep, &plan.marks)?;
        }
        anyhow::Ok(())
    };
    begin().with_context(|| words::merge_not_begun(&plan.close))?;
    write(tasks, checks, tree, plan).context(words::MERGE_HALF)
}

fn write(tasks: &Door, checks: &Path, tree: &Path, plan: &Plan) -> Result<()> {
    tasks.rewrite(&plan.keep, &plan.description, plan.priority, &plan.add_labels, &plan.remove_labels)?;
    for id in &plan.sources {
        accept::transfer(checks, tree, id, &plan.keep)?;
    }
    for (task, on) in &plan.add_blocks {
        tasks.block(task, on)?;
    }
    for (task, on) in &plan.remove_blocks {
        tasks.unblock(task, on)?;
    }
    for id in &plan.close {
        tasks.duplicate(id, &plan.keep)?;
    }
    for id in &plan.sources {
        accept::remove(checks, tree, id, None)?;
    }
    if !plan.marks.is_empty() {
        tasks.unhide(&plan.keep, &plan.marks)?;
    }
    Ok(())
}
