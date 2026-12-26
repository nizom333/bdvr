//! Лес задач: кто в ком лежит, кто кого ждёт и что брать следующим.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::model::{Issue, Status, URGENT_LABEL};

pub const GROUP_PREFIX: &str = "group:";

/// Что ведёт очередь.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    Epic(String),
    Group(String),
    Project,
}

impl Target {
    /// Под каким именем о ней помнят: ID эпика или имя группы.
    pub fn name(&self) -> &str {
        match self {
            Self::Epic(name) | Self::Group(name) => name,
            Self::Project => "",
        }
    }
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

/// Почему очередь не возьмёт задачу сейчас.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hold {
    Closed,
    Working,
    /// Отложена сама (`None`) или вместе с тем, в чём лежит.
    Deferred(Option<String>),
    /// В неё вливают другие задачи (`bdvr merge`): `(она, влитые)`.
    Merging(String, Vec<String>),
    /// Её делит `bdvr split`.
    Splitting(String),
    /// Ждёт открытый блокер.
    Waits(String),
    /// Блокер ждёт тот, в чём она лежит: `(родитель, его блокер)`.
    ParentWaits(String, String),
    /// Её делает человек.
    Human,
    /// Эпик или задача с подзадачами: очередь берёт то, что внутри.
    Container,
    /// Свой статус проекта или «blocked» без блокера.
    Status,
    /// При нескольких задачах сразу: `(задача, файл)` — её описание называет тот же файл.
    SharedFile(String, String),
}

/// Незакрытая задача, которую очередь сама не сделает, и те задачи запуска, что её ждут.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stuck {
    pub id: String,
    pub why: Why,
    /// Не входит в запуск: мало её двинуть, надо ещё добавить.
    pub outside: bool,
    /// Эпик или задача запуска ждут её сами: перенесённая внутрь, она ждала бы саму себя.
    pub awaited: bool,
    /// Прямо или через другие задачи, в порядке выполнения.
    pub waiting: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Why {
    Held(Hold),
    /// Ничего не мешает, но её нет в запуске.
    Outside,
    /// Блокера нет в bd.
    Missing,
    /// Открытая задача с подзадачами: этот запуск её не берёт, берёт запуск названного эпика.
    /// `None` — эпика над ней нет.
    Subtasks(Option<String>),
}

impl Set {
    pub fn without(&self, drop: impl Fn(&str) -> bool) -> Self {
        Self(self.0.iter().filter(|r| !drop(&r.id)).cloned().collect())
    }

