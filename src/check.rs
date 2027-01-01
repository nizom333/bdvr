//! Готовы ли задачи к очереди. Только читает: всё, что нужно, есть в списке задач.

use std::collections::{BTreeSet, HashMap, HashSet};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::bug;
use crate::forest::{self, Forest, Target, has_where};
use crate::merge::{self, Reason};
use crate::model::{HUMAN_LABEL, Issue};
use crate::rate::{self, Level};
use crate::stale::Sign;

/// Что не так. Порядок вариантов — порядок в отчёте: сначала ошибки.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    NoCriteria,
    /// Задачи ждут друг друга по кругу: ни одну не начать.
    Cycle,
    NoComplexity,
    TooManyCriteria,
    NoWhere,
    /// «Where to look» называет файл, которого в проекте нет.
    NoFile,
    /// Задача меняет одно имя в стольких файлах, что в одну сессию это не уложить.
    HugeRename,
    NoEpic,
    /// Пару `bdvr merge` дешевле сделать одной задачей.
    TooFine,
    /// Три бага и больше в одном файле: чинить стоит причину.
    Repeated,
}

impl Kind {
    /// Остальное очередь сделает, но дороже или хуже.
    pub fn error(self) -> bool {
        matches!(self, Self::NoCriteria | Self::Cycle)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub kind: Kind,
    /// Задачи с этой нехваткой. У круга — он сам: каждая ждёт следующую, последняя — первую.
    /// У пары — главная и та, что в неё вливается.
    pub ids: Vec<String>,
    /// Почему пару стоит объединить; есть только у [`Kind::TooFine`].
    pub reason: Option<Reason>,
    /// Файл, которого нет в проекте ([`Kind::NoFile`]) или в котором повторяются баги ([`Kind::Repeated`]).
    pub path: Option<String>,
    /// Имя и в скольких файлах оно есть; только у [`Kind::HugeRename`].
    pub rename: Option<(String, usize)>,
}

/// Больше файлов с переделываемым именем — задачу стоит разложить на три шага (bdvr-4wx.3).
const SPREAD: usize = 20;

/// Чего не хватает незакрытым задачам цели, отложенным тоже; `None` — такой цели нет.
/// `taken` — задачи, взятые очередью: объединять их поздно. `tracked` — файлы проекта из git; пусто —
/// сверить пути не с чем. `spread` — в скольких из этих файлов есть имя целым словом. `now` — от него считаются 30 дней закрытых багов.
pub fn check(
    forest: &Forest,
    target: &Target,
    taken: &HashSet<String>,
    tracked: &[String],
    spread: &dyn Fn(&str) -> usize,
    now: Timestamp,
) -> Option<Vec<Problem>> {
    let tasks = forest.unfinished(target)?;
    let lacking = |kind: Kind, lacks: &dyn Fn(&Issue) -> bool| {
        let ids: Vec<String> = tasks.iter().filter(|x| lacks(x)).map(|x| x.id.clone()).collect();
        (!ids.is_empty()).then_some(Problem { kind, ids, reason: None, path: None, rename: None })
    };
    let human = |x: &Issue| x.labels.iter().any(|l| l == HUMAN_LABEL);

    let mut out: Vec<Problem> = Vec::new();
    out.extend(lacking(Kind::NoCriteria, &|x| !human(x) && rate::unspecified(x)));
    let touches = |circle: &Vec<String>| circle.iter().any(|c| tasks.iter().any(|x| forest.within(&x.id, c)));
    out.extend(cycles(forest).into_iter().filter(touches).map(|ids| Problem {
        kind: Kind::Cycle,
        ids,
        reason: None,
        path: None,
        rename: None,
    }));
    out.extend(lacking(Kind::NoComplexity, &|x| !human(x) && Level::of(x).is_none()));
    out.extend(lacking(Kind::TooManyCriteria, &|x| rate::oversized(x).is_some()));
    out.extend(lacking(Kind::NoWhere, &|x| !has_where(&x.description)));
    for task in &tasks {
        let missing = missing(&task.description, tracked).into_iter();
        out.extend(missing.map(|path| Problem {
            kind: Kind::NoFile,
            ids: vec![task.id.clone()],
            reason: None,
            path: Some(path),
            rename: None,
        }));
    }
    for task in &tasks {
        let wide = renamed(task).into_iter().map(|name| (spread(&name), name)).filter(|(files, _)| *files > SPREAD);
        // Имён в задаче бывает два, старое и новое: называется самое распространённое.
        out.extend(wide.max().map(|(files, name)| Problem {
            kind: Kind::HugeRename,
            ids: vec![task.id.clone()],
            reason: None,
            path: None,
            rename: Some((name, files)),
        }));
    }
    out.extend(lacking(Kind::NoEpic, &|x| !forest.in_epic(&x.id)));
    // Обе из цели: слияние с посторонней принесло бы в очередь чужую работу.
    let inside = |id: &str| tasks.iter().any(|x| x.id == id);
    // Два бага в одном файле — не разрезанная спека: их предлагает только `bdvr merge`.
    let pairs = merge::suggest(forest, taken)
        .into_iter()
        .filter(|p| !matches!(p.reason, Reason::SharedFile(_)) && inside(&p.keep) && inside(&p.other));
    out.extend(pairs.map(|p| Problem {
        kind: Kind::TooFine,
        ids: vec![p.keep, p.other],
        reason: Some(p.reason),
        path: None,
        rename: None,
    }));
    // Весь проект слышит и о файле, где все баги уже закрыты; эпик и группа — только о своих открытых.
    let ours = |ids: &Vec<String>| *target == Target::Project || ids.iter().any(|id| inside(id));
    out.extend(
        bug::repeated(forest.issues(), now).into_iter().filter(|(_, ids)| ours(ids)).map(|(path, ids)| Problem {
            kind: Kind::Repeated,
            ids,
            reason: None,
            path: Some(path),
            rename: None,
        }),
    );
    Some(out)
}

/// Что помешает очереди и чинится одним действием.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "fix", rename_all = "kebab-case")]
pub enum Fix {
    /// Без критериев очередь задачу не возьмёт.
    Criteria {
        id: String,
    },
    Merge {
        keep: String,
        other: String,
        path: String,
    },
    /// `to` — где файл теперь; нет — из истории git это не узнать.
    Path {
        id: String,
        from: String,
        to: Option<String>,
    },
    /// Нужна ли задача ещё ([`crate::stale`]). Само это не исправляется: решает человек.
    Stale {
        id: String,
        signs: Vec<Sign>,
        /// Отмена «Закрыть как дубль» откладывает её снова.
        deferred: bool,
    },
}

/// Всё это без модели. `moved` — переименования из git; взятое очередью не предлагается: его
/// описание сессия уже прочитала.
pub fn fixes(
    forest: &Forest,
    taken: &HashSet<String>,
    tracked: &[String],
    moved: &HashMap<String, String>,
    now: Timestamp,
) -> Vec<Fix> {
    let problems = check(forest, &Target::Project, taken, tracked, &|_| 0, now).unwrap_or_default();
    let free = |id: &&String| !taken.contains(*id);
    let mut out: Vec<Fix> = Vec::new();
    let bare = problems.iter().filter(|p| p.kind == Kind::NoCriteria).flat_map(|p| &p.ids);
    out.extend(bare.filter(free).map(|id| Fix::Criteria { id: id.clone() }));
    out.extend(merge::sharing(forest, taken).into_iter().map(|(keep, other, path)| Fix::Merge { keep, other, path }));
    for p in problems.iter().filter(|p| p.kind == Kind::NoFile) {
        let (Some(id), Some(from)) = (p.ids.first().filter(free), &p.path) else { continue };
        let to = moved.get(from).cloned();
        out.push(Fix::Path { id: id.clone(), from: from.clone(), to });
    }
    out
}

/// Имена в обратных кавычках из строк названия и описания, где сказано о переименовании или замене.
fn renamed(task: &Issue) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for line in std::iter::once(task.title.as_str()).chain(task.description.lines()) {
        // Чётные части — текст между кавычками: `replace_all` о переделке не говорит.
        let said: String = line.split('`').step_by(2).collect::<Vec<_>>().join(" ").to_lowercase();
        let about = ["переимен", "замен", "renam", "replac"].iter().any(|w| said.contains(w))
            || (said.contains("смен") && said.contains("тип"));
        if !about {
            continue;
        }
        let quoted = line.split('`').skip(1).step_by(2).map(|q| q.trim_end_matches("()"));
        let name = |q: &&str| {
            q.len() >= 3
                && q.chars().any(char::is_alphabetic)
                && q.chars().all(|c| c.is_alphanumeric() || "_-:".contains(c))
        };
        out.extend(quoted.filter(name).map(str::to_owned));
    }
    out
}

