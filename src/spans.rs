//! Куда ушло время задачи: очередь отмечает на доске, что с задачей происходит, а раскладка по
//! отметкам — чистая.

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

/// Что с задачей. `Limit` — ждёт без человека: лимит подписки, сбой сервера или своё место.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Works,
    Checks,
    /// Приёмочные проверки задачи; в разборе времени это часть проверок.
    Accept,
    /// Проверка прошла: очередь вливает работу и убирает за ней.
    Merge,
    Limit,
    Human,
    Silent,
    /// Задача сделана или очередь никто не ведёт: время до новой отметки не в счёт.
    Closed,
}

/// С `at` и до следующей отметки задача в `phase`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    pub at: Timestamp,
    pub phase: Phase,
}

/// Что очередь делает с эпиком или группой целиком, по порядку.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Review,
    /// Полный прогон и отложенная приёмка.
    Run,
    /// Слияние в основную ветку.
    Merge,
}

/// Ключ записи доски с этапами эпика или группы `name`: с какого времени какой, `None` — никакой.
pub fn stages(name: &str) -> String {
    format!("stages {name}")
}

/// С какого времени какой этап; `None` — никакой не идёт.
pub type StageMark = (Timestamp, Option<Stage>);

/// Компьютер спал с первого времени по второе.
pub type Sleep = (Timestamp, Timestamp);

/// Ключ записи доски с отметками задачи и ключ записи со всеми снами.
pub fn note(issue: &str) -> String {
    format!("phases {issue}")
}
pub const SLEEPS: &str = "sleeps";
/// Прошлые паузы и остановки очереди, парами времён, как сны.
pub const PAUSES: &str = "pauses";

/// Добавляет отметку, если фаза сменилась. Отметка задним числом (молчание началось с последней
/// записи журнала) не раньше предыдущей.
pub fn push(marks: &mut Vec<Mark>, at: Timestamp, phase: Phase) -> bool {
    let last = marks.last();
    if last.is_some_and(|m| m.phase == phase) {
        return false;
    }
    let at = last.map_or(at, |m| at.max(m.at));
    marks.push(Mark { at, phase });
    true
}

/// Очередь с `seen` никто не ведёт: дальше время не идёт ни в работу, ни в проверки. Человека ждут и
/// без ведущего. Задача без отметок остаётся без них.
pub fn left(marks: &mut Vec<Mark>, seen: Timestamp) -> bool {
    marks.last().is_some_and(|m| m.phase != Phase::Human) && push(marks, seen, Phase::Closed)
}

/// Шесть частей в сумме дают всё время без сна и без того, пока задача была закрыта.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Split {
    pub works: SignedDuration,
    pub checks: SignedDuration,
    pub merge: SignedDuration,
    pub limit: SignedDuration,
    pub human: SignedDuration,
    pub silent: SignedDuration,
    pub asleep: SignedDuration,
    /// Без сна.
    pub closed: SignedDuration,
}

impl Split {
    /// На что ушло больше всего; `None` — времени не было.
    pub fn most(&self) -> Option<(Phase, SignedDuration)> {
        let all = [
            (Phase::Works, self.works),
            (Phase::Checks, self.checks),
            (Phase::Merge, self.merge),
            (Phase::Limit, self.limit),
            (Phase::Human, self.human),
            (Phase::Silent, self.silent),
        ];
        all.into_iter().filter(|(_, d)| d.is_positive()).max_by_key(|(_, d)| *d)
    }
}

/// Сколько из отрезка `from`–`to` компьютер проспал. Сны могут повторяться и пересекаться.
pub fn asleep(sleeps: &[Sleep], from: Timestamp, to: Timestamp) -> SignedDuration {
    let mut sorted = sleeps.to_vec();
    sorted.sort();
    let mut done = from;
    let mut all = SignedDuration::ZERO;
    for (start, end) in sorted {
        let (start, end) = (start.max(done), end.min(to));
        if end > start {
            all += end.duration_since(start);
            done = end;
        }
    }
    all
}

/// Время от `from` до `to` по фазам. До первой отметки агент работает: задача только запущена.
pub fn split(marks: &[Mark], sleeps: &[Sleep], from: Timestamp, to: Timestamp) -> Split {
    let mut out = Split { asleep: asleep(sleeps, from, to), ..Split::default() };
    let mut at = from;
    let mut phase = Phase::Works;
    let end = Mark { at: to, phase: Phase::Works };
    for next in marks.iter().chain([&end]) {
        let until = next.at.clamp(at, to.max(at));
        let time = until.duration_since(at) - asleep(sleeps, at, until);
        *match phase {
            Phase::Works => &mut out.works,
            Phase::Checks | Phase::Accept => &mut out.checks,
            Phase::Merge => &mut out.merge,
            Phase::Limit => &mut out.limit,
            Phase::Human => &mut out.human,
            Phase::Silent => &mut out.silent,
            Phase::Closed => &mut out.closed,
        } += time;
        (at, phase) = (until, next.phase);
    }
    out
}