    /// Названные в `order` меняются местами между собой и встают в его порядке; остальные на месте.
    pub fn ordered(mut self, order: &[String]) -> Self {
        let slots: Vec<usize> = (0..self.0.len()).filter(|&i| order.contains(&self.0[i].id)).collect();
        let mut named: Vec<Row> = slots.iter().map(|&i| self.0[i].clone()).collect();
        named.sort_by_key(|r| order.iter().position(|id| *id == r.id));
        for (slot, row) in slots.into_iter().zip(named) {
            self.0[slot] = row;
        }
        self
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

    /// Группы по именам и их задачи; последней, с пустым именем, — задачи без группы.
    /// Задача с двумя метками есть в обеих.
    pub fn groups(&self) -> Vec<(&str, Vec<&str>)> {
        let mut named: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        let mut rest = Vec::new();
        for i in (0..self.issues.len()).filter(|&i| self.shown(i)) {
            let mut names = self.issues[i]
                .labels
                .iter()
                .filter_map(|l| l.strip_prefix(GROUP_PREFIX))
                .filter(|n| !n.is_empty())
                .peekable();
            // Эпик без метки — не задача: его задачи уже здесь.
            if names.peek().is_none() && (self.is_work(i) || self.is_empty_epic(i)) {
                rest.push(i);
            }
            for name in names {
                named.entry(name).or_default().push(i);
            }
        }
        if !rest.is_empty() {
            named.insert("", rest);
        }
        let mut out: Vec<_> = named.into_iter().map(|(name, list)| (name, self.sorted(list))).collect();
        out.sort_by_key(|(name, _)| name.is_empty());
        out
    }

    /// Всё, что может стоять в списке задач: без эпиков и служебного, по ID.
    pub fn listed(&self) -> Vec<&str> {
        let task = |&i: &usize| self.shown(i) && self.issues[i].issue_type != "epic";
        self.sorted((0..self.issues.len()).filter(task).collect())
    }

    /// ID всех задач `target`, и закрытых, и отложенных: память об убранном переходит и на них.
    pub fn ids(&self, target: &Target) -> BTreeSet<String> {
        self.all_ids(target).into_iter().map(str::to_owned).collect()
    }

    /// Что очередь возьмёт в `target`: без закрытых, отложенных и тех, что человек убрал (`dropped`).
    pub fn untaken(&self, target: &Target, dropped: &BTreeSet<String>) -> Vec<&Issue> {
        let deferred = |id: &str| matches!(self.hold(id), Some(Hold::Deferred(_)));
        let rows = self.set(target).map(|set| set.0).unwrap_or_default();
        let open = rows.iter().filter(|r| !r.closed && !dropped.contains(&r.id) && !deferred(&r.id));
        open.filter_map(|r| self.get(&r.id)).collect()
    }

    /// Эпики и группы, что ещё не у очереди `taken`: эпики по приоритету, за ними группы по именам,
    /// у каждого — сколько задач в нём взять. В этом порядке их берёт «сама».
    pub fn upcoming<'a>(&'a self, taken: Option<&Target>, dropped: &BTreeSet<String>) -> Vec<(Target, &'a str, usize)> {
        // Очередь по всему проекту берёт всё сама.
        if taken == Some(&Target::Project) {
            return Vec::new();
        }
        let mut epics: Vec<_> = self
            .roots_and_epics()
            .into_iter()
            .filter_map(|id| self.get(id))
            .filter(|is| is.issue_type == "epic" && !is.closed() && !self.in_epic(&is.id))
            .collect();
        epics.sort_by_key(|is| (is.priority, is.id.as_str()));
        let epics = epics.into_iter().map(|is| (Target::Epic(is.id.clone()), is.title.as_str()));
        let groups =
            self.groups().into_iter().filter(|g| !g.0.is_empty()).map(|g| (Target::Group(g.0.to_owned()), g.0));
        epics
            .chain(groups)
            .filter(|(target, _)| Some(target) != taken)
            .filter_map(|(target, title)| {
                let left = self.untaken(&target, dropped).len();
                (left > 0).then_some((target, title, left))
            })
            .collect()
    }

    /// Верхние задачи и все эпики, по ID: среди них и спеки.
    pub fn roots_and_epics(&self) -> Vec<&str> {
        let top = |&i: &usize| self.shown(i) && (!self.parent.contains_key(&i) || self.issues[i].issue_type == "epic");
        self.sorted((0..self.issues.len()).filter(top).collect())
    }

    /// Спека задачи: самый верхний эпик над ней или она сама.
    pub fn spec(&self, id: &str) -> Option<&str> {
        let &i = self.index.get(id)?;
        let epics = std::iter::once(i).chain(self.ancestors(i)).filter(|&p| self.issues[p].issue_type == "epic");
        epics.last().map(|p| self.issues[p].id.as_str())
    }

    /// Незакрытые эпики без задач: в `listed` их нет, а потерять их из виду нельзя.
    pub fn empty_epics(&self) -> Vec<&str> {
        let empty = |&i: &usize| self.shown(i) && self.is_empty_epic(i);
        self.sorted((0..self.issues.len()).filter(empty).collect())
    }

    fn is_empty_epic(&self, i: usize) -> bool {
        let x = &self.issues[i];
        x.issue_type == "epic" && !x.closed() && !self.children.contains_key(&i)
    }

