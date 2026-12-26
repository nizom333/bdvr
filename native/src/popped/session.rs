//! Окно сессии: терминал экрана «Сессия» со своей шапкой и «Вернуть к списку».
use gpui::prelude::*;
use gpui::{App, Context, Entity, Window};

use super::{Popped, Windows};
use crate::app::Root;
use crate::parts::Shared;
use crate::session::{Asked, Session};
use crate::state::{Place, Room, Switch};

pub(super) fn open(shared: &Shared, window: &mut Window, cx: &mut Context<Popped>) -> Entity<Session> {
    let session = cx.new(|cx| Session::windowed(shared.clone(), cx));
    cx.subscribe_in(&session, window, |popped, _, asked, window, cx| {
        if matches!(asked, Asked::Popin) {
            popin(popped.id.clone(), popped.shared.state.read(cx).place().cloned(), cx);
            window.remove_window();
        }
    })
    .detach();
    // Экран открывают после подписки на состояние: терминал заводится по его перемене.
    shared.state.update(cx, |state, cx| {
        state.go_to(Room::Session);
        cx.notify();
    });
    session
}

/// Главное окно открывает сессию у себя; закрытое — открывается заново.
fn popin(id: String, place: Option<Place>, cx: &mut App) {
    cx.defer(move |cx| {
        if let Some(main) = cx.windows().into_iter().find_map(|w| w.downcast::<Root>()) {
            show(main, id, place, cx);
            return;
        }
        let (Some(reopen), Some(place)) = (cx.default_global::<Windows>().reopen.clone(), place) else { return };
        let opened = reopen(&place.project, cx);
        cx.spawn(async move |cx| {
            let opened = opened.await;
            cx.update(|cx| match opened {
                Ok(main) => show(main, id, None, cx),
                Err(e) => eprintln!("окно не открылось: {e:#}"),
            });
        })
        .detach();
    });
}

/// `place` — проект сессии: главное окно с другим проектом сначала переходит в него.
fn show(main: gpui::WindowHandle<Root>, id: String, place: Option<Place>, cx: &mut App) {
    let Ok(state) = main.update(cx, |root, window, _| {
        window.activate_window();
        root.shared().state.clone()
    }) else {
        return;
    };
    let shown = state.read(cx).place().map(|p| p.project.clone());
    if let Some(place) = place.filter(|p| shown.as_ref() != Some(&p.project)) {
        state.update(cx, |_, cx| cx.emit(Switch(place.project)));
    }
    // После смены проекта: она забывает выбранное.
    cx.defer(move |cx| {
        state.update(cx, |state, cx| {
            state.open_session(id);
            cx.notify();
        });
    });
}
