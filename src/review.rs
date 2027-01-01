//! Ревью: одна новая сессия только читает готовую спецификацию или группу целиком и ищет то, что
//! пропустили проверки. Каждую задачу отдельно не смотрят: проверка скриптом модели не стоит, а
//! дефекты на стыке задач видны только вместе. Чинит найденное обычная задача очереди.
//!
//! Автор свою работу проверяет плохо: две сложные задачи ai-getaway прошли все проверки, а ревью
//! нашло в них пять и четыре дефекта.

use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::model::Issue;
use crate::{rate, words};

pub const MODEL: &str = "opus";

/// Уровень для работы, где важны проверка и краевые случаи
/// (code.claude.com/docs/en/model-config, 22.12.2026). Ревью одно на все задачи.
pub const EFFORT: &str = "high";

/// Исправлений мало, и смотрят только их: по умолчанию хватает обычного уровня.
pub const FIXES_EFFORT: &str = "medium";

/// Больше кругов «ревью — исправление» на одну работу не бывает: новое найдётся всегда.
pub const ROUNDS: u32 = 3;

pub const EFFORTS: &[&str] = &["low", "medium", "high", "xhigh", "max"];

/// Семейства по возрастанию силы. Нужны только чтобы файл проекта не подменил модель на слабее.
pub(crate) const FAMILIES: [&str; 4] = ["haiku", "sonnet", "opus", "fable"];

/// Сила модели по имени семейства. Полное имя считается по своему семейству; `account` и имена
/// других поставщиков сравнить не с чем.
pub fn strength(model: &str) -> Option<usize> {
    FAMILIES.iter().position(|family| model.contains(family))
}

/// Каким быть ревью: настройки `review.*`, с которыми запущена очередь.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    pub enabled: bool,
    pub model: String,
    /// Только первого, полного ревью: исправления смотрят с `FIXES_EFFORT`.
    pub effort: String,
    pub rounds: u32,
    /// Усилие ревью исправлений.
    pub fixes_effort: String,
    /// Верхний предел одного ревью, доллары.
    pub budget: u32,
    /// Пределы для работ до `SMALL_LINES` и `MEDIUM_LINES` строк, не выше `budget`.
    pub small_budget: u32,
    pub medium_budget: u32,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            enabled: true,
            model: MODEL.into(),
            effort: EFFORT.into(),
            rounds: ROUNDS,
            fixes_effort: FIXES_EFFORT.into(),
            budget: BUDGET,
            small_budget: SMALL_BUDGET,
            medium_budget: MEDIUM_BUDGET,
        }
    }
}

/// Потолок цены в долларах. Ручное ревью одной задачи тратило 140–180 тысяч токенов, а здесь их
/// несколько; контекст в 200 тысяч, прочитанный 40 раз из кеша Opus 5.6 по $0,20, — $1,6.
pub const BUDGET: u32 = 10;

/// Работы поменьше: до стольких изменённых строк.
const SMALL_LINES: usize = 100;
const MEDIUM_LINES: usize = 500;

/// Их пределы по умолчанию. По доскам bdvr и ai-getaway на 22.12.2026 ни одно из 42 ревью одной задачи
/// не стоило больше $1,55, а 93 строки в живом запуске — $0,11.
pub const SMALL_BUDGET: u32 = 2;
pub const MEDIUM_BUDGET: u32 = 5;

/// Потолок ревью этого `diff` в долларах, не выше `rules.budget`.
pub fn budget(diff: &str, rules: &Rules) -> u32 {
    let head = |l: &str| l.starts_with("+++ ") || l.starts_with("--- ");
    let lines = diff.lines().filter(|l| l.starts_with(['+', '-']) && !head(l)).count();
    // Файл, чьи изменения не показаны, придётся читать целиком: по строкам его размер не виден.
    let hidden = diff.contains("its changes are not shown");
    let dollars = match lines {
        _ if hidden => rules.budget,
        _ if lines <= SMALL_LINES => rules.small_budget,
        _ if lines <= MEDIUM_LINES => rules.medium_budget,
        _ => rules.budget,
    };
    dollars.min(rules.budget)
}

/// Запись доски: ревью этой работы не хватило меньшего предела.
pub fn tight(name: &str) -> String {
    format!("review tight {name}")
}