    /// Отложенные эпики бэклога, по ID: вложенный в другой отложенный эпик — его часть.
    pub fn shelved_epics(&self) -> Vec<&str> {
        let deferred = |i: usize| {
            let x = &self.issues[i];
            x.issue_type == "epic" && x.status == Status::Deferred && !x.held()
        };
        let top = |&i: &usize| self.shown(i) && deferred(i) && !self.ancestors(i).any(deferred);
        self.sorted((0..self.issues.len()).filter(top).collect())
    }

    /// Всё, что лежит в задаче, на любой глубине.
    pub fn inside(&self, id: &str) -> Vec<&str> {
        let Some(&i) = self.index.get(id) else { return Vec::new() };
        let mut next: Vec<usize> = self.kids(i).collect();
        let mut out = Vec::new();
        while let Some(i) = next.pop() {
            out.push(self.issues[i].id.as_str());
            next.extend(self.kids(i));
        }
        out
    }

    /// Задачу делают саму: очередь берёт такую.
    pub fn is_task(&self, id: &str) -> bool {
        self.index.get(id).is_some_and(|&i| self.is_work(i))
    }

    /// Открытые блокеры задачи и того, в чём она лежит; свои — первыми.
    pub fn waits_for(&self, id: &str) -> Vec<&str> {
        let Some(&i) = self.index.get(id) else { return Vec::new() };
        let parents = self.ancestors(i).take_while(|&p| !self.issues[p].closed());
        let mut out = Vec::new();
        for b in std::iter::once(i).chain(parents).flat_map(|i| self.issues[i].blockers()) {
            if self.get(b).is_none_or(|b| !b.closed()) && !out.contains(&b) {
                out.push(b);
            }
        }
        out
    }

    pub fn issues(&self) -> impl Iterator<Item = &Issue> {
        self.issues.iter()
    }

    /// Задачи верхнего уровня, по ID с числами по порядку: 2 раньше 10.
    pub fn roots(&self) -> Vec<&str> {
        let top = (0..self.issues.len()).filter(|i| !self.parent.contains_key(i) && self.shown(*i));
        self.sorted(top.collect())
    }

    /// Что лежит прямо в задаче, в том же порядке.
    pub fn children(&self, id: &str) -> Vec<&str> {
        let Some(&i) = self.index.get(id) else { return Vec::new() };
        self.sorted(self.kids(i).filter(|&c| self.shown(c)).collect())
    }

    /// Есть подзадачи, закрытые тоже: такую задачу [`Self::is_work`] работой не считает.
    pub fn has_children(&self, id: &str) -> bool {
        self.index.get(id).is_some_and(|i| self.children.contains_key(i))
    }

    /// Задачи, которые ждут эту.
    pub fn blocks(&self, id: &str) -> Vec<&str> {
        let waiting = self.issues.iter().filter(|x| x.blockers().any(|b| b == id));
        self.sorted(waiting.filter_map(|x| self.index.get(&x.id).copied()).collect())
    }

    /// Эту запись очередь берёт сама, когда ничто не держит: не эпик, не событие, не шаблон и без
    /// подзадач.
    pub fn takes(&self, id: &str) -> bool {
        self.index.get(id).is_some_and(|&i| self.is_work(i))
    }

    /// Почему очередь не возьмёт задачу; `None` — возьмёт: открыта и ничего не ждёт.
    pub fn hold(&self, id: &str) -> Option<Hold> {
        let &i = self.index.get(id)?;
        let x = &self.issues[i];
        if x.closed() {
            return Some(Hold::Closed);
        }
        if x.held() && x.splitting() {
            return Some(Hold::Splitting(x.id.clone()));
        }
        if x.held() {
            return Some(Hold::Merging(x.id.clone(), x.merging().map(str::to_owned).collect()));
        }
        if x.status == Status::Deferred {
            return Some(Hold::Deferred(None));
        }
        if let Some(p) =
            self.ancestors(i).find(|&p| self.issues[p].status == Status::Deferred && !self.issues[p].closed())
        {
            return Some(Hold::Deferred(Some(self.issues[p].id.clone())));
        }
        if x.status == Status::InProgress {
            return Some(Hold::Working);
        }
        if let Some(b) = self.open_blocker(i) {
            return Some(Hold::Waits(b.to_owned()));
        }
        let parents = self.ancestors(i).take_while(|&p| !self.issues[p].closed());
        if let Some((p, b)) = parents.filter_map(|p| Some((p, self.open_blocker(p)?))).next() {
            return Some(Hold::ParentWaits(self.issues[p].id.clone(), b.to_owned()));
        }
        if !self.is_work(i) {
            return Some(Hold::Container);
        }
        if x.labels.iter().any(|l| l == crate::model::HUMAN_LABEL) {
            return Some(Hold::Human);
        }
        (x.status != Status::Open).then_some(Hold::Status)
    }

