//! Готовы ли задачи к очереди. Только читает: всё, что нужно, есть в списке задач.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use crate::forest::{Forest, Target, has_where};
use crate::merge::{self, Reason};
use crate::model::{HUMAN_LABEL, Issue};
use crate::rate::{self, Level};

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
    NoEpic,
    /// Пару `bdvr merge` дешевле сделать одной задачей.
    TooFine,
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
}

/// Чего не хватает незакрытым задачам цели, отложенным тоже; `None` — такой цели нет.
/// `taken` — задачи, взятые очередью: объединять их поздно.
pub fn check(forest: &Forest, target: &Target, taken: &HashSet<String>) -> Option<Vec<Problem>> {
    let tasks = forest.unfinished(target)?;
    let lacking = |kind: Kind, lacks: &dyn Fn(&Issue) -> bool| {
        let ids: Vec<String> = tasks.iter().filter(|x| lacks(x)).map(|x| x.id.clone()).collect();
        (!ids.is_empty()).then_some(Problem { kind, ids, reason: None })
    };
    let human = |x: &Issue| x.labels.iter().any(|l| l == HUMAN_LABEL);

    let mut out: Vec<Problem> = Vec::new();
    out.extend(lacking(Kind::NoCriteria, &|x| !human(x) && rate::unspecified(x)));
    let touches = |circle: &Vec<String>| circle.iter().any(|c| tasks.iter().any(|x| forest.within(&x.id, c)));
    out.extend(cycles(forest).into_iter().filter(touches).map(|ids| Problem { kind: Kind::Cycle, ids, reason: None }));
    out.extend(lacking(Kind::NoComplexity, &|x| !human(x) && Level::of(x).is_none()));
    out.extend(lacking(Kind::TooManyCriteria, &|x| rate::oversized(x).is_some()));
    out.extend(lacking(Kind::NoWhere, &|x| !has_where(&x.description)));
    out.extend(lacking(Kind::NoEpic, &|x| !forest.in_epic(&x.id)));
    // Обе из цели: слияние с посторонней принесло бы в очередь чужую работу.
    let inside = |id: &str| tasks.iter().any(|x| x.id == id);
    let pairs = merge::suggest(forest, taken).into_iter().filter(|p| inside(&p.keep) && inside(&p.other));
    out.extend(pairs.map(|p| Problem { kind: Kind::TooFine, ids: vec![p.keep, p.other], reason: Some(p.reason) }));
    Some(out)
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
