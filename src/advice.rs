//! Предложения ослабить или усилить правило «когда звать» — по тому, что человек принимал и что правил.
//! Без модели. Правило меняет только человек: здесь его лишь предлагают и помнят отказ.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::board::Board;
use crate::kinds::{Before, Kind, Own, Rule, Rules, Sign, Touched};
use crate::rate;
use crate::whatif::{self, Fix, History};
use crate::words;

// Пороги выбраны, а не измерены: замеров того, сколько задач хватает для доверия, нет.

/// Отпустить — это перестать смотреть, поэтому доказательств нужно много: столько принятых без правок подряд.
pub const LOOSEN_STREAK: usize = 10;
/// Правки считают среди стольких последних задач вида: давние уже ничего не говорят о нынешних.
pub const TIGHTEN_WINDOW: usize = 10;
/// Меньше стольких задач — это ещё не история: как в сводке по сложности.
pub const TIGHTEN_SEEN: usize = 5;
/// Столько правленых в окне — уже привычка, а не случай. Позвать лишний раз дешевле, чем пропустить, поэтому
/// порог ниже, чем чтобы отпустить.
pub const TIGHTEN_FIXES: usize = 3;
/// Отклонённое возвращается, когда набралось столько новых принятых: половина ряда — заметная перемена.
pub const LOOSEN_AGAIN: usize = 5;
/// То же для правленых: ещё столько же, сколько хватило в первый раз.
pub const TIGHTEN_AGAIN: usize = TIGHTEN_FIXES;

/// Запись доски: отклонённые предложения.
const KEY: &str = "advice kept";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Turn {
    Loosen,
    Tighten,
}

/// О каком виде речь: у своего — его имя и признак, у остальных — ключ настройки, чтобы запись о виде
/// следующей версии не ломала чтение доски.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subject {
    pub name: String,
    pub sign: Option<Sign>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Advice {
    pub subject: Subject,
    pub turn: Turn,
    /// Правило самого человека сейчас и каким его предлагают сделать.
    pub from: Rule,
    pub to: Rule,
    /// Принято подряд или правлено среди последних `of`.
    pub count: usize,
    pub of: usize,
    /// Задачи, на которых предложение держится: по ним видно, сколько нового набралось после отказа.
    #[serde(default)]
    tasks: BTreeSet<String>,
}

/// Отклонённое человеком.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    subject: Subject,
    turn: Turn,
    seen: BTreeSet<String>,
}

/// Чем кончилась одна задача прошлого.
struct Case<'a> {
    id: &'a str,
    kinds: Vec<Kind>,
    own: Vec<&'a Own>,
    merged: bool,
    fix: Option<Fix>,
    /// Где её останавливали.
    stopped: Rule,
}

/// Что предложить. `mine` — правила самого человека, `project` — файла проекта: снять можно только своё.
pub fn advise(history: &History, mine: &Rules, project: &Rules, always: bool, kept: &[Kept]) -> Vec<Advice> {
    let both = mine.with(project);
    let cases = cases(history, &both);
    let known = Kind::ALL.iter().map(|kind| (Subject { name: kind.key().into(), sign: None }, Some(*kind)));
    let own = both.own.iter().map(|o| (Subject { name: o.name.clone(), sign: Some(o.sign.clone()) }, None));
    // «Звать меня: всегда» держит план и слияние и без правил.
    let forced = Rule { code: always, merge: always, ..Rule::default() };
    known
        .chain(own)
        .filter_map(|(subject, kind)| {
            let of: Vec<&Case> = cases
                .iter()
                .filter(|case| match kind {
                    Some(kind) => case.kinds.contains(&kind),
                    None => case.own.iter().any(|o| subject.is(o)),
                })
                .collect();
            let risky = kind.is_some_and(|kind| Kind::RISKY.contains(&kind));
            let loosen = (!risky).then(|| loosen(&subject, &of, mine, project, &both, forced)).flatten();
            loosen.or_else(|| tighten(&subject, &of, mine, &both, forced))
        })
        .filter(|advice| !advice.declined(kept))
        .collect()
}

/// Задачи с известным исходом, от старой к новой.
fn cases<'a>(history: &'a History, rules: &'a Rules) -> Vec<Case<'a>> {
    let mut all = BTreeMap::new();
    for task in &history.tasks {
        // Свой режим задачи сильнее правил вида: о них она ничего не говорит.
        let Some(is) = task.is.as_ref().filter(|is| !rate::moded(is)) else { continue };
        let own = || history.events.iter().filter(|e| e.issue.as_deref() == Some(task.id.as_str()));
        let done = own().filter(|e| e.text.starts_with(words::DONE)).map(|e| e.at).next_back();
        let Some(at) = done.or_else(|| own().map(|e| e.at).next_back()) else { continue };
        let mut stopped = Rule { code: own().any(|e| words::plan_shown(&e.text)), ..Rule::default() };
        for step in own().filter_map(|e| words::held_shown(&e.text)) {
            match step {
                Before::Check => stopped.check = true,
                Before::Accept => stopped.accept = true,
                Before::Merge => stopped.merge = true,
            }
        }
        let touched = Touched { paths: task.paths.clone(), checks: false };
        let (kinds, fit) = rules.fitting(is, task.begun, &touched);
        let fix = whatif::fixed(task, own());
        all.insert((at, &task.id), Case { id: &task.id, kinds, own: fit, merged: done.is_some(), fix, stopped });
    }
    all.into_values().collect()
}

