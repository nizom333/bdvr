//! Сложность и риск задач. Сложность — насколько ясен подход: по ней очередь выбирает модель.
//! Риск — насколько дорога ошибка: такой код перед слиянием спецификации читает человек.

use std::collections::BTreeMap;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::Issue;
use crate::review;

const LABEL: &str = "complexity:";

/// Метка задачи, которую очередь не вливает без человека («С остановкой» в окне).
pub const STOP: &str = "stop:merge";
/// Начала меток своей модели и своего усилия задачи.
pub const MODEL_PIN: &str = "model:";
pub const EFFORT_PIN: &str = "effort:";

/// Метка задачи «По шагам»: сначала план и согласие с ним, потом код и остановка перед слиянием.
pub const STEPS: &str = "mode:steps";

/// Метка задачи «Сама»: уровень «всегда» её не останавливает.
pub const AUTO: &str = "mode:auto";

/// Метка задачи «Делаю сам»: дойдя до неё, очередь отдаёт код человеку.
pub const MINE: &str = "mode:mine";

/// Свой режим задачи; задача без метки идёт по правилу.
pub const MODES: [&str; 4] = [AUTO, STOP, STEPS, MINE];

fn has(is: &Issue, label: &str) -> bool {
    is.labels.iter().any(|l| l == label)
}

/// Вливать ли её только по слову человека. `always` — «Звать меня: всегда».
pub fn stops(is: &Issue, always: bool) -> bool {
    steps(is, always) || has(is, STOP)
}

/// Идёт ли задача по шагам: своим режимом или по правилу «всегда».
pub fn steps(is: &Issue, always: bool) -> bool {
    has(is, STEPS) || always && !moded(is)
}

/// Есть ли у задачи свой режим.
pub fn moded(is: &Issue) -> bool {
    MODES.iter().any(|m| has(is, m))
}

pub fn mine(is: &Issue) -> bool {
    has(is, MINE)
}

/// Что человек выбрал этой задаче меткой с началом `pin`.
pub fn pinned<'a>(is: &'a Issue, pin: &str) -> Option<&'a str> {
    is.labels.iter().find_map(|l| l.strip_prefix(pin))
}

/// Метка задачи, ошибка в которой дорого стоит: её код перед слиянием читает человек.
pub const RISK: &str = "risk:high";

/// Модель, которая оценивает: читает задачи и код, ничего не меняя.
pub const MODEL: &str = "sonnet";

/// Уровень оценки: обычный для ясной работы.
pub const EFFORT: &str = "medium";

/// Сколько задач оценивают за раз.
pub const BATCH: usize = 40;

/// Сколько знаков описания видит оценщик: остальное он решит и по началу.
const DESCRIPTION: usize = 3000;

/// Больше критериев — задача велика для одной сессии. Шесть — предел нарезки (`skills/bdvr-tickets`).
/// Замер 21.12.2026: ai-getaway-311.3, 10 критериев — контекст до 165,5 тыс. и 11,4 млн токенов.
/// Но 311.4 с 9 критериями по готовому образцу стоила 1,4 млн, поэтому это сигнал, а не запрет.
pub const CRITERIA: usize = 6;

/// То же для `complexity:hard`: сложная задача на opus с первого раза прошла 1 из 4 (`bdvr spend`,
/// 23.12.2026).
pub const HARD_CRITERIA: usize = 3;

/// Сколько критериев помещается в одну сессию этой задачи.
pub fn limit(is: &Issue) -> usize {
    if Level::of(is) == Some(Level::Hard) { HARD_CRITERIA } else { CRITERIA }
}

/// Сколько критериев у слишком большой задачи: строк `- [ ]`, см. [`criteria`]. У эпика и закрытой
/// задачи не считаются: их уже не делать одной сессией.
pub fn oversized(is: &Issue) -> Option<usize> {
    if is.closed() || is.issue_type == "epic" {
        return None;
    }
    let count = criteria(is);
    (count > limit(is)).then_some(count)
}

