//! Правый щелчок по строке: что можно этой задаче.
use bdvr::list::Mark;
use bdvr::view::Row;
use bdvr_desk::act::Act;
use gpui::{App, Context, Pixels, Point, Window};

use super::{Picked, Tasks, chosen, words};
use crate::parts::{Icon, Item, Place, menu};

pub(super) fn open(tasks: &mut Tasks, row: &Row, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Tasks>) {
    // Щелчок по невыбранной строке выбирает её, по выбранной — выбор не трогает.
    if !tasks.picked.holds(&row.id) {
        tasks.picked = Picked::only(&row.id);
        tasks.picked_anew(cx);
    }
    let open = row.mark != Mark::Done;
    let mut items = vec![
        Item::new(words::FIRST_ONE).icon(Icon::First).disabled(!open),
        Item::new(words::DEFER).icon(Icon::Later).disabled(!row.defer),
        Item::new(words::RETRY).icon(Icon::Back).disabled(row.retry.is_none()),
        Item::new(words::COPY).icon(Icon::Copy).disabled(row.session.is_none()),
    ];
    let now = chosen::way_of(row);
    for (n, (glyph, name)) in chosen::ways().into_iter().enumerate() {
        let item = Item::new(name).icon(glyph).disabled(!open).chosen(open && n == now);
        items.push(if n == 0 { item.line() } else { item });
    }
    let (state, id, session, retry) = (tasks.shared.state.clone(), row.id.clone(), row.session.clone(), row.retry);
    let pick = move |i: usize, _: &mut Window, cx: &mut App| {
        let issues = vec![id.clone()];
        state.update(cx, |state, cx| match (i, session.clone(), retry) {
            (0, ..) => state.ask(Act::First { issues }, cx),
            (1, ..) => state.ask(Act::Defer { issues }, cx),
            (2, _, Some(since)) => state.ask(Act::Retry { issue: id.clone(), since }, cx),
            (3, Some(session), _) => state.copy_session(session, cx),
            (way, ..) => {
                if let Some(mode) = way.checked_sub(4).and_then(|n| chosen::WAYS.get(n)) {
                    state.ask(Act::Mode { issues, mode: *mode }, cx);
                }
            }
        });
    };
    menu(&tasks.shared, Place::At(at), items, pick, window, cx);
}
