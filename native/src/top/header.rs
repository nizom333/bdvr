//! Заголовок: назад и вперёд, что делается, «Звать меня» и кнопки очереди.
use bdvr::list::Mark;
use bdvr::view::View;
use gpui::prelude::*;
use gpui::{App, ClickEvent, Div, FontWeight, Window, div, px};

use super::{status, words};
use crate::commands;
use crate::parts::{Button, Icon, Item, Place, Segmented, Shared, Spot, menu, tip};
use crate::state::State;
use crate::theme::{Theme, radius, size};

/// Название и подпись под ним.
pub(super) fn named(view: Option<&View>) -> (String, String) {
    let Some(view) = view else { return (words::TITLE.into(), words::READING.into()) };
    let title = match &view.progress {
        Some(progress) => progress.title.clone().unwrap_or_else(|| words::WHOLE.into()),
        None => words::QUEUE.into(),
    };
    let said = if view.reading {
        words::READING.into()
    } else if view.progress.is_none() {
        if view.running { String::new() } else { words::NO_QUEUE.into() }
    } else {
        let done = view.queue.iter().filter(|r| r.mark == Mark::Done).count();
        let mut said = words::done(done, view.queue.len());
        if status::limit(view).is_some() {
            said = words::limited(&said);
        }
        if view.running { said } else { words::stopped(&said) }
    };
    (title, said)
}

fn group(c: Theme) -> Div {
    div().flex().flex_none().p(px(1.)).rounded(px(radius::GROUP)).bg(c.tile)
}

/// Кнопка из одного значка, что меняет состояние.
fn tool(
    id: &'static str,
    shared: &Shared,
    glyph: Icon,
    name: &'static str,
    run: impl Fn(&mut State, &mut gpui::Context<State>) + 'static,
) -> Button {
    let state = shared.state.clone();
    let click = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
        state.update(cx, |state, cx| {
            run(state, cx);
            cx.notify();
        });
    };
    Button::new(id, shared, "").icon(glyph).name(name).quiet().on_click(click)
}

/// Лупа: «Найти или выполнить». Поиск по «Списку» остаётся на ⌘F.
fn find(shared: &Shared) -> Button {
    Button::new("find", shared, "").icon(Icon::Search).name(words::FIND).quiet().on_click(|_, window, cx| {
        if let Some(command) = commands::find(crate::find::COMMAND) {
            commands::start(command, window, cx);
        }
    })
}

/// Уже этого «Звать меня» рядом с названием и кнопками не помещается.
const CALL_FITS: f32 = 520.;

/// Меню «Ещё»: то, чему в заголовке не нашлось места.
fn more(shared: &Shared, chosen: usize) -> Button {
    let shared_menu = shared.clone();
    Button::new("more", shared, "").icon(Icon::More).name(words::MORE).quiet().on_click(move |e, window, cx| {
        let mut items = vec![Item::new(words::CALL_ME).disabled(true)];
        items.extend(words::CALLS.iter().enumerate().map(|(i, (_, label, _))| Item::new(*label).chosen(i == chosen)));
        let state = shared_menu.state.clone();
        let pick = move |i: usize, _: &mut Window, cx: &mut App| {
            let Some((call, ..)) = i.checked_sub(1).and_then(|i| words::CALLS.get(i)) else { return };
            state.update(cx, |state, cx| state.call(*call, cx));
        };
        menu(&shared_menu, Place::At(e.position()), items, pick, window, cx);
    })
}

fn trail(shared: &Shared, c: Theme, state: &State) -> Div {
    group(c)
        .child(tool("back", shared, Icon::Left, words::BACK, |s, _| s.back()).disabled(!state.can_back()))
        .child(tool("forward", shared, Icon::Right, words::FORWARD, |s, _| s.forward()).disabled(!state.can_forward()))
}

