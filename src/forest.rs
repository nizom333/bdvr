//! Лес задач: кто в ком лежит, кто кого ждёт и что брать следующим.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::model::{Issue, Status};

const GROUP_PREFIX: &str = "group:";

/// Что ведёт очередь.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    Epic(String),
    Group(String),
    Project,
}

#[derive(Debug, Default)]
pub struct Forest {
    issues: Vec<Issue>,
    index: HashMap<String, usize>,
    parent: HashMap<usize, usize>,
    children: HashMap<usize, Vec<usize>>,
}

/// Задача набора; наборы идут по порядку выполнения.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub closed: bool,
    /// Открыта и ничего не ждёт: можно брать.
    pub ready: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Set(pub Vec<Row>);

impl Set {
    pub fn without(&self, drop: impl Fn(&str) -> bool) -> Self {
        Self(self.0.iter().filter(|r| !drop(&r.id)).cloned().collect())
    }

    pub fn next(&self) -> Option<&str> {
        self.0.iter().find(|r| r.ready).map(|r| r.id.as_str())
    }

    /// Задачи есть, и все закрыты.
    pub fn all_closed(&self) -> bool {
        !self.0.is_empty() && self.0.iter().all(|r| r.closed)
    }

    pub fn closed(&self) -> usize {
        self.0.iter().filter(|r| r.closed).count()
    }
}

impl Forest {
    pub fn new(issues: Vec<Issue>) -> Self {
        let index: HashMap<_, _> = issues.iter().enumerate().map(|(i, x)| (x.id.clone(), i)).collect();
        let mut parent: HashMap<usize, usize> = issues
            .iter()
            .enumerate()
            .filter_map(|(i, x)| index.get(&x.parent).map(|&p| (i, p)))
            .filter(|(i, p)| i != p)
            .collect();
        break_cycles(&mut parent, &issues);
        let mut children: HashMap<usize, Vec<usize>> = HashMap::new();
        for (&child, &p) in &parent {
            children.entry(p).or_default().push(child);
        }
        for kids in children.values_mut() {
            kids.sort_by(|&a, &b| issues[a].id.cmp(&issues[b].id));
        }
        Self { issues, index, parent, children }
    }

    pub fn issues(&self) -> impl Iterator<Item = &Issue> {
        self.issues.iter()
    }

    pub fn get(&self, id: &str) -> Option<&Issue> {
        self.index.get(id).map(|&i| &self.issues[i])
    }

    /// Полный ID по короткому: «12» — это «shop-12», если такая задача одна.
    pub fn resolve(&self, id: &str) -> Option<&str> {
        if let Some(x) = self.get(id) {
            return Some(&x.id);
        }
        let tail = format!("-{id}");
        let mut found = self.issues.iter().filter(|x| x.id.ends_with(&tail));
        match (found.next(), found.next()) {
            (Some(x), None) => Some(&x.id),
            _ => None,
        }
    }

    /// Набор задач цели; `None` — такой цели нет.
    pub fn set(&self, target: &Target) -> Option<Set> {
        let list: Vec<usize> = match target {
            Target::Project => (0..self.issues.len()).filter(|&i| self.is_work(i)).collect(),
            Target::Epic(id) => {
                let mut out = Vec::new();
                self.collect_work(*self.index.get(id)?, &mut out);
                out
            }
            Target::Group(name) => {
                let label = format!("{GROUP_PREFIX}{name}");
                let all: Vec<usize> =
                    (0..self.issues.len()).filter(|&i| self.issues[i].labels.contains(&label)).collect();
                if all.is_empty() {
                    return None;
                }
                all
            }
        };
        Some(self.in_order(list.into_iter().filter(|&i| !self.deferred(i)).collect()))
    }

    /// Незакрытое внутри `top`, отложенное тоже.
    pub fn open_in(&self, top: &str) -> Vec<&str> {
        let open = self.issues.iter().filter(|x| !x.closed() && x.issue_type != "event" && x.id != top);
        open.map(|x| x.id.as_str()).filter(|id| self.within(id, top)).collect()
    }

    /// `id` — это `top` или лежит внутри него.
    pub fn within(&self, id: &str, top: &str) -> bool {
        let (Some(&i), Some(&top)) = (self.index.get(id), self.index.get(top)) else {
            return false;
        };
        i == top || self.ancestors(i).any(|p| p == top)
    }

    fn ancestors(&self, i: usize) -> impl Iterator<Item = usize> {
        std::iter::successors(self.parent.get(&i).copied(), |p| self.parent.get(p).copied())
    }

    fn kids(&self, i: usize) -> impl Iterator<Item = usize> {
        self.children.get(&i).into_iter().flatten().copied().filter(|&c| self.issues[c].issue_type != "event")
    }