    /// Первая из `going`, которая меняет тот же файл, что и `id` (см. `changing`).
    /// Это подсказка из описания, а не гарантия: остальное разберёт слияние.
    pub fn clash(&self, id: &str, going: &[&str]) -> Option<Hold> {
        let mine = changing(&self.get(id)?.description);
        going.iter().filter(|other| **other != id).find_map(|other| {
            let theirs = changing(&self.get(other)?.description);
            let file = mine.intersection(&theirs).next()?;
            Some(Hold::SharedFile((*other).to_owned(), file.clone()))
        })
    }

    /// Кто из готовых задач набора ждал бы из-за общего файла, начни очередь все разом:
    /// идут начатые, за ними готовые по порядку. Для показа без очереди.
    pub fn clashes(&self, set: &Set) -> HashMap<String, Hold> {
        let started = |r: &&Row| self.get(&r.id).is_some_and(|x| x.status == Status::InProgress);
        let mut going: Vec<&str> = set.0.iter().filter(started).map(|r| r.id.as_str()).collect();
        let mut out = HashMap::new();
        let human = |id: &str| self.get(id).is_some_and(|x| x.labels.iter().any(|l| l == crate::model::HUMAN_LABEL));
        for row in set.0.iter().filter(|r| r.ready && !human(&r.id)) {
            match self.clash(&row.id, &going) {
                Some(hold) => drop(out.insert(row.id.clone(), hold)),
                None => going.push(&row.id),
            }
        }
        out
    }

    /// Кто из блокеров задач запуска не сдвинется без человека, по ID. `handed` — у задачи в
    /// работе есть сданная работа: её очередь вольёт сама.
    pub fn stuck(&self, target: &Target, handed: &dyn Fn(&str) -> bool) -> Vec<Stuck> {
        let (Some(set), Some(members)) = (self.set(target), self.members(target)) else { return Vec::new() };
        let members: HashSet<usize> = members.into_iter().collect();
        let awaited = match target {
            Target::Epic(id) => self.behind(id),
            _ => HashSet::new(),
        };
        let mut found: HashMap<&str, Stuck> = HashMap::new();
        for row in set.0.iter().filter(|r| !r.closed) {
            let mut seen = HashSet::from([row.id.as_str()]);
            let mut next = self.waits_for(&row.id);
            while let Some(b) = next.pop() {
                if !seen.insert(b) {
                    continue;
                }
                let i = self.index.get(b);
                let member = i.is_some_and(|i| members.contains(i));
                let outside = !member && i.is_some_and(|&i| self.is_work(i));
                // Эпик и задачу с подзадачами вне запуска очередь не берёт: они закроются тем, что
                // внутри. Входящие в запуск она берёт сама.
                let container = !member && i.is_some_and(|&i| !self.is_work(i));
                let why = self.why_stuck(b, outside, container, &members, handed);
                if container && why.is_none() {
                    next.extend(self.open_queued_in(b, &members));
                } else if why.is_some() || !handed(b) {
                    next.extend(self.waits_for(b));
                }
                if let Some(why) = why {
                    let awaited = awaited.contains(b);
                    let new = || Stuck { id: b.to_owned(), why, outside, awaited, waiting: Vec::new() };
                    found.entry(b).or_insert_with(new).waiting.push(row.id.clone());
                }
            }
        }
        let mut out: Vec<Stuck> = found.into_values().collect();
        out.sort_by_cached_key(|s| natural(&s.id));
        out
    }

