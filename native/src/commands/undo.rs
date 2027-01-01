//! Отмена того, что сделали в окне и что можно вернуть: режим задачи, «Отложить», настройка.
//! Ушедшее наружу (слияние, ответ агенту) сюда не попадает.
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use bdvr::settings::Value;
use bdvr::view::{Row, View};
use bdvr_desk::act::{self, Act, Way};
use bdvr_desk::settings::{self as files, No};
use gpui::{AnyWindowHandle, App, AppContext, Global};

use super::words;
use crate::app::Root;
use crate::popped::Popped;
use crate::settings::Settings;
use crate::state::{Place, State};
use crate::tasks::{WAYS, way_of};

/// Сколько последних действий помнится: отменяют то, что ещё держат в голове.
const KEPT: usize = 50;

/// Одно поручение, которым действие возвращают или повторяют.
#[derive(Clone)]
pub(crate) enum Do {
    Act(Act),
    /// Выбор «когда звать» по видам задач; `None` — как в файле.
    Rules(Option<bdvr::kinds::Rules>),
    /// «Звать меня».
    Level {
        accept: bool,
        always: bool,
    },
    /// Без значения ключ убирается из файла; `project` — из файла проекта.
    Set {
        key: &'static str,
        value: Option<Value>,
        project: bool,
    },
    /// «Раз в N эпиков» из доски проекта.
    Every {
        what: files::Schedule,
        every: u32,
    },
    /// Файл настроек целиком; `from` — каким он должен быть сейчас.
    File {
        shared: bool,
        from: String,
        to: String,
    },
}

#[derive(Clone)]
pub(crate) struct Step {
    pub title: String,
    pub back: Vec<Do>,
    pub again: Vec<Do>,
}

/// Сделанное и отменённое в одном проекте.
#[derive(Default)]
struct Trail {
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// Отмена ещё записывается: следующая могла бы её обогнать.
    busy: bool,
    /// Растёт с каждым новым действием: после него отменённое уже не повторить.
    turn: u64,
}

/// По проектам: окно могли увести в другой, а его действия там ни при чём.
#[derive(Default)]
struct Trails(HashMap<PathBuf, Trail>);

impl Global for Trails {}

/// Действие удалось: теперь его можно отменить.
pub(crate) fn done(project: &Path, step: Step, cx: &mut App) {
    let trail = cx.default_global::<Trails>().0.entry(project.to_owned()).or_default();
    trail.undo.push(step);
    if trail.undo.len() > KEPT {
        trail.undo.remove(0);
    }
    trail.redo.clear();
    trail.turn += 1;
}

/// Что отменится (`again` — повторится) следующим.
pub(crate) fn next(project: &Path, again: bool, cx: &App) -> Option<String> {
    let trail = cx.try_global::<Trails>()?.0.get(project).filter(|t| !t.busy)?;
    let steps = if again { &trail.redo } else { &trail.undo };
    steps.last().map(|s| s.title.clone())
}

/// Все задачи снимка: очередь, разделы и сделанное.
pub(super) fn rows(view: &View) -> impl Iterator<Item = &Row> {
    view.queue.iter().chain(view.sections.iter().flat_map(|s| &s.rows)).chain(&view.done)
}

/// Чем вернуть поручение, пока оно ещё не сделано. `None` — вернуть его нельзя.
pub(crate) fn inverse(act: &Act, state: &State) -> Option<Step> {
    let view = state.real()?;
    let row = |id: &String| rows(view).find(|r| r.id == *id);
    let titled = |title: fn(Option<&str>, usize) -> String, issues: &[String]| {
        let one = issues.first().filter(|_| issues.len() == 1).and_then(row);
        title(one.map(|r| r.number.as_str()), issues.len())
    };
    let (title, back) = match act {
        Act::Defer { issues } => {
            (titled(words::deferring, issues), vec![Do::Act(Act::Undefer { issues: issues.clone() })])
        }
        Act::Duplicate { issue, of, deferred } => {
            let back = Act::Reopen { issue: issue.clone(), of: of.clone(), deferred: *deferred };
            (titled(words::duplicating, std::slice::from_ref(issue)), vec![Do::Act(back)])
        }
        Act::Mode { issues, .. } => {
            let mut was: Vec<(Way, Vec<String>)> = Vec::new();
            for issue in issues {
                let way = WAYS[way_of(row(issue)?)];
                match was.iter_mut().find(|(w, _)| *w == way) {
                    Some((_, same)) => same.push(issue.clone()),
                    None => was.push((way, vec![issue.clone()])),
                }
            }
            let back = was.into_iter().map(|(mode, issues)| Do::Act(Act::Mode { issues, mode })).collect();
            (titled(words::mode_of, issues), back)
        }
        _ => return None,
    };
    Some(Step { title, back, again: vec![Do::Act(act.clone())] })
}