fn name_box(c: Theme, title: String, said: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .justify_center()
        .flex_initial()
        .min_w(px(80.))
        .h(px(34.))
        .mt(px(-2.))
        .mb(px(-4.))
        .child(
            div()
                .truncate()
                .text_size(px(size::TITLE))
                .line_height(px(19.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
        .child(
            div().truncate().text_size(px(size::SMALL)).line_height(px(size::SMALL_LINE)).text_color(c.dim).child(said),
        )
}

fn pause(shared: &Shared, state: &State) -> Option<Button> {
    state.pausable().then(|| {
        let paused = state.paused();
        let (glyph, name) = if paused { (Icon::Play, words::RESUME) } else { (Icon::Pause, words::PAUSE) };
        tool("pause", shared, glyph, name, move |s, cx| s.pause(!paused, cx))
    })
}

fn inspector(shared: &Shared) -> Button {
    tool("inspector", shared, Icon::Insp, words::INSPECTOR, |s, _| s.toggle_inspector())
}

/// Заголовок экрана, что не очередь: те же назад, вперёд и кнопки очереди.
pub(super) fn page(shared: &Shared, c: Theme, title: String, said: String, cx: &App) -> Div {
    let state = shared.state.read(cx);
    div()
        .flex()
        .items_center()
        .gap_x(px(10.))
        .child(trail(shared, c, state))
        .child(name_box(c, title, said))
        .child(group(c).ml_auto().children(pause(shared, state)).child(marked_find(shared)).child(inspector(shared)))
}

/// `under` — переключатель второй строкой: в ряд с названием он не помещается.
pub(super) fn screen(
    shared: &Shared,
    c: Theme,
    title: String,
    said: String,
    middle: Segmented,
    under: bool,
    cx: &App,
) -> Div {
    let state = shared.state.read(cx);
    let (beside, below) = if under { (None, Some(middle)) } else { (Some(middle), None) };
    let row = div()
        .flex()
        .items_center()
        .gap_x(px(10.))
        .child(trail(shared, c, state))
        .child(name_box(c, title, said).mr(px(14.)))
        .children(beside)
        .child(group(c).ml_auto().children(pause(shared, state)).child(marked_find(shared)));
    div().flex().flex_col().gap(px(10.)).child(row).children(below.map(|middle| div().flex().child(middle)))
}

/// Назначенный запуск вместо подписи; щелчок открывает его экран начала.
fn begins(shared: &Shared, c: Theme, view: &View) -> Option<impl IntoElement> {
    let plan = view.begins.as_ref()?;
    let (target, at) = (plan.target.clone(), plan.at?);
    let state = shared.state.clone();
    let said = div().id("begins").cursor_pointer().hover(|s| s.text_color(c.ink)).child(words::begins(at.as_second()));
    Some(said.on_click(move |_, _, cx| {
        state.update(cx, |state, cx| {
            state.start_of(target.clone());
            cx.notify();
        });
    }))
}

/// `room` — ширина середины окна; `panel` — есть ли на экране инспектор, который кнопка прячет.
pub(super) fn row(shared: &Shared, c: Theme, room: f32, panel: bool, cx: &App) -> Div {
    let state = shared.state.read(cx);
    let view = state.view();
    let (title, said) = named(view);
    let trail = trail(shared, c, state);
    let name = match view.and_then(|v| begins(shared, c, v)) {
        Some(begins) => name_box(c, title, begins.into_any_element()),
        None => name_box(c, title, said.into_any_element()),
    };
    let asked = view
        .filter(|v| v.progress.is_some())
        .map(|_| words::CALLS.iter().position(|(call, ..)| *call == state.called()).unwrap_or(1));
    let call = asked.filter(|_| room >= CALL_FITS).map(|chosen| {
        let to = shared.state.clone();
        let mut segments = Segmented::new("call", shared, chosen);
        for (_, label, bars) in words::CALLS {
            segments = segments.choice(label, None).bars(bars);
        }
        let segments = segments.on_pick(move |i, _, cx| to.update(cx, |state, cx| state.call(words::CALLS[i].0, cx)));
        // В узкой середине подпись уходит в подсказку, чтобы кнопки не занимали три ряда.
        let label = (room >= 640.).then(|| div().text_color(c.dim).child(words::CALL_ME));
        let marked = shared.places.mark(Spot::Call);
        let call = div()
            .id("call-me")
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .children(label)
            .child(segments)
            .child(marked);
        let call = match room >= 640. {
            true => call.into_any_element(),
            false => tip::hint(call, &shared.tip, vec![words::CALL_ME.into()]).into_any_element(),
        };
        div().flex_none().ml_auto().child(call)
    });
    let pause = pause(shared, state);
    let panel = panel.then(|| inspector(shared));
    let extra = asked.filter(|_| room < CALL_FITS).map(|chosen| more(shared, chosen));
    div()
        .flex()
        .items_center()
        .gap_x(px(10.))
        .child(trail)
        .child(name)
        .children(call)
        .child(group(c).ml_auto().children(extra).children(pause).child(marked_find(shared)).children(panel))
}

fn marked_find(shared: &Shared) -> gpui::Div {
    div().relative().child(find(shared)).child(shared.places.mark(Spot::Find))
}