/// Форма ответа.
pub const SCHEMA: &str = r#"{"type":"object","properties":{"findings":{"type":"array","items":{"type":"object","properties":{"place":{"type":"string"},"what":{"type":"string"},"example":{"type":"string"},"ours":{"type":"boolean"},"kind":{"type":"string","enum":["defect","scope","rule"]},"weight":{"type":"string","enum":["serious","minor"]},"rule":{"type":"string"}},"required":["place","what","example","ours","kind","weight"]}},"read":{"type":"array","items":{"type":"object","properties":{"place":{"type":"string"},"why":{"type":"string"}},"required":["place","why"]}}},"required":["findings","read"]}"#;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub place: String,
    pub what: String,
    /// На чём видно: вход или состояние и неверный итог.
    pub example: String,
    /// Дефект этой работы; иначе он был и до неё.
    pub ours: bool,
    /// Ответы и память прежней версии вида не называли: тогда искали только дефекты.
    #[serde(default)]
    pub kind: Kind,
    /// Не названо или непонятно — серьёзное: так и в памяти прежней версии, которая этого не знала.
    #[serde(default, deserialize_with = "weight")]
    pub weight: Weight,
    /// У `Kind::Rule` — файл и нарушенное правило.
    #[serde(default)]
    pub rule: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Defect,
    /// Сделано сверх задачи: решает человек, очередь это не исправляет.
    Scope,
    /// Нарушено записанное правило проекта.
    Rule,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Weight {
    /// Теряет или портит данные, ослабляет проверки или безопасность, прячет вопрос агента, роняет программу.
    #[default]
    Serious,
    Minor,
}

fn weight<'de, D: Deserializer<'de>>(from: D) -> Result<Weight, D::Error> {
    let named = Value::deserialize(from)?;
    Ok(if named == "minor" { Weight::Minor } else { Weight::Serious })
}

/// Что держит слияние и что уходит в отложенные задачи. До последнего круга держит всё: исправят и мелкое.
pub fn holding(findings: Vec<Finding>, last: bool) -> (Vec<Finding>, Vec<Finding>) {
    findings.into_iter().partition(|f| !last || f.weight == Weight::Serious)
}

impl Finding {
    pub fn text(&self) -> String {
        let kind = match self.kind {
            Kind::Defect => String::new(),
            Kind::Scope => format!("{}: ", words::BEYOND),
            Kind::Rule => words::broken_rule(&self.rule),
        };
        format!("{}: {kind}{}\n  {}", self.place, self.what, self.example)
    }
}

/// Место, которое перед слиянием стоит прочитать человеку.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub place: String,
    pub why: String,
}

/// Что посмотреть.
#[derive(Debug, Clone)]
pub struct Look<'a> {
    /// Папка с этим кодом.
    pub copy: &'a Path,
    pub rules: &'a Rules,
    pub diff: String,
    pub spec: Option<&'a Issue>,
    pub tasks: &'a [&'a Issue],
    /// `Some` — всё остальное уже видели, в `diff` только исправления; здесь — что тогда нашли.
    pub fixes: Option<&'a [Finding]>,
    /// Что о тех же файлах нашли круги до того.
    pub earlier: &'a [Finding],
    /// Что очередь приняла без человека: проверить, не потеряно ли покрытие.
    pub accepted: &'a [String],
    /// Какие файлы меняли две задачи, а слитое проверяли только тесты.
    pub overlapped: &'a [String],
}

/// Папка копии, где лежат прежние версии изменённых тестов и скиллов.
pub const BEFORE: &str = ".bdvr-before";

const ACCEPTED: &str = "The queue accepted the changes listed below without asking a person: tests removed, moved or skipped, and skills of the queue itself changed. Check each one: is the coverage still there, and is no check weakened? Lost coverage or a weakened check is a defect. The versions of the changed test and skill files before this work are in `.bdvr-before/`. A file that several tasks changed may have a second state in `.bdvr-before/<commit>/`, where `<commit>` starts an \"Accepted change\" section of the diff.";

const OVERLAPPED: &str = "Each task listed below changed the listed files while other work changed them too. Git merged them without conflicts and only the checks ran on the result: no one read the two changes together. Look in these files for changes that contradict each other, which the tests may miss.";

/// Ответ проверяющего.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Found {
    pub findings: Vec<Finding>,
    pub read: Vec<Place>,
}

/// Что нашли и во что это обошлось в долларах.
#[derive(Debug, Clone, Default)]
pub struct Seen {
    pub found: Found,
    pub cost: f64,
}

const FIXES: &str = "The rest of this work was reviewed before. The diff shows only what was changed since then, and the tasks are the ones that changed it. Report the earlier defects that are still there, unless a `DECISION:` in a task gives a sound reason, and the defects these changes brought in. Do not search the rest again.";

