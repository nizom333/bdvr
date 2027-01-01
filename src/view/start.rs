//! Экран «Начать»: каким будет запуск эпика или группы, пока его ещё не начали.

use std::mem;
use std::path::Path;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::View;
use crate::board::Plan;
use crate::engine::Queue;
use crate::forecast::Forecast;
use crate::forest::Target;
use crate::hours::Week;
use crate::rate;
use crate::screen::Shot;
use crate::words;

#[derive(Debug, Serialize, Deserialize)]
pub struct Start {
    /// Снимок, каким он станет после запуска: строки очереди и путь в основную ветку.
    pub view: View,
    /// Прогноз на каждый выбор «по сколько» и «звать ли».
    pub variants: Vec<Variant>,
    /// Когда кончит идущая очередь: «Следом».
    pub after: Option<Timestamp>,
    /// Задачи без критериев приёмки: очередь их пропустит.
    pub unclear: Vec<String>,
    /// Очередь этого проекта кто-то ведёт.
    pub led: bool,
    /// Уже назначенный запуск этой цели.
    pub plan: Option<Plan>,
    /// Что запустить в терминале, когда вести некому.
    pub command: Option<String>,
    pub parallel: u8,
    pub accept: bool,
    /// «Звать меня: всегда».
    pub always: bool,
    /// «Ночью решать самой» у назначенного запуска.
    #[serde(default)]
    pub alone: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Variant {
    pub parallel: u8,
    pub accept: bool,
    pub always: bool,
    /// «Ночью решать самой». Без часов человека таких вариантов нет: ночи у прогноза нет.
    #[serde(default)]
    pub alone: bool,
    pub forecast: Option<Forecast>,
}

impl Start {
    /// Называет команду для проекта в папке `project`.
    pub fn at(mut self, project: &Path) -> Self {
        self.command = self.command.map(|c| words::at_project(&c, project));
        self
    }
}

/// Имя из задач уходит в терминал: как есть только то, что там ничего не значит.
fn shell(name: &str) -> String {
    let plain = name.chars().all(|c| c.is_alphanumeric() || "._-".contains(c));
    if plain { name.to_owned() } else { format!("'{}'", name.replace('\'', r"'\''")) }
}

/// `at` — выбранный срок, `None` — следом за идущей. `None` в ответе — задачи не прочитаны или цели нет.
/// Снимок на время расчёта подменяется и возвращается как был.
pub fn start(shot: &mut Shot, target: &Target, at: Option<Timestamp>, now: Timestamp) -> Option<Start> {
    shot.forest.as_ref()?.set(target)?;
    let real = View::of(shot, now);
    // Очередь этой цели уже стоит на доске и ждёт своего часа: это тоже назначение.
    let waiting = real.begins.filter(|p| p.target == *target);
    let other = shot.queue.as_ref().is_some_and(|q| q.target != *target);
    let after = real.forecast.filter(|_| other).and_then(|f| f.end).map(|end| end.on(now));
    let plan = shot.plan.clone().filter(|p| p.target == *target).or(waiting);
    // Управляющий символ при вставке в терминал выходит и из кавычек: такую команду не предлагаем.
    let typed = !target.name().chars().any(char::is_control);
    let command = (typed && !shot.running).then(|| match (&shot.queue, target) {
        (Some(_), _) => "bdvr resume".to_owned(),
        (None, Target::Epic(id)) => format!("bdvr run --epic {}", shell(id)),
        (None, Target::Group(name)) => format!("bdvr run --group {}", shell(name)),
        (None, Target::Project) => "bdvr run --all".to_owned(),
    });
    let led = shot.running;
    let mut how = shot.how.as_ref().unwrap_or(&shot.settled).clone();
    let parallel = plan.as_ref().map_or(how.parallel, |p| p.parallel).clamp(1, 3);
    let accept = plan.as_ref().map_or_else(|| how.accepts(), |p| p.accept);
    let always = plan.as_ref().map_or(how.always, |p| p.always);
    let alone = plan.as_ref().is_some_and(|p| p.alone);
    let nights: &[bool] = if how.habits.present == Week::ALWAYS { &[false] } else { &[false, true] };
    (how.branch, how.ask) = (None, false);

    let mut queue = Queue::new(target.clone(), now);
    queue.begin = at.or(after).filter(|at| *at > now);
    queue.dropped = shot.dropped.clone();
    // Прошлое идущей очереди к будущей не относится.
    let was = (shot.queue.replace(queue), shot.how.take(), mem::replace(&mut shot.running, true));
    let past = (mem::take(&mut shot.delays), shot.base.take(), shot.stood.take());
    let mut variants = Vec::new();
    let mut shown = None;
    for n in 1..=3 {
        for (called, every) in [(true, false), (false, false), (false, true)] {
            for &night in nights {
                let mut how = how.clone();
                (how.parallel, how.called, how.accept_changes, how.always) = (n, Some(called), called, every);
                shot.how = Some(how);
                if let Some(queue) = shot.queue.as_mut() {
                    queue.alone = night;
                }
                let mut view = View::of(shot, now);
                let forecast = view.forecast.take();
                variants.push(Variant { parallel: n, accept: called, always: every, alone: night, forecast });
                if (n, called, every, night) == (parallel, accept && !always, always, false) {
                    shown = Some(view);
                }
            }
        }
    }
    (shot.queue, shot.how, shot.running) = was;
    (shot.delays, shot.base, shot.stood) = past;

    let mut view = shown?;
    view.now.clear();
    view.places.clear();
    view.asked.clear();
    let forest = shot.forest.as_ref()?;
    let unclear = view.queue.iter().filter(|r| r.step != Some(4) && forest.get(&r.id).is_some_and(rate::unspecified));
    let unclear = unclear.map(|r| r.id.clone()).collect();
    Some(Start { view, variants, after, unclear, led, plan, command, parallel, accept, always, alone })
}