    /// Задачу делают саму: не эпик, не шаблон, не служебная запись и без подзадач.
    fn is_work(&self, i: usize) -> bool {
        let x = &self.issues[i];
        x.issue_type != "epic" && x.issue_type != "event" && !x.is_template && !self.children.contains_key(&i)
    }

    /// Задачи внутри эпика; вместо вложенного эпика — его задачи.
    fn collect_work(&self, epic: usize, out: &mut Vec<usize>) {
        for c in self.kids(epic) {
            if self.issues[c].issue_type == "epic" && self.kids(c).next().is_some() {
                self.collect_work(c, out);
            } else {
                out.push(c);
            }
        }
    }

    /// Задача отложена сама или лежит под отложенной.
    fn deferred(&self, i: usize) -> bool {
        !self.issues[i].closed()
            && std::iter::once(i).chain(self.ancestors(i)).any(|p| self.issues[p].status == Status::Deferred)
    }

    /// Есть открытый блокер. Блокер, которого нет в выборке, считается открытым.
    fn blocked(&self, i: usize) -> bool {
        !self.issues[i].closed() && self.issues[i].blockers().any(|b| self.get(b).is_none_or(|b| !b.closed()))
    }

    /// Задача ждёт: блокера или того, чего ждёт её предок.
    fn waits(&self, i: usize) -> bool {
        self.blocked(i) || self.ancestors(i).take_while(|&p| !self.issues[p].closed()).any(|p| self.blocked(p))
    }

    fn ready(&self, i: usize) -> bool {
        self.issues[i].status == Status::Open && !self.waits(i) && !self.deferred(i)
    }

    /// Порядок выполнения: задача идёт сразу за тем своим блокером, что закончится
    /// последним; среди равных — по приоритету, дате создания и ID.
    fn in_order(&self, list: Vec<usize>) -> Set {
        let members: HashSet<usize> = list.iter().copied().collect();
        let mut depth = HashMap::new();
        for &i in &list {
            self.depth(i, &members, &mut depth, &mut HashSet::new());
        }
        let mut after: HashMap<Option<usize>, Vec<usize>> = HashMap::new();
        for &i in &list {
            let last = self
                .blockers_in(i, &members)
                .filter(|b| depth[b] < depth[&i]) // иначе — круг зависимостей
                .max_by_key(|&b| {
                    let x = &self.issues[b];
                    (!x.closed(), depth[&b], x.status != Status::InProgress, &x.id)
                });
            after.entry(last).or_default().push(i);
        }
        for same in after.values_mut() {
            same.sort_by_key(|&i| {
                let x = &self.issues[i];
                (x.priority, x.created_at, &x.id)
            });
        }
        let mut rows = Vec::with_capacity(list.len());
        let mut stack = after.get(&None).cloned().unwrap_or_default();
        stack.sort_by_key(|&i| Reverse((self.issues[i].priority, self.issues[i].created_at, &self.issues[i].id)));
        while let Some(i) = stack.pop() {
            let x = &self.issues[i];
            rows.push(Row { id: x.id.clone(), closed: x.closed(), ready: self.ready(i) });
            stack.extend(after.get(&Some(i)).into_iter().flatten().rev());
        }
        Set(rows)
    }

    fn blockers_in(&self, i: usize, members: &HashSet<usize>) -> impl Iterator<Item = usize> {
        self.issues[i].blockers().filter_map(|b| self.index.get(b).copied()).filter(move |b| members.contains(b))
    }

    /// Длина самой длинной цепочки блокеров; круг её обрывает.
    fn depth(
        &self,
        i: usize,
        members: &HashSet<usize>,
        known: &mut HashMap<usize, usize>,
        path: &mut HashSet<usize>,
    ) -> usize {
        if let Some(&d) = known.get(&i) {
            return d;
        }
        if !path.insert(i) {
            return 0;
        }
        let blockers: Vec<usize> = self.blockers_in(i, members).collect();
        let d = blockers.into_iter().map(|b| self.depth(b, members, known, path) + 1).max().unwrap_or(0);
        path.remove(&i);
        known.insert(i, d);
        d
    }
}

/// Разрывает круги родителей: задача круга с наименьшим ID становится корнем.
fn break_cycles(parent: &mut HashMap<usize, usize>, issues: &[Issue]) {
    for start in 0..issues.len() {
        let mut path = vec![start];
        while let Some(&p) = path.last().and_then(|i| parent.get(i)) {
            if let Some(from) = path.iter().position(|&x| x == p) {
                if let Some(root) = path[from..].iter().min_by_key(|&&i| &issues[i].id) {
                    parent.remove(root);
                }
                break;
            }
            path.push(p);
        }
    }
}
