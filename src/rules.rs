//! Правило сессии — конец её системного промпта.
//!
//! У всех задач очереди оно одинаково до байта, а номер задачи стоит в сообщении: начало
//! запроса совпадает, и следующая сессия берёт его из кеша, а не записывает заново.

use std::path::Path;

/// Правило сессий очереди проекта `project`. `into` — общая ветка; `None` — ветки нет.
/// `cap` — потолок цены задачи в долларах: один на очередь, поэтому начало запроса у её сессий общее.
pub fn session(project: &Path, into: Option<&str>, cap: u32) -> String {
    let branch = match into {
        Some(into) => include_str!("rules-branch.md").replace("{into}", into),
        None => include_str!("rules-alone.md").to_owned(),
    };
    include_str!("rules.md")
        .replace("{branch}", branch.trim())
        .replace("{cap}", &cap.to_string())
        .replace("{project}", &quote(project))
        .trim()
        .to_owned()
}

/// Добавка к первому сообщению сессии бага.
pub fn bug() -> &'static str {
    include_str!("rules-bug.md").trim()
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

fn quote(path: &Path) -> String {
    format!("'{}'", path.display().to_string().replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rule_has_no_gaps_and_no_task() {
        for into in [Some("shop-pay-integration"), None] {
            let rule = session(Path::new("/p/it's"), into, 40);
            assert!(!rule.contains('{') && !rule.contains('}'), "не всё подставлено: {rule}");
            assert!(!rule.contains("BEADS_DIR"), "переменную задают настройки запуска: {rule}");
            assert!(rule.contains("up to $40 "), "{rule}");
        }
    }

    #[test]
    fn branch_name_is_safe_for_git() {
        assert_eq!(integration_branch("shop/pay v2..x"), "shop-pay-v2-x-integration");
    }
}