    /// Всё, чего ждёт `id`: прямо, через другие задачи и через то, что лежит внутри ждомого.
    fn behind<'a>(&'a self, id: &'a str) -> HashSet<&'a str> {
        let mut seen = HashSet::new();
        let mut next = self.waits_for(id);
        while let Some(b) = next.pop() {
            if seen.insert(b) {
                next.extend(self.waits_for(b));
                next.extend(self.open_in(b));
            }
        }
        seen
    }

    /// Открытое внутри `top`, что очередь берёт сама или что само держит внутри себя такое:
    /// задача без подзадач, входящая в набор, и эпик или задача с подзадачами, которые не в наборе.
    /// Такой контейнер назовёт `stuck` сам, глубже; `top` тогда не «внутри всё закрыто».
    fn open_queued_in(&self, top: &str, members: &HashSet<usize>) -> Vec<&str> {
        let queued = |id: &&str| {
            let Some(&i) = self.index.get(*id) else { return false };
            let container = !self.is_work(i) && !self.issues[i].is_template;
            self.is_task(id) || members.contains(&i) || container
        };
        self.open_in(top).into_iter().filter(queued).collect()
    }

    fn why_stuck(
        &self,
        id: &str,
        outside: bool,
        container: bool,
        members: &HashSet<usize>,
        handed: &dyn Fn(&str) -> bool,
    ) -> Option<Why> {
        let Some(&i) = self.index.get(id) else { return Some(Why::Missing) };
        let x = &self.issues[i];
        if x.held() || self.deferred(i) {
            return self.hold(id).map(Why::Held);
        }
        let hold = if x.labels.iter().any(|l| l == crate::model::HUMAN_LABEL) {
            Some(Hold::Human)
        } else if x.status == Status::InProgress {
            (!handed(id)).then_some(Hold::Working)
        } else {
            (x.status != Status::Open).then_some(Hold::Status)
        };
        if container {
            if !self.open_queued_in(id, members).is_empty() {
                return None;
            }
            // У эпика своей работы нет: внутри всё закрыто, значит закрывать. У задачи с подзадачами
            // она есть. `--epic` берёт только вложенное, поэтому запускать надо эпик над ней.
            let own = x.issue_type != "epic" && !x.is_template;
            return Some(match hold {
                Some(Hold::Human) => Why::Held(Hold::Human),
                Some(hold) if own => Why::Held(hold),
                None if own => {
                    let parent = self.parent.get(&i).map(|&p| &self.issues[p]);
                    Why::Subtasks(parent.filter(|p| p.issue_type == "epic").map(|p| p.id.clone()))
                }
                _ => Why::Held(Hold::Container),
            });
        }
        hold.map(Why::Held).or(outside.then_some(Why::Outside))
    }

    fn open_blocker(&self, i: usize) -> Option<&str> {
        self.issues[i].blockers().find(|b| self.get(b).is_none_or(|b| !b.closed()))
    }

    /// Не служебная запись и не шаблон.
    fn shown(&self, i: usize) -> bool {
        self.issues[i].issue_type != "event" && !self.issues[i].is_template
    }