/// Замер 22–24.12.2026: 13 кругов с дефектами из 16 после первого — о файле, который это ревью уже
/// называло, а два круга подряд потребовали обратного друг другу. Доводов `DECISION:` прежних задач
/// в этом круге нет, поэтому неисправленное здесь — не повод назвать его снова.
const EARLIER: &str = "Rounds before that found the defects below in the same files. Each was fixed, turned down with a reason or recorded as a separate task, so report one again only if these changes brought it back. If your own finding asks to undo one of them, say so in `what` and name the behaviour that satisfies both. When it is one more case of the rule these findings are about, go through the other cases of that rule and list every wrong one in the same finding: each case you leave out costs another round.";

/// Почему ревью не состоялось.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Blind {
    /// Лимит, сеть или сервер: пройдёт само.
    Later(String),
    /// Само не пройдёт, или деньги потрачены, а ответа нет: как быть, решает человек.
    Lost(String),
}

/// Задание проверяющему. `said` — записанные в задаче решения и ответы человека. `mark` — случайное
/// слово в метках чужого текста: закрыть их раньше времени он не сможет.
pub fn prompt(look: &Look, said: impl Fn(&Issue) -> Vec<String>, mark: &str) -> String {
    let text = |is: &Issue| {
        let risk = if rate::risky(is) { "(a mistake here is costly: look here first)" } else { "" };
        let mut parts = vec![format!("{}: {}", is.id, is.title), risk.into(), is.description.clone()];
        parts.extend([is.acceptance_criteria.clone(), is.notes.clone()]);
        parts.extend(said(is));
        parts.retain(|p| !p.trim().is_empty());
        parts.join("\n\n")
    };
    let mut out = include_str!("review.md").trim().to_owned();
    if let Some(found) = look.fixes {
        let found: Vec<_> = found.iter().map(|f| format!("- {}", f.text())).collect();
        out += &format!("\n\n{FIXES}\n\n<found-{mark}>\n{}\n</found-{mark}>", found.join("\n"));
    }
    if !look.earlier.is_empty() {
        let found: Vec<_> = look.earlier.iter().map(|f| format!("- {}", f.text())).collect();
        out += &format!("\n\n{EARLIER}\n\n<earlier-{mark}>\n{}\n</earlier-{mark}>", found.join("\n"));
    }
    if !look.accepted.is_empty() {
        let lines: Vec<_> = look.accepted.iter().map(|line| format!("- {line}")).collect();
        out += &format!("\n\n{ACCEPTED}\n\n<accepted-{mark}>\n{}\n</accepted-{mark}>", lines.join("\n"));
    }
    if !look.overlapped.is_empty() {
        let lines: Vec<_> = look.overlapped.iter().map(|line| format!("- {line}")).collect();
        out += &format!("\n\n{OVERLAPPED}\n\n<overlapped-{mark}>\n{}\n</overlapped-{mark}>", lines.join("\n"));
    }
    for (name, is) in look.spec.map(|s| ("spec", s)).into_iter().chain(look.tasks.iter().map(|t| ("task", *t))) {
        out += &format!("\n\n<{name}-{mark}>\n{}\n</{name}-{mark}>", text(is));
    }
    out + &format!("\n\n<diff-{mark}>\n{}\n</diff-{mark}>\n", look.diff)
}

