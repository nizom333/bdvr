//! Окно сессии: терминал экрана «Сессия» со своей шапкой и «Вернуть к списку».
use gpui::prelude::*;
use gpui::{App, Context, Entity, Window};

use super::Popped;
use crate::parts::Shared;
use crate::session::{Asked, Session};
use crate::state::{Place, Room, State};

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
    let show = move |state: &mut State| {
        state.see(None);
        state.open_session(id);
    };
    super::front(place.map(|p| p.project), show, cx);
}
