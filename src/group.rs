//! Группы задач: метка `group:<имя>`. Собирает их `bdvr group`, а не `bd label`: там опечатка в
//! имени молча даёт вторую группу.

use std::collections::BTreeSet;

use anyhow::{Result, bail};
use serde::Serialize;

use crate::forest::{Forest, GROUP_PREFIX, Target};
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
