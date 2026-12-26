//! Группы задач: метка `group:<имя>`. Собирает их `bdvr group`, а не `bd label`: там опечатка в
//! имени молча даёт вторую группу.

use std::collections::BTreeSet;

use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;

use crate::forest::{Forest, GROUP_PREFIX, Hold, Target};
use crate::tasks::Door;
use crate::words;

/// Метка группы с этим именем.
pub fn label(name: &str) -> String {
    format!("{GROUP_PREFIX}{name}")
}

/// Имя годится, если оно непустое и без пробелов и запятых: иначе `--group` и список разойдутся.
pub fn check_name(name: &str) -> Result<()> {
    if name.is_empty() || name.contains(|c: char| c.is_whitespace() || c.is_control() || c == ',') {
        bail!("{}", words::group_name_bad(name));
    }
    Ok(())
}

/// Есть ли группа с этим именем: хотя бы одна задача несёт её метку, закрытая тоже.
pub fn exists(forest: &Forest, name: &str) -> bool {
    let label = label(name);
    forest.issues().any(|x| x.labels.contains(&label))
}

/// Имена всех групп проекта, по алфавиту.
pub fn names(forest: &Forest) -> Vec<String> {
    let found: BTreeSet<&str> = forest
        .issues()
        .flat_map(|x| x.labels.iter())
        .filter_map(|l| l.strip_prefix(GROUP_PREFIX))
        .filter(|n| !n.is_empty())
        .collect();
    found.into_iter().map(str::to_owned).collect()
}

/// Пишет метку группы каждой из задач; `joined` зовётся после каждой записи.
pub fn add(tasks: &Door, name: &str, ids: &[String], mut joined: impl FnMut(&str)) -> Result<()> {
    check_name(name)?;
    let label = label(name);
    for id in ids {
        tasks.label(id, &label)?;
        joined(id);
    }
    Ok(())
}

/// Названные в `bdvr run <ID>…` задачи, собранные в группу; в bd ещё ничего не записано.
pub struct Gathered {
    /// `run-<первая названная>`.
    pub name: String,
    /// Кому из названных метку ещё писать.
    pub add: Vec<String>,
    /// Задачи проекта, какими они станут после записи.
    pub forest: Forest,
    /// Кто из названных не начнётся, пока не вмешаются, и почему.
    pub held: Vec<(String, Hold)>,
}

/// Проверяет все названные задачи разом: отказ должен прийти до первой записи в bd.
pub fn gather(forest: &Forest, issues: &[String]) -> Result<Gathered> {
    let mut ids: Vec<&str> = Vec::new();
    for said in issues {
        let id = forest.resolve(said).with_context(|| words::task_missing(said))?;
        let task = forest.get(id).with_context(|| words::task_missing(said))?;
        ensure!(!task.closed(), words::run_closed(id));
        ensure!(task.issue_type != "epic", words::run_epic(id));
        ensure!(!ids.contains(&id), words::run_twice(id));
        ids.push(id);
    }
    let name = format!("run-{}", ids.first().context("не названо ни одной задачи")?);
    let label = label(&name);
    // Чужая открытая задача с той же меткой пошла бы вместе с названными.
    let others: Vec<&str> = forest
        .issues()
        .filter(|x| !x.closed() && x.labels.contains(&label) && !ids.contains(&x.id.as_str()))
        .map(|x| x.id.as_str())
        .collect();
    ensure!(others.is_empty(), words::run_group_busy(&name, &others));
    let mut all: Vec<_> = forest.issues().cloned().collect();
    let mut add = Vec::new();
    for x in &mut all {
        if ids.contains(&x.id.as_str()) && !x.labels.contains(&label) {
            x.labels.push(label.clone());
            add.push(x.id.clone());
        }
    }
    let held = ids.iter().filter_map(|&id| {
        let hold = forest.hold(id)?;
        let goes = match &hold {
            Hold::Waits(b) | Hold::ParentWaits(_, b) => ids.contains(&b.as_str()),
            Hold::Container => true,
            _ => false,
        };
        (!goes).then(|| (id.to_owned(), hold))
    });
    let held = held.collect();
    Ok(Gathered { name, add, forest: Forest::new(all), held })
}

/// Сводка группы для `bdvr group`: сколько её задач закрыто и какая задача из неё следующая.
#[derive(Debug, PartialEq, Serialize)]
pub struct Summary {
    pub name: String,
    pub closed: usize,
    pub total: usize,
    pub next: Option<String>,
}

/// Сводки всех групп, по алфавиту. «Следующая» — та же, что первая готовая в `bdvr next --group`.
pub fn summaries(forest: &Forest) -> Vec<Summary> {
    names(forest)
        .into_iter()
        .map(|name| {
            let label = label(&name);
            let tasks: Vec<_> = forest.issues().filter(|x| x.labels.contains(&label)).collect();
            let next = forest.set(&Target::Group(name.clone())).and_then(|set| set.next().map(str::to_owned));
            Summary { closed: tasks.iter().filter(|x| x.closed()).count(), total: tasks.len(), name, next }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::check_name;

    #[test]
    fn name_is_one_word_without_commas() {
        assert!(check_name("rel").is_ok());
        assert!(check_name("rel-2").is_ok());
        assert!(check_name("").is_err());
        assert!(check_name("два слова").is_err());
        assert!(check_name("rel,api").is_err());
        assert!(check_name("rel\tapi").is_err());
        assert!(check_name("rel\u{1b}[2J").is_err());
    }
}