/// Поделят ли задачу, окажись она сложной: до оценки этого не узнать.
pub fn may_split(is: &Issue) -> bool {
    !is.closed() && is.issue_type != "epic" && !mine(is) && criteria(is) > HARD_CRITERIA
}

/// Не сказано, что значит «готово»: нет ни строки `- [ ]` в описании, ни текста в поле критериев.
/// Готовой такую объявляла бы сама сессия.
pub fn unspecified(is: &Issue) -> bool {
    !is.closed() && is.issue_type != "epic" && criteria(is) == 0 && is.acceptance_criteria.trim().is_empty()
}

/// Строки `- [ ]` описания и поля `acceptance_criteria`: bd держит критерии в любом из двух.
pub fn criteria(is: &Issue) -> usize {
    let lines = is.description.lines().chain(is.acceptance_criteria.lines());
    lines.filter(|l| l.trim_start().starts_with("- [ ]")).count()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Simple,
    Medium,
    Hard,
}

impl Level {
    pub const ALL: [Self; 3] = [Self::Simple, Self::Medium, Self::Hard];

    /// Уровень из метки задачи.
    pub fn of(is: &Issue) -> Option<Self> {
        let name = is.labels.iter().find_map(|l| l.strip_prefix(LABEL))?;
        Self::ALL.into_iter().find(|l| l.name() == name)
    }

    fn name(self) -> &'static str {
        match self {
            Self::Simple => "simple",
            Self::Medium => "medium",
            Self::Hard => "hard",
        }
    }

    pub fn label(self) -> String {
        format!("{LABEL}{}", self.name())
    }

    /// Уровень усилия (code.claude.com/docs/en/model-config, 22.12.2026): `low` — мелкие правки,
    /// `medium` — обычная работа и начало для моделей 5.6. Sonnet 5.6 на обычных уровнях тратит на
    /// 10% больше, чем 5.5 (anthropic.com/claude-opus-5-6-and-sonnet-5-6), поэтому выше не ставим:
    /// краевые случаи ловит ревью на всю спецификацию.
    pub fn effort(self) -> &'static str {
        match self {
            Self::Simple => "low",
            Self::Medium | Self::Hard => "medium",
        }
    }

    pub fn model(self) -> &'static str {
        match self {
            Self::Simple => "haiku",
            Self::Medium => "sonnet",
            Self::Hard => "opus",
        }
    }
}

/// Уровень следующей по силе модели; `None` — сильнее очередь сама не возьмёт или имя полное.
pub fn stronger(model: &str) -> Option<Level> {
    let at = Level::ALL.iter().position(|l| l.model() == model)?;
    Level::ALL.get(at + 1).copied()
}

/// Уровень, на который человек может поднять задачу: следующий за `model` и за уже взятым подъёмом.
pub fn next(model: &str, raised: Option<Level>) -> Option<Level> {
    let own = stronger(model)?;
    match raised {
        None => Some(own),
        Some(raised) => stronger(raised.model()).map(|next| next.max(own)),
    }
}

/// Модель, с которой подняли на `level`: [`stronger`] поднимает ровно на ступень.
pub fn weaker(level: Level) -> &'static str {
    Level::ALL[(level as usize).saturating_sub(1)].model()
}

/// Запись доски: задачу запускали рискованной; метку агент мог потом снять.
pub fn risk_note(issue: &str) -> String {
    format!("risk {issue}")
}

/// Запись доски: с какой сложностью запустили задачу.
pub fn level_note(issue: &str) -> String {
    format!("level {issue}")
}

pub fn risky(is: &Issue) -> bool {
    is.labels.iter().any(|l| l == RISK)
}

/// Что оценщик сказал о задаче.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct Rated {
    pub level: Level,
    pub risky: bool,
}