/// Пути из «Where to look», которых нет среди файлов проекта.
pub(crate) fn missing(description: &str, tracked: &[String]) -> BTreeSet<String> {
    if tracked.is_empty() {
        return BTreeSet::new();
    }
    let places = forest::places(description);
    let new: HashSet<&str> = places.iter().filter(|p| p.new).map(|p| p.path.as_str()).collect();
    let absent = |path: &str| {
        if new.contains(path) || tracked.iter().any(|f| f == path) {
            return false;
        }
        if path.contains('/') {
            return true;
        }
        // Без папки: файл могли назвать одним именем, а `Queue.step` — вовсе не файл. Настоящим
        // пропавшим считается только имя с расширением, какие в проекте есть.
        let extension = path.rsplit('.').next().unwrap_or_default();
        !tracked.iter().any(|f| f.rsplit('/').next() == Some(path))
            && tracked.iter().any(|f| f.rsplit_once('.').is_some_and(|(_, e)| e == extension))
    };
    places.iter().map(|p| p.path.as_str()).filter(|p| absent(p)).map(str::to_owned).collect()
}

/// Круги блокировок среди незакрытого. Круги с общими задачами могут назваться не все сразу:
/// после правки проверку повторяют.
fn cycles(forest: &Forest) -> Vec<Vec<String>> {
    fn visit<'a>(
        forest: &'a Forest,
        id: &'a str,
        done: &mut HashMap<&'a str, bool>,
        path: &mut Vec<&'a str>,
        out: &mut Vec<Vec<String>>,
    ) {
        done.insert(id, false);
        path.push(id);
        let blockers = forest.get(id).into_iter().flat_map(Issue::blockers);
        for b in blockers.filter(|b| forest.get(b).is_some_and(|x| !x.closed())) {
            match done.get(b) {
                Some(false) => {
                    let from = path.iter().position(|&x| x == b).unwrap_or_default();
                    out.push(path[from..].iter().map(|&x| x.to_owned()).collect());
                }
                Some(true) => {}
                None => visit(forest, b, done, path, out),
            }
        }
        path.pop();
        done.insert(id, true);
    }
    let (mut done, mut path, mut out) = (HashMap::new(), Vec::new(), Vec::new());
    for id in forest.open_ids() {
        if !done.contains_key(id) {
            visit(forest, id, &mut done, &mut path, &mut out);
        }
    }
    out
}