    fn sorted(&self, mut list: Vec<usize>) -> Vec<&str> {
        list.sort_by(|&a, &b| natural(&self.issues[a].id).cmp(&natural(&self.issues[b].id)));
        list.into_iter().map(|i| self.issues[i].id.as_str()).collect()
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

    /// Незакрытые задачи цели, которых нет в её наборе, потому что они отложены.
    pub fn put_off(&self, target: &Target) -> Vec<&str> {
        let Some(all) = self.members(target) else { return Vec::new() };
        all.into_iter().filter(|&i| self.deferred(i)).map(|i| self.issues[i].id.as_str()).collect()
    }

    /// Незакрытые задачи цели, отложенные тоже, по ID; `None` — такой цели нет. Задача с
    /// подзадачами здесь есть, если очередь по этой цели берёт её саму.
    pub fn unfinished(&self, target: &Target) -> Option<Vec<&Issue>> {
        let mut list = self.members(target)?;
        list.retain(|&i| self.shown(i) && self.issues[i].issue_type != "epic" && !self.issues[i].closed());
        Some(self.sorted(list).into_iter().filter_map(|id| self.get(id)).collect())
    }

    /// ID всего незакрытого, по порядку.
    pub fn open_ids(&self) -> Vec<&str> {
        self.sorted((0..self.issues.len()).filter(|&i| !self.issues[i].closed()).collect())
    }

    /// Лежит в эпике, прямо или глубже.
    pub fn in_epic(&self, id: &str) -> bool {
        self.index.get(id).is_some_and(|&i| self.ancestors(i).any(|p| self.issues[p].issue_type == "epic"))
    }

    /// Набор задач цели; `None` — такой цели нет.
    pub fn set(&self, target: &Target) -> Option<Set> {
        let list = self.members(target)?;
        Some(self.in_order(list.into_iter().filter(|&i| !self.deferred(i)).collect()))
    }

    /// ID всех задач цели: закрытых и отложенных тоже.
    pub fn all_ids(&self, target: &Target) -> Vec<&str> {
        self.members(target).unwrap_or_default().into_iter().map(|i| self.issues[i].id.as_str()).collect()
    }

    /// Задачи цели, отложенные тоже.
    fn members(&self, target: &Target) -> Option<Vec<usize>> {
        let list: Vec<usize> = match target {
            Target::Project => (0..self.issues.len()).filter(|&i| self.is_work(i)).collect(),
            Target::Epic(id) => {
                let top = *self.index.get(id)?;
                let mut out = Vec::new();
                self.collect_work(top, &mut out);
                // Одна задача без подзадач — сама себе набор: её можно запустить отдельно.
                if out.is_empty() && self.is_work(top) {
                    out.push(top);
                }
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
        Some(list)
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

    /// Задача отложена сама или лежит под отложенной. Спрятанная на время слияния остаётся в
    /// наборе: без неё очередь сочла бы, что всё сделано.
    fn deferred(&self, i: usize) -> bool {
        !self.issues[i].closed()
            && std::iter::once(i)
                .chain(self.ancestors(i))
                .any(|p| self.issues[p].status == Status::Deferred && !self.issues[p].held())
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
    /// последним; среди равных — по приоритету, дате создания и ID. Срочные из готовых — впереди всех.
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
        // После обхода: готовая срочная ничего не ждёт, а стоять может за закрытым блокером.
        let urgent = |id: &str| self.get(id).is_some_and(|x| x.labels.iter().any(|l| l == URGENT_LABEL));
        rows.sort_by_key(|r| !(r.ready && urgent(&r.id)));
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

/// Список «менять» из раздела «Where to look»; в разделе без списков — все его файлы.
pub(crate) fn changing(description: &str) -> BTreeSet<String> {
    places(description).into_iter().filter(|p| !p.read).map(|p| p.path).collect()
}

/// Файлы раздела «Where to look»: текст в обратных кавычках с расширением, папки и имена
/// (`Queue::take`) расширения не имеют. Здесь в порядке упоминания; повторы остаются.
pub fn named(description: &str) -> Vec<String> {
    places(description).into_iter().map(|p| p.path).collect()
}

/// Упоминание файла в «Where to look».
#[derive(Debug)]
pub struct Place {
    pub path: String,
    /// Что в нём названо: запись «`путь`: `имя`, `имя`».
    pub names: Vec<String>,
    /// Файл задача создаёт сама: `new:путь`.
    pub new: bool,
    /// Только читать. Если в разделе есть список «менять», читать — всё вне его; иначе только список «прочитать».
    pub read: bool,
}

/// Открытый список «менять» или «прочитать».
struct Label {
    read: bool,
    /// Отступ его строки.
    at: usize,
    /// В самой строке метки файлов нет: весь список под ней. У «прочитать» — нет и папок.
    header: bool,
    /// Метка — сама пункт списка: соседние пункты не под ней.
    item: bool,
    /// Под меткой ещё ни одной строки.
    empty: bool,
}

impl Label {
    /// Того же ли списка непустая строка без метки; `blank` — перед ней пустая. Сомнение — в пользу
    /// «менять»: потерянный оттуда файл двум задачам дали бы править разом. Поэтому этот список
    /// тянется дальше, а «прочитать» берёт без отступа только то, что стоит прямо под своим заголовком.
    fn holds(&self, line: &str, blank: bool) -> bool {
        let text = line.trim_start();
        let item = text.trim_start_matches(|c: char| c.is_ascii_digit());
        let item = item.strip_prefix(['.', ')']).filter(|_| item.len() < text.len()).unwrap_or(text);
        let bare = item.trim_start_matches(['-', '*', '•']).trim_start();
        let listed = bare.len() < text.len();
        indent(line) > self.at
            || if self.read {
                self.header && !self.item && (!blank || self.empty) && (listed || bare.starts_with('`'))
            } else {
                bare.starts_with('`') || self.header && (listed || !blank)
            }
    }
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// Начало строки списка «менять» или «прочитать»; `true` — «прочитать».
fn listed(line: &str) -> Option<bool> {
    let text = line.trim_start().trim_start_matches(['-', '*', '•']).trim_start();
    let starts = |labels: [&str; 2]| labels.iter().any(|l| text.starts_with(l));
    if starts(["Change:", "Менять:"]) {
        Some(false)
    } else {
        starts(["Read:", "Прочитать:"]).then_some(true)
    }
}

pub fn places(description: &str) -> Vec<Place> {
    // Разделов несколько у объединённой задачи (`bdvr merge`): списки у каждого свои.
    let mut sections: Vec<Vec<&str>> = Vec::new();
    let mut inside = false;
    for line in description.lines() {
        if line.starts_with('#') {
            inside = where_heading(line);
            if inside {
                sections.push(Vec::new());
            }
        } else if let Some(section) = sections.last_mut().filter(|_| inside) {
            section.push(line);
        }
    }
    sections.iter().flat_map(|lines| section_places(lines)).collect()
}

fn section_places(lines: &[&str]) -> Vec<Place> {
    let split = lines.iter().any(|l| listed(l) == Some(false));
    let mut label: Option<Label> = None;
    let mut blank = false;
    let mut out = Vec::new();
    for line in lines {
        if let Some(read) = listed(line) {
            let mut quoted = line.split('`').skip(1).step_by(2);
            let header = !quoted.any(|q| read || file(q.strip_prefix("new:").unwrap_or(q)).is_some());
            let item = line.trim_start().starts_with(['-', '*', '•']);
            label = Some(Label { read, at: indent(line), header, item, empty: true });
        } else if !line.trim().is_empty() {
            label = label.filter(|label| label.holds(line, blank));
            label.iter_mut().for_each(|label| label.empty = false);
        }
        blank = line.trim().is_empty();
        let said = label.as_ref().map(|label| label.read);
        // Нечётные части — текст в обратных кавычках, чётные — между ними.
        let parts: Vec<&str> = line.split('`').collect();
        let mut i = 1;
        while i < parts.len() {
            let (quoted, new) = match parts[i].strip_prefix("new:") {
                Some(quoted) => (quoted, true),
                None => (parts[i], false),
            };
            let Some(path) = file(quoted) else {
                i += 2;
                continue;
            };
            let mut names = Vec::new();
            let mut before = ":";
            // Имя вида `Queue.step` похоже на файл, поэтому путь здесь узнаётся по «/».
            while parts.get(i + 1).is_some_and(|between| between.trim() == before)
                && parts.get(i + 2).is_some_and(|n| !n.contains('/') && !n.starts_with("new:"))
            {
                names.push(parts[i + 2].to_owned());
                before = ",";
                i += 2;
            }
            // Создаваемый файл задача пишет, где бы он ни стоял.
            let read = !new && if split { said != Some(false) } else { said == Some(true) };
            out.push(Place { path, names, new, read });
            i += 2;
        }
    }
    out
}

/// Описание, где в «Where to look» вместо `from` стоит `to`; без `to` упоминание убрано вместе с
/// именами из него, а строка, где кроме него файлов не было, — целиком.
pub fn repoint(description: &str, from: &str, to: Option<&str>) -> String {
    let mut inside = false;
    let lines = description.split_inclusive('\n').filter_map(|line| {
        if line.starts_with('#') {
            inside = where_heading(line.trim_end());
        }
        let parts: Vec<&str> = line.split('`').collect();
        // `new:путь` — файл, которого ещё и не должно быть.
        let ours = |i: usize| i % 2 == 1 && file(parts[i]).as_deref() == Some(from);
        if !inside || !(0..parts.len()).any(ours) {
            return Some(line.to_owned());
        }
        let Some(to) = to else { return dropped(&parts, ours) };
        let swapped = parts.iter().enumerate().map(|(i, &part)| match ours(i) {
            true => part.replacen(from, to, 1),
            false => part.to_owned(),
        });
        Some(swapped.collect::<Vec<_>>().join("`"))
    });
    lines.collect()
}

/// Строка из частей `parts` без упоминаний `ours`; `None` — других файлов в ней нет.
fn dropped(parts: &[&str], ours: impl Fn(usize) -> bool) -> Option<String> {
    let other = |i: usize| i % 2 == 1 && !ours(i) && file(parts[i].trim_start_matches("new:")).is_some();
    if !(0..parts.len()).any(other) {
        return None;
    }
    let mut out = parts[0].to_owned();
    let mut skipping = false;
    for i in (1..parts.len()).step_by(2) {
        // Имена за путём («: `имя`, `имя`») уходят вместе с ним.
        let name = skipping && [":", ","].contains(&parts[i - 1].trim()) && !parts[i].contains('/');
        skipping = ours(i) || name;
        if !skipping {
            out.push_str(&format!("`{}`{}", parts[i], parts.get(i + 1).unwrap_or(&"")));
        } else if parts.get(i + 1).is_some_and(|tail| tail.ends_with('\n')) {
            out = format!("{}\n", out.trim_end_matches([' ', ',', ':']));
        }
    }
    Some(out)
}

/// Сказано ли, с чего начинать.
pub fn has_where(description: &str) -> bool {
    description.lines().any(where_heading)
}

fn where_heading(line: &str) -> bool {
    line.starts_with('#') && line.trim_start_matches('#').trim() == "Where to look"
}

/// Путь без `./` и номера строки, если это файл.
pub(crate) fn file(quoted: &str) -> Option<String> {
    let path = quoted.split(':').next().unwrap_or_default();
    let path = path.strip_prefix("./").unwrap_or(path);
    let name = path.rsplit('/').next().unwrap_or_default();
    let (stem, extension) = name.rsplit_once('.')?;
    let letters = extension.chars().any(|c| c.is_ascii_alphabetic());
    let plain = extension.chars().all(|c| c.is_ascii_alphanumeric());
    (!stem.is_empty() && letters && plain && !path.contains(|c: char| c.is_whitespace() || c.is_control()))
        .then(|| path.to_owned())
}

/// Ключ для порядка ID: числа сравниваются как числа, «213.1.2» раньше «213.1.10».
fn natural(id: &str) -> Vec<(u64, String)> {
    let mut out = Vec::new();
    let mut rest = id;
    while !rest.is_empty() {
        let digits = rest.chars().take_while(char::is_ascii_digit).count();
        if digits > 0 {
            out.push((rest[..digits].parse().unwrap_or(u64::MAX), String::new()));
            rest = &rest[digits..];
        } else {
            let text = rest.chars().take_while(|c| !c.is_ascii_digit()).map(char::len_utf8).sum();
            out.push((0, rest[..text].to_owned()));
            rest = &rest[text..];
        }
    }
    out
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