/// Почему не вышло и, если это настройка, какая.
type Refused = (Option<&'static str>, String);

fn perform(home: &Path, project: &Path, one: Do) -> Result<(), Refused> {
    match one {
        Do::Act(act) => act::perform(home, project, act).map_err(|e| (None, crate::words::refusal(&e))),
        Do::Rules(chosen) => match bdvr_desk::auto::choose(home, project, chosen, false) {
            Ok(_) => Ok(()),
            Err(No::Refused(why)) => Err((None, why)),
            Err(No::Weakens) => Err((None, words::WEAKENS.into())),
        },
        Do::Level { accept, always } => match bdvr_desk::auto::call(home, project, accept, always) {
            Ok(None) => Ok(()),
            Ok(Some(why)) => Err((None, crate::words::uncalled(why))),
            Err(why) => Err((None, why)),
        },
        Do::Every { what, every } => files::schedule(home, project, what, every).map_err(|why| (None, why)),
        Do::File { shared, from, to } => {
            if !bdvr::prefs::weakened(home, project, shared, Some(&from), &to).is_empty() {
                return Err((None, words::WEAKENS.into()));
            }
            // Ослабление проверено строкой выше.
            #[expect(clippy::disallowed_methods)]
            let put = bdvr::prefs::put(home, project, shared, Some(&from), &to);
            put.map_err(|why| (None, format!("{why:#}")))
        }
        // Ослабить проверки можно только с согласия, а его спрашивает окно настроек.
        Do::Set { key, value, project: shared } => match files::set(home, project, key, value, shared, false) {
            Ok(_) => Ok(()),
            Err(No::Refused(why)) => Err((Some(key), why)),
            Err(No::Weakens) => Err((Some(key), words::WEAKENS.into())),
        },
    }
}

/// Отменяет последнее или, с `again`, повторяет отменённое. Отказ показывает окно `asked`, где об этом просили.
pub(crate) fn step(place: Place, again: bool, asked: AnyWindowHandle, cx: &mut App) {
    let trails = &mut cx.default_global::<Trails>().0;
    let Some(trail) = trails.get_mut(&place.project).filter(|t| !t.busy) else { return };
    let Some(step) = (if again { &mut trail.redo } else { &mut trail.undo }).pop() else { return };
    trail.busy = true;
    let turn = trail.turn;
    let doing = if again { step.again.clone() } else { step.back.clone() };
    let at = place.clone();
    let made = cx.background_spawn(async move {
        let wrote = doing.iter().any(|one| matches!(one, Do::Set { .. } | Do::File { .. }));
        // Делается всё, что можно: отказ на одной задаче не бросает остальные.
        let made: Vec<_> = doing.into_iter().map(|one| perform(&at.home, &at.project, one)).collect();
        let layers = wrote.then(|| bdvr::config::layers(&at.home, &at.project).0);
        (made.into_iter().collect::<Result<(), Refused>>(), layers)
    });
    cx.spawn(async move |cx| {
        let (made, layers) = made.await;
        cx.update(|cx| {
            // Окна настроек может не быть: выбор окна берётся из файлов здесь.
            if let Some(layers) = layers {
                crate::parts::wear(&layers, cx);
            }
            let trail = cx.default_global::<Trails>().0.entry(place.project.clone()).or_default();
            trail.busy = false;
            // Отказанное не возвращается в список: мир уже другой, и второй раз откажут так же.
            // После нового действия отменённое уже не повторить.
            if made.is_ok() && (again || trail.turn == turn) {
                if again { &mut trail.undo } else { &mut trail.redo }.push(step);
            }
            told(&place, asked, made.err(), cx);
        });
    })
    .detach();
}

/// Окна проекта перечитывают доску и файлы; отказ — под шапкой или под строкой настройки.
fn told(place: &Place, asked: AnyWindowHandle, refused: Option<Refused>, cx: &mut App) {
    for window in cx.windows() {
        let why = refused.clone().filter(|_| window == asked);
        let _ = window.update(cx, |view, _, cx| {
            let shared = match (view.clone().downcast::<Root>(), view.clone().downcast::<Popped>()) {
                (Ok(root), _) => root.read(cx).shared().clone(),
                (_, Ok(popped)) => popped.read(cx).shared().clone(),
                _ => {
                    if let Ok(settings) = view.downcast::<Settings>() {
                        settings.update(cx, |settings, cx| settings.undone(why, cx));
                    }
                    return;
                }
            };
            shared.state.update(cx, |state, cx| {
                if state.place() == Some(place) {
                    state.reread();
                    state.wrote();
                    cx.notify();
                }
                if window == asked {
                    state.refuse(why.map(|(_, why)| why), cx);
                }
            });
        });
    }
}
