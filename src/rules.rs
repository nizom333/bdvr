//! Правило сессии — конец её системного промпта.
//!
//! У всех задач очереди оно одинаково до байта, а номер задачи стоит в сообщении: начало
//! запроса совпадает, и следующая сессия берёт его из кеша, а не записывает заново.

use std::path::Path;

use crate::forest::Target;
use crate::how::How;
use crate::setup;
use crate::tasks::Kind;

/// Правило сессий очереди проекта `project`. `into` — общая ветка; `None` — ветки нет.
/// `cap` — потолок цены задачи в долларах: один на очередь, поэтому начало запроса у её сессий общее.
/// `store` — где задачи: от этого зависят названные команды.
/// `tests_later` — тесты пишутся, но не запускаются; без общей ветки прогона в конце нет, и там оно не действует.
pub fn session(project: &Path, into: Option<&str>, cap: u32, tests_later: bool, store: Kind) -> String {
    let tests = if tests_later { include_str!("rules-tests-later.md") } else { include_str!("rules-tests.md") };
    let branch = match into {
        Some(into) => include_str!("rules-branch.md").replace("{tests}", tests.trim()).replace("{into}", into),
        None => include_str!("rules-alone.md").to_owned(),
    };
    let own = store == Kind::Own;
    let pick = |beads: &'static str, ours: &'static str| if own { ours } else { beads };
    let backlog = pick(include_str!("rules-beads.md"), include_str!("rules-own.md"));
    include_str!("rules.md")
        .replace("{branch}", branch.trim())
        .replace("{tasks}", backlog.trim())
        .replace("{a_task}", pick("a beads task", "a task"))
        .replace("{tool}", pick("bd, ", ""))
        .replace("{note}", pick("bd comments add <id> -f <file>", "bdvr task note <id> --file <file>"))
        .replace("{read}", pick("bd comments", "bdvr task show --comments"))
        .replace("{cap}", &cap.to_string())
        .replace("{project}", &quote(project))
        .trim()
        .to_owned()
}

/// Добавка к первому сообщению сессии бага.
pub fn bug() -> &'static str {
    include_str!("rules-bug.md").trim()
}

/// Добавка к первому сообщению задачи, которой при `session.tests: later` тесты всё же нужны.
pub fn runs_tests() -> &'static str {
    include_str!("rules-tests-run.md").trim()
}

/// Имя общей ветки эпика или группы.
pub fn integration_branch(owner: &str) -> String {
    format!("{}-integration", task_branch(owner))
}

/// Ветка задачи: её номер без знаков, которых git не терпит.
pub fn task_branch(issue: &str) -> String {
    let allowed = |c: char| if c.is_alphanumeric() || "-_.".contains(c) { c } else { '-' };
    issue.replace("..", "-").chars().map(allowed).collect()
}

/// Общая ветка очереди; `None` — задачи делаются прямо в папке проекта.
pub fn into_branch(how: &How, target: &Target) -> Option<String> {
    match (how.no_branch, &how.branch, target) {
        (true, ..) => None,
        (_, Some(branch), _) => Some(branch.clone()),
        (_, _, Target::Epic(name) | Target::Group(name)) => Some(integration_branch(name)),
        (_, _, Target::Project) => None,
    }
}

/// Основная ветка этой цели; `None` — готовое остаётся в общей. Без `queue.land_groups` ветка группы
/// остаётся человеку, а без общей ветки вливать нечего.
pub fn base_branch(how: &How, target: &Target) -> Option<String> {
    whole(how, target).then(|| how.base.clone().unwrap_or_else(|| setup::BASE.to_owned()))
}

/// Смотрит ли очередь сделанное целиком: ревью, полный прогон и слияние в основную ветку.
pub fn whole(how: &How, target: &Target) -> bool {
    let ends = match target {
        Target::Epic(_) => true,
        Target::Group(_) => how.land_groups,
        Target::Project => false,
    };
    ends && into_branch(how, target).is_some()
}

pub(crate) fn quote(path: &Path) -> String {
    format!("'{}'", path.display().to_string().replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rule_has_no_gaps_and_no_task() {
        for (into, later) in [(Some("shop-pay-integration"), false), (Some("shop-pay-integration"), true), (None, true)]
        {
            let rule = session(Path::new("/p/it's"), into, 40, later, Kind::Beads);
            assert!(!rule.contains('{') && !rule.contains('}'), "не всё подставлено: {rule}");
            assert!(!rule.contains("BEADS_DIR"), "переменную задают настройки запуска: {rule}");
            assert!(rule.contains("up to $40 "), "{rule}");
        }
    }

    #[test]
    fn tests_wait_for_the_end_only_where_there_is_an_end() {
        let rule = |into, later| session(Path::new("/p"), into, 40, later, Kind::Beads);
        let (now, later) = (rule(Some("e-integration"), false), rule(Some("e-integration"), true));
        assert!(now.contains("run the test files that cover the code you changed"), "{now}");
        assert!(!later.contains("run the test files that cover"), "{later}");
        for said in [
            "do not run any",
            "start nothing they need",
            "wins over the skill",
            "formatter, linter and type checks stay",
        ] {
            assert!(later.contains(said) && !now.contains(said), "{said}: {later}");
        }
        assert!(later.contains("git diff e-integration...HEAD"), "{later}");
        assert_eq!(rule(None, true), rule(None, false), "без общей ветки прогона в конце нет");
    }

    #[test]
    fn a_rule_names_the_commands_of_its_store() {
        for into in [Some("e-integration"), None] {
            let rule = |store| session(Path::new("/p"), into, 40, false, store);
            let (beads, own) = (rule(Kind::Beads), rule(Kind::Own));
            assert!(beads.contains("`bd comments add <id> -f <file>`") && beads.contains("bd defer"), "{beads}");
            assert!(!own.split(|c: char| !c.is_alphanumeric()).any(|w| w == "bd"), "{own}");
            for command in ["bdvr task note <id> --file", "bdvr task find", "bdvr task defer", "bdvr task link"] {
                assert!(own.contains(command), "{command}: {own}");
            }
            assert!(!own.to_lowercase().contains("beads"), "{own}");
            assert!(own.len() <= beads.len(), "{} > {}", own.len(), beads.len());
        }
    }

    #[test]
    fn the_bug_rule_stays_short() {
        let said = bug().chars().count();
        assert!(said <= 1200, "{said}");
    }

    #[test]
    fn branch_name_is_safe_for_git() {
        assert_eq!(integration_branch("shop/pay v2..x"), "shop-pay-v2-x-integration");
    }
}
