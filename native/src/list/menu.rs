//! Правый щелчок по строке: что с задачей можно сделать, говорит сама строка снимка.
use bdvr::view::Row;
use bdvr_desk::act::Act;
use gpui::{App, Pixels, Point, Window};

use super::words;
use crate::parts::{Icon, Item, Place, Shared, menu};
use crate::popped::Kind;

pub(super) fn open(shared: &Shared, row: &Row, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let items = vec![
        Item::new(words::COPY).icon(Icon::Copy).disabled(row.session.is_none()),
        Item::new(words::RETRY).icon(Icon::Back).disabled(row.retry.is_none()).line(),
        Item::new(words::DEFER).icon(Icon::Later).disabled(!row.defer),
        Item::new(crate::words::POPOUT).icon(Icon::Win).line(),
    ];
    let (state, id, session, retry) = (shared.state.clone(), row.id.clone(), row.session.clone(), row.retry);
    let pick = move |i: usize, _: &mut Window, cx: &mut App| {
        state.update(cx, |state, cx| match (i, session.clone(), retry) {
            (0, Some(session), _) => state.copy_session(session, cx),
            (1, _, Some(since)) => state.ask(Act::Retry { issue: id.clone(), since }, cx),
            (2, ..) => state.ask(Act::Defer { issues: vec![id.clone()] }, cx),
            (3, ..) => state.popout(&id, Kind::Task, cx),
            _ => {}
        });
    };
    menu(shared, Place::At(at), items, pick, window, cx);
}