/// Форма ответа оценщика.
pub const SCHEMA: &str = r#"{"type":"object","properties":{"tasks":{"type":"array","items":{"type":"object","properties":{"id":{"type":"string"},"level":{"enum":["simple","medium","hard"]},"risky":{"type":"boolean"}},"required":["id","level","risky"]}}},"required":["tasks"]}"#;

pub fn prompt(tasks: &[&Issue]) -> String {
    #[derive(Serialize)]
    struct Task<'a> {
        id: &'a str,
        title: &'a str,
        description: String,
    }
    let tasks: Vec<_> = tasks
        .iter()
        .map(|is| Task {
            id: &is.id,
            title: &is.title,
            description: is.description.chars().take(DESCRIPTION).collect(),
        })
        .collect();
    let tasks = serde_json::to_string(&tasks).unwrap_or_default();
    format!(include_str!("rate.md"), tasks = tasks)
}

/// Оценки из ответа — только для задач, о которых спрашивали.
pub fn parse(answer: Value, asked: &[&Issue]) -> Result<BTreeMap<String, Rated>> {
    #[derive(Deserialize)]
    struct Answer {
        tasks: Vec<One>,
    }
    #[derive(Deserialize)]
    struct One {
        id: String,
        #[serde(flatten)]
        rated: Rated,
    }
    let answer: Answer = serde_json::from_value(answer).context("оценка сложности: непонятный ответ")?;
    Ok(answer.tasks.into_iter().filter(|t| asked.iter().any(|is| is.id == t.id)).map(|t| (t.id, t.rated)).collect())
}

/// Модель аккаунта: сессии её не называют.
pub const ACCOUNT: &str = "account";
/// Настройка советника «без него».
pub const NONE: &str = "none";
/// Настройка усилия «уровень самой модели».
pub const BY_MODEL: &str = "model";

/// Настройки выбора по сложности (`models.*`, `effort.*`, `advisor.*`, `rate.*`); по три значения —
/// простой, средней и сложной задаче.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Picks {
    pub models: [String; 3],
    pub effort: [String; 3],
    pub advisor: [String; 3],
    /// Оценивать ли задачи без метки сложности.
    pub rating: bool,
    /// Модель оценщика.
    pub rater: String,
}

impl Default for Picks {
    fn default() -> Self {
        Self {
            models: Level::ALL.map(|l| l.model().to_owned()),
            effort: Level::ALL.map(|l| l.effort().to_owned()),
            advisor: Level::ALL.map(|_| NONE.to_owned()),
            rating: true,
            rater: MODEL.to_owned(),
        }
    }
}

/// Что названо при запуске для всех задач сразу: оно важнее настроек уровней.
#[derive(Debug, Clone, Copy, Default)]
pub struct Asked<'a> {
    pub model: Option<&'a str>,
    /// `run --effort`; `None` — по `effort.*`, `auto` — встроенное по сложности.
    pub effort: Option<&'a str>,
    pub advisor: Option<&'a str>,
}

/// С чем пойдёт сессия задачи. Внешний `None` — решит оценка сложности, внутренний — флага не будет.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Plan<'a> {
    pub model: Option<Option<&'a str>>,
    pub effort: Option<Option<&'a str>>,
    pub advisor: Option<Option<&'a str>>,
}

impl Picks {
    /// Уровень, с которым задачу запустят: без оценщика задача без метки — средняя.
    pub fn level(&self, is: &Issue) -> Option<Level> {
        Level::of(is).or((!self.rating).then_some(Level::Medium))
    }

    pub fn model<'a>(&'a self, asked: Option<&'a str>, level: Option<Level>) -> Option<&'a str> {
        asked.or_else(|| level.map(|l| &*self.models[l as usize])).filter(|m| *m != ACCOUNT)
    }

