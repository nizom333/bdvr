//! Кадр окна: сколько места кому достаётся, и плитки, что едут между видами поверх всех.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyView, Context, Div, KeyUpEvent, MouseDownEvent, StyleRefinement, Window, canvas, div, px};

use super::{Layout, Root};
use crate::bar;
use crate::inspector;
use crate::parts::{Card as Ghost, Part, Spot, tone_of};
use crate::session::Asked;
use crate::state::{Pane, Room};
use crate::theme::size;

impl Root {
    /// Переключение вида и новый снимок: задачи едут оттуда, где их видели.
    fn turn(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let still = self.shared.motion.still(window, cx);
        let state = self.shared.state.read(cx);
        let cards = || {
            let rows = state.view().map(|v| v.queue.as_slice()).unwrap_or_default();
            rows.iter().map(|r| (r.id.clone(), Ghost { number: r.number.clone().into(), tone: tone_of(r) })).collect()
        };
        self.shared.flow.turn(state.pane(), state.shot(), cards, still, cx.background_executor().now());
    }

    /// Курсор в поле доски или «Задач», пропавшем, пока их читают: его оставляют там, поле вернётся.
    fn waits(&self, window: &Window, cx: &Context<Self>) -> bool {
        let state = self.shared.state.read(cx);
        let Some(focused) = window.focused(cx) else { return false };
        if state.view().is_some_and(|v| !v.reading) {
            return false;
        }
        match state.room() {
            Room::Queue => state.pane() == Pane::Kanban && self.kanban.read(cx).waits(&focused, cx),
            Room::Tasks => self.rooms.tasks.read(cx).waits(&focused, cx),
            _ => false,
        }
    }

    /// Ждать больше нечего: если поле так и не нарисовано, клавиши — окну. Потерю фокуса GPUI
    /// называет один раз, поэтому это проверяется здесь.
    fn end_wait(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.waiting || self.waits(window, cx) {
            return;
        }
        self.waiting = false;
        let (shared, focus) = (self.shared.clone(), self.focus.clone());
        // После кадра: в нём поле могло вернуться.
        window.defer(cx, move |window, cx| {
            if !focus.contains_focused(window, cx) {
                window.focus(&shared.keys_to(&focus, cx), cx);
            }
        });
    }

    /// Середина, чьё место запоминается.
    fn framed(&self, middle: AnyView) -> Div {
        let at = Rc::clone(&self.middle);
        let seen = canvas(move |area, _, _| at.set(area), |_, _, _, _| {}).absolute().top_0().left_0().size_full();
        let marked = self.shared.places.mark(Spot::Middle);
        div().relative().flex_1().min_h_0().mx(px(14.)).child(middle).child(seen).child(marked)
    }