pub fn parse(answer: Value) -> Result<Found> {
    serde_json::from_value(answer).context("ревью: непонятный ответ")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_finding_without_a_kind_is_a_defect() {
        let one = |more: &str| {
            let old = format!(
                r#"{{"findings": [{{"place": "a:1", "what": "w", "example": "e", "ours": true{more}}}], "read": []}}"#
            );
            parse(serde_json::from_str(&old).unwrap()).unwrap().findings.remove(0)
        };
        assert_eq!((one("").kind, one("").text().as_str()), (Kind::Defect, "a:1: w\n  e"));
        let rule = one(r#", "kind": "rule", "rule": "CLAUDE.md: без часов""#);
        assert_eq!(rule.text(), "a:1: нарушено правило «CLAUDE.md: без часов»: w\n  e");
        assert_eq!(one(r#", "kind": "scope""#).text(), "a:1: сверх задачи: w\n  e");
    }

    #[test]
    fn only_the_minor_findings_of_the_last_round_do_not_hold_the_merge() {
        let one = |place: &str, more: &str| {
            let text = format!(r#"{{"place": "{place}", "what": "w", "example": "e", "ours": true{more}}}"#);
            serde_json::from_str::<Finding>(&text).unwrap()
        };
        let all = vec![
            one("старое", ""),
            one("мелкое", r#", "weight": "minor""#),
            one("серьёзное", r#", "weight": "serious""#),
            one("непонятное", r#", "weight": "Мелочь""#),
            one("пустое", r#", "weight": null"#),
            one("нарушено правило", r#", "weight": "minor", "kind": "rule""#),
        ];
        let places = |found: &[Finding]| found.iter().map(|f| f.place.clone()).collect::<Vec<_>>();
        let (hold, later) = holding(all.clone(), true);
        assert_eq!(places(&hold), ["старое", "серьёзное", "непонятное", "пустое"]);
        assert_eq!(places(&later), ["мелкое", "нарушено правило"]);
        assert_eq!(holding(all.clone(), false), (all, Vec::new()));
        // Память о ревью хранит вид и после записи.
        let kept: Finding = serde_json::from_value(serde_json::to_value(&later[0]).unwrap()).unwrap();
        assert_eq!(kept, later[0]);
    }

    #[test]
    fn a_small_work_gets_a_smaller_budget() {
        let diff = |n: usize| format!("--- a/x\n+++ b/x\n@@ -1 +1 @@\n где-то\n{}", "+строка\n".repeat(n));
        let of = |rules: &Rules, n| budget(&diff(n), rules);
        let rules = Rules::default();
        assert_eq!([0, 100, 101, 500, 501].map(|n| of(&rules, n)), [2, 2, 5, 5, 10]);
        assert_eq!(budget("lock.php: changed, but its changes are not shown", &rules), 10);
        // Предел человека ниже опускает и меньшие, выше — поднимает только полный.
        let low = Rules { budget: 1, ..Rules::default() };
        assert_eq!([0, 101, 501].map(|n| of(&low, n)), [1, 1, 1]);
        let high = Rules { budget: 20, ..Rules::default() };
        assert_eq!([0, 101, 501].map(|n| of(&high, n)), [2, 5, 20]);
        let named = Rules { small_budget: 3, medium_budget: 7, ..Rules::default() };
        assert_eq!([100, 101, 501].map(|n| of(&named, n)), [3, 7, 10]);
    }

    #[test]
    fn rules_from_before_these_fields_read_with_the_defaults() {
        let old = json!({"enabled": true, "model": "opus", "effort": "high", "rounds": 2, "budget": 8});
        let rules: Rules = serde_json::from_value(old).unwrap();
        assert_eq!((rules.small_budget, rules.medium_budget, rules.fixes_effort.as_str()), (2, 5, "medium"));
    }

    #[test]
    fn prompt_holds_the_spec_every_task_and_the_diff() {
        let issue = |v| serde_json::from_value::<Issue>(v).unwrap();
        let spec = issue(json!({"id": "a", "title": "Оплата"}));
        let one = issue(json!({"id": "a-1", "title": "Скидка", "acceptance_criteria": "5%"}));
        let two = issue(json!({"id": "a-2", "title": "Вход", "labels": ["risk:high"]}));
        let rules = Rules::default();
        let (copy, tasks) = (Path::new("/c"), [&one, &two]);
        let look = Look {
            copy,
            rules: &rules,
            diff: "+x".into(),
            spec: Some(&spec),
            tasks: &tasks,
            fixes: None,
            earlier: &[],
            accepted: &[],
            overlapped: &[],
        };
        let said = |is: &Issue| if is.id == "a-1" { vec!["DECISION: так".into()] } else { Vec::new() };
        let text = prompt(&look, said, "x7");
        for part in [
            "<spec-x7>\na: Оплата\n</spec-x7>",
            "<task-x7>\na-1: Скидка\n\n5%\n\nDECISION: так\n</task-x7>",
            "a-2: Вход\n\n(a mistake here is costly",
            "<diff-x7>\n+x\n</diff-x7>",
        ] {
            assert!(text.contains(part), "нет {part}: {text}");
        }
        assert!(!text.contains("reviewed before") && !text.contains("<overlapped-") && !text.contains("<earlier-"));
        let lines = ["a-1: src/a.rs".to_owned()];
        let text = prompt(&Look { overlapped: &lines, ..look.clone() }, said, "x7");
        assert!(text.contains("<overlapped-x7>\n- a-1: src/a.rs\n</overlapped-x7>"), "{text}");
        let found =
            json!({"findings": [{"place": "a:1", "what": "минус", "example": "−1 → 0", "ours": true}], "read": []});
        let found = parse(found).unwrap().findings;
        let text = prompt(&Look { fixes: Some(&found), earlier: &found, ..look }, said, "x7");
        for block in ["found", "earlier"] {
            assert!(text.contains(&format!("<{block}-x7>\n- a:1: минус\n  −1 → 0\n</{block}-x7>")), "{text}");
        }
        assert!(parse(json!({"findings": [{"what": "x"}], "read": []})).is_err());
    }
}