    /// Модель сессии, если её выбрала сама очередь; `None` — человек: при запуске, полным именем или
    /// «как у аккаунта». `real` — модель из журнала, пусто — ещё неизвестна: сессию прежней очереди
    /// могли уже поднять.
    pub fn chosen<'a>(&'a self, asked: Option<&str>, level: Option<Level>, real: &'a str) -> Option<&'a str> {
        let short = |name: &&str| Level::ALL.iter().any(|l| l.model() == *name);
        let planned = self.model(None, level).filter(short).filter(|_| asked.is_none())?;
        let family = Level::ALL.into_iter().map(Level::model).find(|m| real.contains(m));
        Some(family.unwrap_or(if real.is_empty() { planned } else { real }))
    }

    pub fn effort<'a>(&'a self, asked: Option<&'a str>, level: Option<Level>) -> Option<&'a str> {
        let named = match asked {
            None => level.map(|l| &*self.effort[l as usize]),
            Some("auto") => level.map(Level::effort),
            named => named,
        };
        named.filter(|e| *e != BY_MODEL)
    }

    /// Советник: `run --advisor` (`off`, `auto` или имя модели), без него — `advisor.*`. `auto` —
    /// только средней задаче: простая и без него справится, а сложную и так ведёт opus. Своя же
    /// модель не советник.
    pub fn advisor<'a>(&'a self, asked: Option<&'a str>, level: Option<Level>, model: Option<&str>) -> Option<&'a str> {
        let advisor = match asked.or_else(|| level.map(|l| &*self.advisor[l as usize]))? {
            "off" | NONE => return None,
            "auto" => (level? == Level::Medium).then_some("opus")?,
            name => name,
        };
        // Имя семейства («opus») и полное («claude-opus-5-5») — одна модель, с какой бы стороны ни
        // стояло короткое.
        let covers = |short: &str, full: &str| full == short || full.starts_with(&format!("claude-{short}-"));
        (!model.is_some_and(|own| covers(advisor, own) || covers(own, advisor))).then_some(advisor)
    }