    /// Плитки в пути поверх всех частей.
    fn flights(&self, window: &Window) -> impl IntoElement {
        let (flow, c) = (self.shared.flow.clone(), self.shared.theme(window));
        let paint = move |_, _, window: &mut Window, cx: &mut gpui::App| {
            flow.paint(&c, window, cx);
            if flow.moving() && window.is_window_active() {
                window.request_animation_frame();
            }
        };
        canvas(|_, _, _| {}, paint).absolute().top_0().left_0().size_full()
    }
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::commands::watch(window, cx);
        if self.watch.is_none() {
            // Курсор остался в ненарисованном (поле, кнопка, закрытый терминал): клавиши — открытому
            // листу или меню, иначе строке, что вернётся после чтения, иначе окну.
            cx.on_focus_lost(window, |root, window, cx| {
                root.waiting = !root.shared.popups.read(cx).is_open() && root.waits(window, cx);
                if !root.waiting {
                    window.focus(&root.shared.keys_to(&root.focus, cx), cx);
                }
            })
            .detach();
            self.watch = Some(cx.observe_window_activation(window, |root: &mut Self, window, cx| {
                if !window.is_window_active() {
                    root.timeline.update(cx, |part, cx| part.rest(cx));
                }
                cx.notify();
            }));
            // Лист «Изменения» открывает инспектор: ему нужно окно, а при сборке корня его ещё нет.
            cx.subscribe_in(self.rooms.session(), window, |root, _, asked, window, cx| {
                let &Asked::Changes(from) = asked else { return };
                root.inspector.update(cx, |part, cx| part.open_read(None, from, window, cx));
            })
            .detach();
        }
        let guiding = self.guide.read(cx).is_open();
        self.shared.places.turn();
        let c = self.shared.theme(window);
        let wide = f32::from(window.viewport_size().width);
        let tall = f32::from(window.viewport_size().height);
        let fixed = |width: f32| StyleRefinement::default().flex_none().w(px(width)).h_full();
        let side = self.panel(wide, cx);
        let tight = !self.inspector.read(cx).fits(wide, side);
        if self.shared.state.update(cx, |state, _| state.squeeze(tight)) {
            cx.notify();
        }
        self.turn(window, cx);
        self.end_wait(window, cx);
        let still = self.shared.motion.still(window, cx);
        let at = self.shared.state.read(cx).room();
        let veil = self.entry.cover(at, still, &c, window, cx);
        let state = self.shared.state.read(cx);
        let (at, empty, subject, over) = (state.room(), state.empty(), state.inspectable(), state.inspector_over());
        let queue = at == Room::Queue;
        // У очереди отказ стоит в шапке.
        let refused = state.refused().filter(|_| !queue).map(str::to_owned);
        let refused = refused.map(|why| crate::top::refusal(&why, &self.shared, c).flex_none().px(px(14.)).pb_2());
        let access = self.access.read(cx).due().then(|| AnyView::from(self.access.clone()));
        let middle = self.rooms.of(at).or(access).unwrap_or_else(|| match state.pane() {
            _ if empty => AnyView::from(self.empty.clone()),
            Pane::Scheme => AnyView::from(self.scheme.clone()),
            Pane::Kanban => AnyView::from(self.kanban.clone()),
            Pane::List => AnyView::from(self.list.clone()),
        });
        // «Задачи» сами рисуют и правую колонку, и свои поля: инспектор очереди здесь не о том.
        let tasks = at == Room::Tasks;
        let session = at == Room::Session;
        // Форма новой задачи тоже во всю середину, со своей колонкой.
        let bare = tasks || session || matches!(at, Room::Create | Room::Digest | Room::Clean | Room::Auto);
        // Терминал во весь экран убирает и панель слева.
        let side = if session && self.rooms.session().read(cx).full() { 0. } else { side };
        // Одна выбранная в «Задачах» открывается в инспекторе.
        let one = tasks && subject && self.rooms.tasks.read(cx).single() == state.picked();
        let bare = bare && !one;
        let over = over && !bare;
        let room = if subject && !bare { self.inspector.read(cx).room(wide, side) } else { 0. };
        // Колонка показа стоит, даже когда инспектор спрятан; тесно — поверх середины.
        let toured = state.tour().is_some();
        let column = self.inspector.read(cx).width();
        let room = match toured {
            true if self.inspector.read(cx).fits(wide, side) => column,
            true => 0.,
            false => room,
        };
        let over = if toured { room == 0. } else { over };
        let panel = match toured {
            true => AnyView::from(self.tour.clone()),
            false => AnyView::from(self.inspector.clone()),
        };
        if tasks {
            let hidden = tight || self.shared.state.read(cx).inspector_hidden();
            let column = if hidden || one { 0. } else { self.inspector.read(cx).width() };
            self.rooms.tasks.update(cx, |tasks, _| tasks.fit(column));
        }
        let narrow = queue && wide < inspector::WIDE && room == 0.;
        let strip = narrow.then(|| bar::bar(&self.shared, c, cx)).flatten();
        // Выбранной в узком окне встать не к чему: поля вокруг «Задач» только сдвинули бы список.
        let own = bare || tasks && room == 0.;
        // У середины по 14 точек полей с каждой стороны.
        let free = wide - side - room - 28.;
        self.layout = Layout { side, middle: free + 28., inspector: room, over, bar: strip.is_some() };
        self.top.update(cx, |top, _| top.fit(free));
        self.list.update(cx, |list, _| list.fit(free));
        self.rooms.fit(free, cx);
        let taken = if strip.is_some() { bar::HIGH } else { 0. };
        let below = self.timeline.update(cx, |part, _| part.fit(tall - taken));
        let below = if queue && !empty { below } else { 0. };
        let line = div().relative().flex_none().h(px(below)).mx(px(14.)).child(self.timeline.clone());
        let line = line.child(self.shared.places.mark(Spot::Timeline));
        // Обход спрашивает места у каждого кадра, а запомненная часть их не называет.
        let kept = move |part: AnyView, width: f32| match guiding {
            true => div().flex_none().w(px(width)).h_full().child(part).into_any_element(),
            false => part.cached(fixed(width)).into_any_element(),
        };
        let column_of = |width: f32, part: AnyView| {
            let marked = self.shared.places.mark(Spot::Inspector);
            div().relative().flex_none().w(px(width)).h_full().child(kept(part, width)).child(marked)
        };
        let alpha = self.shared.flow.view_alpha(cx.background_executor().now());
        let above = over.then(|| {
            let over = column_of(column, panel.clone());
            div().absolute().top_0().bottom_0().right_0().w(px(column)).bg(c.win).occlude().child(over)
        });
        div()
            .size_full()
            .relative()
            .flex()
            .bg(c.win)
            .text_color(c.ink)
            .text_size(px(size::FONT))
            .font_family(".SystemUIFont")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|r, e, window, cx| r.key(e, window, cx)))
            .on_key_up(cx.listener(|r, e: &KeyUpEvent, _, cx| {
                r.scheme.update(cx, |part, cx| part.released(&e.keystroke, cx));
            }))
            // Нажатое мимо шкалы под пущенным временем ничего не делает: только возвращает настоящее.
            .capture_any_mouse_down(cx.listener(|r, e: &MouseDownEvent, _, cx| {
                if r.shared.state.read(cx).seeing().is_some() && !r.timeline.read(cx).holds(e.position) {
                    r.present(cx);
                    cx.stop_propagation();
                }
            }))
            .on_any_mouse_down(cx.listener(|r, _, window, cx| {
                window.focus(&r.focus, cx);
                r.shared.tip.update(cx, |tip, cx| tip.dismiss(cx));
            }))
            .when(side > 0., |d| d.child(kept(self.side.clone().into(), side)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    // Другой экран рисует свой верх сам.
                    .when(queue, |d| d.child(self.top.clone()))
                    .children(refused)
                    .child(self.framed(middle).when(own, |d| d.mx_0()).opacity(alpha).children(veil))
                    .when(below > 0., |d| d.child(line))
                    .children(strip),
            )
            .when(room > 0., |d| d.child(column_of(room, panel)))
            .children(above)
            .child(self.flights(window))
            .when(guiding, |d| d.child(div().absolute().top_0().left_0().size_full().child(self.guide.clone())))
            .child(self.shared.popups.clone())
            .child(self.shared.tip.clone())
    }
}
