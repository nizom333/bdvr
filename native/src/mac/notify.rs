//! Уведомления: о каждом вопросе один раз, с кнопками готовых ответов.
//! Пока их показывает окно, замок `notify::take_over` просит очередь о том же не говорить.
use std::collections::HashSet;
use std::fs::File;
use std::sync::mpsc;

use block2::RcBlock;
use gpui::{App, AppContext as _, SharedString, SystemNotification, SystemNotificationAction};
use jiff::Timestamp;
use objc2::runtime::Bool;
use objc2_foundation::{NSBundle, NSError};
use objc2_user_notifications::{UNAuthorizationOptions, UNUserNotificationCenter};

use super::menu::{Call, Deed};
use super::{Life, act, notice};
use crate::app::Root;
use crate::popped::Popped;
use crate::state::Room;

/// Что показать или убрать.
pub enum Tell {
    Show(Call),
    Drop(String),
}

/// Показывает система; вне собранной программы GPUI не делает ничего.
pub(super) fn tell(what: Tell, cx: &mut App) {
    match what {
        Tell::Show(call) => {
            let button = |(at, label): (usize, String)| SystemNotificationAction {
                id: at.to_string().into(),
                label: label.into(),
            };
            cx.show_system_notification(SystemNotification {
                tag: call.tag().into(),
                title: call.title.into(),
                body: call.body.into(),
                actions: call.answers.into_iter().enumerate().map(button).collect(),
            });
        }
        Tell::Drop(tag) => cx.dismiss_system_notification(&tag).detach(),
    }
}

/// Можно ли показывать; `None` — программа не собрана, и спросить не у кого.
/// В первый раз система спрашивает человека, и ответ приходит, когда он ответит; потом — сразу.
pub(super) fn allowed() -> Option<bool> {
    // Без bdvr.app вокруг центр уведомлений роняет программу.
    NSBundle::mainBundle().bundleIdentifier()?;
    let (say, answer) = mpsc::channel();
    let heard = RcBlock::new(move |granted: Bool, _: *mut NSError| {
        let _ = say.send(granted.as_bool());
    });
    let what = UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound;
    UNUserNotificationCenter::currentNotificationCenter()
        .requestAuthorizationWithOptions_completionHandler(what, &heard);
    answer.recv().ok()
}

/// Что уже сказано и кто сейчас говорит.
#[derive(Default)]
pub(super) struct Calls {
    /// Показанное или увиденное.
    said: HashSet<String>,
    /// Висящие уведомления.
    up: HashSet<String>,
    /// Пока замок наш, очередь молчит; с какой секунды.
    ours: Option<(File, i64)>,
    asking: bool,
    /// Нажатое до того, как прочитались проекты: нажатие могло само запустить программу.
    early: Option<Vec<Deed>>,
}

impl Calls {
    pub(super) fn new() -> Self {
        Self { early: Some(Vec::new()), ..Self::default() }
    }
}

/// Нажали уведомление или его кнопку.
pub fn pressed(tag: &str, button: Option<&str>, cx: &mut App) {
    let Some(deed) = Call::pressed(tag, button) else { return };
    let calls = &mut cx.global_mut::<Life>().calls;
    calls.up.remove(tag);
    match &mut calls.early {
        Some(early) => early.push(deed),
        None => act(deed, cx),
    }
}

pub(super) fn listen(cx: &App) {
    cx.on_system_notification_response(|response, cx| {
        let (tag, button): (SharedString, Option<SharedString>) = (response.tag, response.action_id);
        // Система зовёт мимо цикла GPUI, как и при щелчке по значку в Dock.
        cx.spawn(async move |cx| cx.update(|cx| pressed(&tag, button.as_deref(), cx))).detach();
    });
}

/// Проекты стали другими: решает, кого звать.
pub(super) fn look(cx: &mut App) {
    let life = cx.global_mut::<Life>();
    for deed in life.calls.early.take().unwrap_or_default() {
        act(deed, cx);
    }
    call(cx);
    let life = cx.global_mut::<Life>();
    if !life.tray.queued() || std::mem::replace(&mut life.calls.asking, true) {
        return;
    }
    let (allowed, home, held) = (life.allowed.clone(), life.home.clone(), life.calls.ours.is_some());
    // Разрешение могли забрать в любой миг, поэтому спрашивается каждый раз; ответ известен и приходит сразу.
    let asked = cx.background_spawn(async move {
        let allowed = allowed();
        let lock = if allowed == Some(true) && !held { bdvr::notify::take_over(&home).ok() } else { None };
        (allowed, lock)
    });
    cx.spawn(async move |cx| {
        let (allowed, lock) = asked.await;
        cx.update(|cx| {
            let life = cx.global_mut::<Life>();
            life.calls.asking = false;
            match (allowed, lock) {
                (Some(true), Some(lock)) => life.calls.ours = Some((lock, Timestamp::now().as_second())),
                (Some(true), None) => {}
                _ => life.calls.ours = None,
            }
            if allowed == Some(false) && !life.tray.calls().is_empty() {
                notice::once(&notice::MUTED, life.home.clone(), cx);
            }
            call(cx);
        });
    })
    .detach();
}

/// Зовёт о новом и убирает то, на что уже ответили.
fn call(cx: &mut App) {
    let life = cx.global_mut::<Life>();
    let calls = life.tray.calls();
    let waits: HashSet<_> = calls.iter().map(Call::tag).collect();
    let gone: Vec<_> = life.calls.up.iter().filter(|tag| !waits.contains(*tag)).cloned().collect();
    life.calls.up.retain(|tag| waits.contains(tag));
    let mut tells: Vec<_> = gone.into_iter().map(Tell::Drop).collect();
    if let Some(since) = life.calls.ours.as_ref().map(|(_, since)| *since) {
        for call in calls {
            let tag = call.tag();
            // Спросившее раньше, чем мы взяли замок, уже назвала очередь.
            let late = call.since.as_second() < since;
            let seen = !late && before_eyes(&call, cx);
            let known = &mut cx.global_mut::<Life>().calls;
            if known.said.insert(tag.clone()) && !late && !seen {
                known.up.insert(tag);
                tells.push(Tell::Show(call));
            }
        }
    }
    let Some(mut tell) = cx.global_mut::<Life>().tell.take() else { return };
    tells.into_iter().for_each(|what| tell(what, cx));
    cx.global_mut::<Life>().tell = Some(tell);
}

/// Вопрос уже перед человеком: активно окно, где открыта эта задача.
fn before_eyes(call: &Call, cx: &mut App) -> bool {
    cx.windows().into_iter().any(|window| {
        let seen = window.update(cx, |view, window, cx| {
            if !window.is_window_active() {
                return false;
            }
            let of = |state: &crate::state::State| state.place().is_some_and(|p| p.project == call.project);
            if let Ok(root) = view.clone().downcast::<Root>() {
                let root = root.read(cx);
                let (layout, state) = (root.layout(), root.shared().state.read(cx));
                let shown = layout.inspector > 0. || layout.over;
                // Показ пути и другой момент времени рисуют задачу не такой: вопроса на экране нет.
                let real = state.tour().is_none() && state.seeing().is_none();
                return shown
                    && real
                    && of(state)
                    && state.room() == Room::Queue
                    && state.picked() == Some(&call.issue);
            }
            let Ok(popped) = view.downcast::<Popped>() else { return false };
            let popped = popped.read(cx);
            popped.issue() == call.issue && of(popped.shared().state.read(cx))
        });
        seen.unwrap_or(false)
    })
}