    /// Названная модель и уровень задачи, которую могли поднять. Подъём только усиливает: настройка
    /// уровня самой задачи сильнее него остаётся в силе, а названное человеком при запуске важнее всего.
    /// Настройка уровня подъёма не решает: сессия шла бы не на той модели, что названа в словах о нём.
    pub fn lifted<'a>(
        &'a self,
        asked: Option<&'a str>,
        own: Option<Level>,
        raised: Option<Level>,
    ) -> (Option<&'a str>, Option<Level>) {
        let level = own.max(raised);
        let Some(raised) = raised else { return (asked, level) };
        // «Как у аккаунта» и чужое имя не с чем сравнить: берут их, только если метка выше подъёма.
        let kept = own.map(|l| &*self.models[l as usize]).filter(|set| {
            review::strength(set).map_or(own > Some(raised), |at| Some(at) >= review::strength(raised.model()))
        });
        (asked.or(kept).or(Some(raised.model())), level)
    }

    /// [`Picks::plan`] задачи, которую могли поднять.
    pub fn planned<'a>(&'a self, mut asked: Asked<'a>, own: Option<Level>, raised: Option<Level>) -> Plan<'a> {
        let (model, level) = self.lifted(asked.model, own, raised);
        asked.model = model;
        self.plan(asked, level)
    }

    /// Всё о сессии задачи уровня `level`; без уровня известно то, что при любой оценке одинаково.
    pub fn plan<'a>(&'a self, asked: Asked<'a>, level: Option<Level>) -> Plan<'a> {
        let at = |level| {
            let model = self.model(asked.model, Some(level));
            (model, self.effort(asked.effort, Some(level)), self.advisor(asked.advisor, Some(level), model))
        };
        if let Some(level) = level.or((!self.rating).then_some(Level::Medium)) {
            let (model, effort, advisor) = at(level);
            return Plan { model: Some(model), effort: Some(effort), advisor: Some(advisor) };
        }
        let all = Level::ALL.map(at);
        fn same<T: PartialEq + Copy>(v: [T; 3]) -> Option<T> {
            (v[0] == v[1] && v[1] == v[2]).then_some(v[0])
        }
        Plan { model: same(all.map(|a| a.0)), effort: same(all.map(|a| a.1)), advisor: same(all.map(|a| a.2)) }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_raise_never_makes_the_model_weaker() {
        let of = |models: [&str; 3], own, raised| {
            let picks = Picks { models: models.map(str::to_owned), ..Picks::default() };
            let (named, level) = picks.lifted(None, Some(own), Some(raised));
            picks.model(named, level).map(str::to_owned)
        };
        let usual = ["haiku", "sonnet", "opus"];
        let (simple, medium, hard) = (Level::Simple, Level::Medium, Level::Hard);
        assert_eq!(of(usual, simple, medium).as_deref(), Some("sonnet"));
        assert_eq!(of(usual, hard, medium).as_deref(), Some("opus"), "метка выше подъёма");
        assert_eq!(of(["haiku", "opus", "opus"], medium, medium).as_deref(), Some("opus"), "настройка сильнее");
        assert_eq!(of(["haiku", "haiku", "haiku"], hard, medium).as_deref(), Some("sonnet"), "настройка слабее");
        assert_eq!(of(["haiku", "sonnet", "fable"], hard, medium).as_deref(), Some("fable"));
        assert_eq!(of(["haiku", "sonnet", ACCOUNT], hard, medium), None);
    }

    /// Подъём называют по лестнице («haiku не справился, дальше sonnet»), поэтому настройка другого
    /// уровня не решает, с чем пойдёт сессия, а настройка уровня самой задачи сильнее остаётся.
    #[test]
    fn a_raise_is_compared_with_the_setting_of_the_tasks_own_level() {
        let of = |models: [&str; 3], own| {
            let picks = Picks { models: models.map(str::to_owned), ..Picks::default() };
            let (named, level) = picks.lifted(None, Some(own), Some(Level::Medium));
            picks.model(named, level).map(str::to_owned)
        };
        let (simple, medium) = (Level::Simple, Level::Medium);
        assert_eq!(of(["haiku", "opus", "opus"], simple).as_deref(), Some("sonnet"));
        assert_eq!(of(["haiku", "fable", "opus"], medium).as_deref(), Some("fable"));
        assert_eq!(of(["fable", "sonnet", "opus"], simple).as_deref(), Some("fable"));
        let full = "claude-fable-5-2";
        assert_eq!(of(["haiku", full, "opus"], medium).as_deref(), Some(full));
    }

    #[test]
    fn a_model_is_not_advised_by_itself_under_either_name() {
        let (picks, hard) = (Picks::default(), Some(Level::Hard));
        for (asked, own) in [("claude-opus-5-5", "opus"), ("opus", "claude-opus-5-5"), ("opus", "opus")] {
            assert_eq!(picks.advisor(Some(asked), hard, Some(own)), None, "{asked} для {own}");
        }
        assert_eq!(picks.advisor(Some("claude-opus-5-5"), hard, Some("claude-opus-5-5")), None);
        // Два полных имени разных версий — разные модели.
        for (asked, own) in [("claude-opus-5-5", "claude-opus-4-8"), ("claude-opus-5-5", "sonnet")] {
            assert_eq!(picks.advisor(Some(asked), hard, Some(own)), Some(asked), "{asked} для {own}");
        }
    }

    #[test]
    fn only_a_model_the_queue_chose_gives_way_to_a_stronger_one() {
        let next = |m| stronger(m).map(Level::model);
        assert_eq!(
            ["haiku", "sonnet", "opus", "fable", "claude-haiku-5-5"].map(next),
            [Some("sonnet"), Some("opus"), None, None, None]
        );
        let named = |models: [&str; 3]| Picks { models: models.map(str::to_owned), ..Picks::default() };
        let (usual, medium) = (Picks::default(), Some(Level::Medium));
        assert_eq!(usual.chosen(None, medium, ""), Some("sonnet"));
        assert_eq!(usual.chosen(None, medium, "claude-sonnet-5-6"), Some("sonnet"));
        assert_eq!(usual.chosen(None, medium, "claude-opus-5-6"), Some("opus"), "уже подняла прежняя очередь");
        assert_eq!(usual.chosen(None, medium, "claude-fable-5-2").and_then(stronger), None);
        for asked in ["sonnet", "haiku", ACCOUNT] {
            assert_eq!(usual.chosen(Some(asked), medium, "claude-sonnet-5-6"), None, "--model {asked}");
        }
        for own in [ACCOUNT, "claude-sonnet-5-6"] {
            assert_eq!(named(["haiku", own, "opus"]).chosen(None, medium, "claude-sonnet-5-6"), None, "{own}");
        }
        assert_eq!(usual.chosen(None, None, "claude-sonnet-5-6"), None, "чья модель, неизвестно");
    }

    #[test]
    fn more_than_six_criteria_are_too_many_for_one_session() {
        let task = |n: usize, status: &str, kind: &str| -> Issue {
            let lines = "- [ ] критерий\n".repeat(n);
            serde_json::from_value(
                json!({"id": "a", "status": status, "issue_type": kind, "created_at": "2026-12-21T00:00:00Z",
                "description": format!("## Acceptance criteria\n\n{lines}- пункт\nв тексте - [ ] не строка")}),
            )
            .unwrap()
        };
        assert_eq!(oversized(&task(6, "open", "task")), None);
        assert_eq!(oversized(&task(7, "open", "task")), Some(7));
        assert_eq!(oversized(&task(10, "closed", "task")), None);
        assert_eq!(oversized(&task(10, "open", "epic")), None);
        let hard = |n| Issue { labels: vec![Level::Hard.label()], ..task(n, "open", "task") };
        assert_eq!((oversized(&hard(3)), oversized(&hard(4))), (None, Some(4)));
    }

    #[test]
    fn a_task_says_what_done_means_in_either_place() {
        let bare = |description: &str, field: &str, kind: &str| {
            let at = "2026-12-22T00:00:00Z";
            unspecified(
                &serde_json::from_value(json!({"id": "a", "status": "open", "issue_type": kind, "created_at": at,
                "description": description, "acceptance_criteria": field}))
                .unwrap(),
            )
        };
        assert!(bare("Почини вход", " \n", "task"));
        assert!(!bare("## Acceptance criteria\n  - [ ] вход работает", "", "bug"));
        assert!(!bare("Почини вход", "вход работает", "task"));
        assert!(!bare("Оплата", "", "epic"), "у эпика критерии — в задачах");
    }

    #[test]
    fn rates_only_what_was_asked() {
        let is: Issue = serde_json::from_value(
            json!({"id": "a-1", "title": "Т", "description": "я".repeat(5000), "labels": ["x", "complexity:hard"]}),
        )
        .unwrap();
        assert_eq!(Level::of(&is), Some(Level::Hard));
        let text = prompt(&[&is]);
        assert!(text.contains(r#"[{"id":"a-1","title":"Т""#) && text.chars().count() < 5000, "{text}");
        let answer = json!({"tasks": [{"id": "a-1", "level": "simple", "risky": true}, {"id": "z", "level": "hard", "risky": false}]});
        assert_eq!(
            parse(answer, &[&is]).unwrap(),
            BTreeMap::from([("a-1".into(), Rated { level: Level::Simple, risky: true })])
        );
        for bad in [json!({"id": "a-1", "level": "huge", "risky": true}), json!({"id": "a-1", "level": "hard"})] {
            assert!(parse(json!({"tasks": [bad]}), &[&is]).is_err());
        }
        assert_eq!(Level::Simple.label(), "complexity:simple");
    }
}