fn loosen(
    subject: &Subject,
    of: &[&Case],
    mine: &Rules,
    project: &Rules,
    both: &Rules,
    forced: Rule,
) -> Option<Advice> {
    let from = subject.rule(mine);
    let gone = from.beyond(subject.rule(project).join(forced));
    if !gone.stops() {
        return None;
    }
    let mut streak: Vec<&Case> = Vec::new();
    for case in of {
        if case.fix.is_some() {
            streak.clear();
        } else if case.merged && case.stopped.beyond(without(case.stopped, gone)).stops() {
            streak.push(case);
        }
    }
    // Деньги, вход, базу и проверки не отпускают и заодно с другим видом: снятую остановку должно держать
    // их собственное правило.
    let bare = |kind: &Kind| gone.beyond(both.get(*kind).unwrap_or_default().join(forced)).stops();
    let released = streak.iter().any(|case| case.kinds.iter().any(|k| Kind::RISKY.contains(k) && bare(k)));
    if streak.len() < LOOSEN_STREAK || released {
        return None;
    }
    Some(Advice {
        subject: subject.clone(),
        turn: Turn::Loosen,
        from,
        to: without(from, gone),
        count: streak.len(),
        of: streak.len(),
        tasks: streak.iter().map(|case| case.id.to_owned()).collect(),
    })
}

fn tighten(subject: &Subject, of: &[&Case], mine: &Rules, both: &Rules, forced: Rule) -> Option<Advice> {
    // Замечание к плану — не правка готового.
    let ready = |case: &&&Case| match case.fix {
        Some(Fix::Plan) => false,
        Some(_) => true,
        None => case.merged,
    };
    let judged: Vec<&&Case> = of.iter().filter(ready).collect();
    let last = &judged[judged.len().saturating_sub(TIGHTEN_WINDOW)..];
    let count = last.iter().filter(|case| case.fix.is_some()).count();
    if last.len() < TIGHTEN_SEEN || count < TIGHTEN_FIXES {
        return None;
    }
    let now = subject.rule(both).join(forced);
    let from = subject.rule(mine);
    // Без остановок — показать готовое до слияния; уже показывают, а правки идут — показать план.
    let to = if !now.stops() {
        Rule { merge: true, ..from }
    } else if !now.code {
        Rule { code: true, ..from }
    } else {
        return None;
    };
    Some(Advice {
        subject: subject.clone(),
        turn: Turn::Tighten,
        from,
        to,
        count,
        of: last.len(),
        tasks: judged.iter().filter(|case| case.fix.is_some()).map(|case| case.id.to_owned()).collect(),
    })
}

/// `rule` без остановок `gone`; ответ на вопросы остаётся.
fn without(rule: Rule, gone: Rule) -> Rule {
    Rule { answer: rule.answer, ..rule.beyond(gone) }
}

impl Subject {
    fn is(&self, own: &Own) -> bool {
        self.name == own.name && self.sign.as_ref() == Some(&own.sign)
    }

    fn kind(&self) -> Option<Kind> {
        self.sign.is_none().then(|| Kind::ALL.into_iter().find(|kind| kind.key() == self.name)).flatten()
    }

    fn rule(&self, rules: &Rules) -> Rule {
        let own = || rules.own.iter().find(|o| self.is(o)).map(|o| o.rule);
        self.kind().map_or_else(own, |kind| rules.get(kind)).unwrap_or_default()
    }
}

impl Advice {
    /// Правила человека после согласия.
    #[must_use]
    pub fn apply(&self, mine: &Rules) -> Rules {
        let mut all = mine.clone();
        if let Some(kind) = self.subject.kind() {
            all.set(kind, self.to);
        } else if let Some(own) = all.own.iter_mut().find(|o| self.subject.is(o)) {
            own.rule = self.to;
        } else if let Some(sign) = &self.subject.sign {
            // Вид из файла проекта: у человека о нём ещё ничего нет.
            all.own.push(Own { name: self.subject.name.clone(), sign: sign.clone(), rule: self.to });
        }
        all
    }

    /// Отклонено, и с тех пор нового набралось мало.
    fn declined(&self, kept: &[Kept]) -> bool {
        let again = match self.turn {
            Turn::Loosen => LOOSEN_AGAIN,
            Turn::Tighten => TIGHTEN_AGAIN,
        };
        let same = |k: &&Kept| k.subject == self.subject && k.turn == self.turn;
        kept.iter().find(same).is_some_and(|k| self.tasks.difference(&k.seen).count() < again)
    }
}

/// Отклонённые предложения.
pub fn kept(board: &Board) -> Result<Vec<Kept>> {
    Ok(board.note(KEY)?.unwrap_or_default())
}

/// «Оставить как есть».
pub fn keep(board: &Board, advice: &Advice) -> Result<()> {
    let mut all = kept(board)?;
    all.retain(|k| k.subject != advice.subject || k.turn != advice.turn);
    all.push(Kept { subject: advice.subject.clone(), turn: advice.turn, seen: advice.tasks.clone() });
    board.put(KEY, &all)
}
