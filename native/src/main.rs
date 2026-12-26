//! Проба окна bdvr на GPUI: «Схема», список, карточка и шкала на живых данных. Только смотрит, ничего не меняет.
mod digits;
mod draw;
#[path = "../../window/src/feed.rs"]
#[allow(dead_code)]
mod feed;
mod scheme;
mod stage;
mod theme;
mod timeline;
mod words;

use std::cell::Cell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::Instant;

use bdvr::list::Mark;
use bdvr::view::{Card, Row, State, View};
use gpui::prelude::*;
use gpui::{
    App, Bounds, Context, Div, FocusHandle, FontWeight, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, PinchEvent, Pixels, QuitMode, ScrollEvent, SharedString, Stateful, TaskExt, TitlebarOptions, Window,
    WindowBounds, WindowOptions, canvas, div, point, px, size,
};
use jiff::Timestamp;

use scheme::{Key, Look, Point, Tone};
use stage::{Notes, Stage};
use theme::Theme;
use timeline::Timeline;

/// Сдвиг, после которого нажатие считается перетаскиванием.
const DRAG: f32 = 4.;

#[derive(Clone, Copy, PartialEq)]
enum Hold {
    Stage { slide: bool },
    Time,
}

struct Grip {
    what: Hold,
    from: Point,
    last: Point,
    moved: bool,
}

/// Замер: столько кадров схема вращается сама, потом программа печатает итог и выходит.
struct Bench {
    left: u32,
    paint: Vec<f32>,
    gaps: Vec<f32>,
}

struct Root {
    view: Option<View>,
    picked: Option<String>,
    /// Прочитанные карточки: открытая раньше видна сразу.
    cards: HashMap<String, Card>,
    stage: Stage,
    timeline: Timeline,
    notes: Rc<Notes>,
    grip: Option<Grip>,
    hidden: bool,
    wake: Option<Sender<feed::Wake>>,
    stage_at: Rc<Cell<Bounds<Pixels>>>,
    time_at: Rc<Cell<Bounds<Pixels>>>,
    last: Option<Instant>,
    focus: FocusHandle,
    bench: Option<Bench>,
    copies: usize,
    _alive: Arc<()>,
}

fn local(at: gpui::Point<Pixels>, area: Bounds<Pixels>) -> Point {
    (f32::from(at.x - area.origin.x), f32::from(at.y - area.origin.y))
}

fn extent(area: Bounds<Pixels>) -> (Point, Point) {
    ((area.origin.x.into(), area.origin.y.into()), (area.size.width.into(), area.size.height.into()))
}

impl Root {
    fn show(&mut self, mut view: View, cx: &mut Context<Self>) {
        for i in 1..self.copies {
            let more: Vec<Row> = view.queue.iter().filter(|r| !r.id.contains('#')).cloned().collect();
            view.queue.extend(more.into_iter().map(|r| Row { id: format!("{}#{i}", r.id), ..r }));
        }
        self.stage.show(scheme::place(&view.queue, view.road.branch.is_some()));
        self.timeline.show(&view, Timestamp::now());
        self.notes = Rc::new(notes(&view));
        if self.picked.as_ref().is_none_or(|id| !view.queue.iter().any(|r| r.id == *id)) {
            let first =
                [Mark::Yours, Mark::Works, Mark::Ready].iter().find_map(|m| view.queue.iter().find(|r| r.mark == *m));
            if let Some(id) = first.or(view.queue.first()).map(|r| r.id.clone()) {
                self.pick(id, cx);
            }
        }
        if let Some(card) = &view.card {
            self.cards.insert(card.id.clone(), card.clone());
        }
        self.view = Some(view);
        cx.notify();
    }

    fn pick(&mut self, id: String, cx: &mut Context<Self>) {
        if let Some(wake) = &self.wake {
            // Слежка кончилась вместе с окном: спрашивать уже некого.
            let _ = wake.send(feed::Wake::Look(id.clone()));
        }
        self.picked = Some(id);
        cx.notify();
    }

    fn row(&self) -> Option<&Row> {
        self.view.as_ref()?.queue.iter().find(|r| Some(&r.id) == self.picked.as_ref())
    }

    /// Соседняя задача списка.
    fn next(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some(view) = &self.view else { return };
        let now = view.queue.iter().position(|r| Some(&r.id) == self.picked.as_ref()).unwrap_or(0) as isize;
        let to = (now + by).clamp(0, view.queue.len() as isize - 1) as usize;
        if let Some(id) = view.queue.get(to).map(|r| r.id.clone()) {
            self.pick(id, cx);
        }
    }

    fn middle(&self) -> Point {
        let (_, (w, h)) = extent(self.stage_at.get());
        (w / 2., h / 2.)
    }

    fn key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let goal = self.stage.goal;
        let alt = event.keystroke.modifiers.alt;
        match event.keystroke.key.as_str() {
            "left" if alt => self.stage.goal = goal.turned(-10., 0.),
            "right" if alt => self.stage.goal = goal.turned(10., 0.),
            "up" if alt => self.stage.goal = goal.turned(0., 6.),
            "down" if alt => self.stage.goal = goal.turned(0., -6.),
            "up" => self.next(-1, cx),
            "down" => self.next(1, cx),
            "=" | "+" => self.stage.goal = goal.zoomed(1.25, self.middle()),
            "-" => self.stage.goal = goal.zoomed(0.8, self.middle()),
            "0" => self.reset(),
            _ => return,
        }
        cx.notify();
    }

    fn reset(&mut self) {
        self.stage.goal = Look::default();
        self.timeline.reset();
    }

    fn press(&mut self, event: &MouseDownEvent, what: Hold, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        if event.click_count == 2 && what == Hold::Time {
            self.timeline.reset();
        }
        if event.click_count == 2 && self.stage.hover.is_none() && what != Hold::Time {
            self.stage.goal = Look::default();
        }
        let from = (event.position.x.into(), event.position.y.into());
        self.grip = Some(Grip { what, from, last: from, moved: false });
        cx.notify();
    }

    /// Указатель над всем окном: начатое перетаскивание не теряется за краем схемы.
    fn travel(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let at: Point = (event.position.x.into(), event.position.y.into());
        if event.pressed_button.is_none() {
            self.grip = None;
        }
        let over = |area: Bounds<Pixels>| area.contains(&event.position).then(|| local(event.position, area));
        let was = (self.stage.pointer, self.timeline.pointer);
        (self.stage.pointer, self.timeline.pointer) = (over(self.stage_at.get()), over(self.time_at.get()));
        if let Some(grip) = &mut self.grip {
            let by = (at.0 - grip.last.0, at.1 - grip.last.1);
            grip.moved |= (at.0 - grip.from.0).hypot(at.1 - grip.from.1) > DRAG;
            grip.last = at;
            if grip.moved {
                match grip.what {
                    Hold::Stage { slide: true } => self.stage.goal = self.stage.goal.moved(by),
                    Hold::Stage { slide: false } => self.stage.goal = self.stage.goal.turned(by.0 * 0.16, -by.1 * 0.13),
                    Hold::Time => self.timeline.slide(by.0, extent(self.time_at.get()).1.0),
                }
            }
        } else if let Some(p) = self.stage.pointer {
            (self.stage.hover, self.stage.floor) = self.stage.find(extent(self.stage_at.get()).1, p);
        } else {
            (self.stage.hover, self.stage.floor) = (None, None);
        }
        // Над остальным окном указатель ходит без перерисовки.
        if self.grip.is_some() || was != (self.stage.pointer, self.timeline.pointer) {
            cx.notify();
        }
    }

    fn release(&mut self, event: &MouseUpEvent, cx: &mut Context<Self>) {
        let Some(grip) = self.grip.take().filter(|g| !g.moved) else { return cx.notify() };
        let hit = match grip.what {
            Hold::Stage { .. } => {
                self.stage.find(extent(self.stage_at.get()).1, local(event.position, self.stage_at.get())).0
            }
            Hold::Time => {
                let area = self.time_at.get();
                self.timeline.find(area.size.width.into(), local(event.position, area)).and_then(|b| b.task.clone())
            }
        };
        if let Some(id) = hit {
            self.pick(id, cx);
        }
    }

    fn wheel(&mut self, event: &ScrollEvent, time: bool, cx: &mut Context<Self>) {
        let by = event.delta.pixel_delta(px(20.));
        let (x, y) = (f32::from(by.x), f32::from(by.y));
        let zoom = event.modifiers.platform || event.modifiers.control;
        if time {
            let area = self.time_at.get();
            let width = area.size.width.into();
            if zoom {
                self.timeline.zoom((y / 160.).exp(), local(event.position, area).0, width)
            } else {
                self.timeline.slide(if x.abs() > y.abs() { x } else { y }, width)
            }
        } else if zoom {
            self.stage.goal = self.stage.goal.zoomed((y / 220.).exp(), local(event.position, self.stage_at.get()));
        } else {
            self.stage.goal = self.stage.goal.moved((x, y));
        }
        cx.notify();
    }

    fn pinch(&mut self, event: &PinchEvent, time: bool, cx: &mut Context<Self>) {
        let by = 1. + event.delta;
        if time {
            let area = self.time_at.get();
            self.timeline.zoom(by, local(event.position, area).0, area.size.width.into());
        } else {
            self.stage.goal = self.stage.goal.zoomed(by, local(event.position, self.stage_at.get()));
        }
        cx.notify();
    }

    /// Двигает всё к своим местам и просит ещё кадр, только пока есть что двигать.
    fn animate(&mut self, window: &mut Window, cx: &App) {
        let now = Instant::now();
        let gap = self.last.map_or(0.016, |t| (now - t).as_secs_f32());
        let still = cx.reduce_motion() || !window.is_window_active() && self.bench.is_none();
        let (_, size) = extent(self.stage_at.get());
        if let Some(bench) = &mut self.bench {
            bench.gaps.push(gap * 1000.);
            bench.left = bench.left.saturating_sub(1);
            let turn = (bench.left as f32 / 30.).sin();
            self.stage.goal = Look { yaw: scheme::YAW + turn * 25., zoom: 1.3 + turn * 0.3, ..Look::default() };
        }
        // После покоя первый шаг обычный, а не за всё время покоя.
        let moving = self.stage.step(gap.min(0.033), (size.0.max(1.), size.1.max(1.)), still)
            | self.timeline.step(gap.min(0.033), still);
        self.last = moving.then_some(now);
        if moving || self.bench.is_some() {
            window.request_animation_frame();
        }
    }

    fn measured(&mut self, paint: f32, cx: &mut App) {
        let Some(bench) = &mut self.bench else { return };
        bench.paint.push(paint);
        if bench.left > 0 {
            return;
        }
        let say = |name: &str, all: &mut Vec<f32>| {
            let mut all = all.split_off(10.min(all.len()));
            all.sort_by(f32::total_cmp);
            let at = |share: f32| all.get((all.len() as f32 * share) as usize).copied().unwrap_or(0.);
            println!(
                "{name}: обычно {:.1} мс, 99% кадров до {:.1} мс, самый долгий {:.1} мс",
                at(0.5),
                at(0.99),
                all.last().unwrap_or(&0.)
            );
        };
        println!("кубиков {}", self.stage.scene.cubes.len());
        say("между кадрами", &mut bench.gaps);
        say("расчёт кадра", &mut bench.paint);
        cx.quit();
    }
}

fn notes(view: &View) -> Notes {
    let on = |key: Key, name: String, note: &str| (key, name, note.to_owned());
    let release = view.unreleased.len();
    let mut floors = vec![
        on(Key::Task, "Ветка задачи".into(), "своя у каждой"),
        on(
            Key::Base,
            view.road.base.clone(),
            &if release > 0 {
                format!("ждут выпуска: {release}")
            } else {
                "основная ветка".into()
            },
        ),
        on(Key::Release, "Выпуск".into(), "по вашему слову"),
        on(Key::Live, "У покупателей".into(), view.version.as_ref().map_or("ещё не было", |v| v.current.as_str())),
    ];
    if let Some(branch) = &view.road.branch {
        floors.push(on(Key::Epic, branch.clone(), "готовые задачи вместе"));
    }
    let now = Timestamp::now();
    let tasks = view.queue.iter().map(|row| {
        let mut said = vec![format!("{}  {}", row.number, row.title), row.words.clone()];
        let taken: i64 =
            row.steps.iter().map(|s| s.time.secs + s.time.since.map_or(0, |t| now.duration_since(t).as_secs())).sum();
        if taken > 0 {
            said.push(format!("всего {}", words::lasted(taken)));
        }
        (row.id.clone(), said)
    });
    Notes { floors, tasks: tasks.collect() }
}

fn tone(row: &Row) -> Tone {
    match row.mark {
        Mark::Done => Tone::Done,
        Mark::Yours | Mark::Own => Tone::You,
        Mark::Works if row.program => Tone::Program,
        Mark::Works => Tone::Agent,
        _ => Tone::Wait,
    }
}

fn head(words: &'static str, c: &Theme) -> Div {
    div().pt_3().pb_1().text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(c.dim).child(words)
}

impl Root {
    fn list(&self, c: &Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let rows = self.view.iter().flat_map(|v| &v.queue).enumerate().map(|(i, row)| {
            let id = row.id.clone();
            let (back, ink) = c.cube(tone(row));
            let (hover, chosen) = (c.wash, self.picked.as_ref() == Some(&row.id));
            div()
                .id(("row", i))
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .h(px(32.))
                .px_2()
                .rounded_md()
                .when(chosen, |d| d.bg(c.select))
                .when(!chosen, |d| d.hover(move |d| d.bg(hover)))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .justify_center()
                        .items_center()
                        .size(px(21.))
                        .rounded(px(5.))
                        .bg(back)
                        .text_color(ink)
                        .text_size(px(11.))
                        .font_weight(FontWeight::BOLD)
                        .child(row.number.clone()),
                )
                .child(div().flex_1().min_w_0().truncate().child(row.title.clone()))
                .on_click(cx.listener(move |root, _, _, cx| root.pick(id.clone(), cx)))
        });
        let rows: Vec<_> = rows.collect();
        div()
            .id("list")
            .flex()
            .flex_col()
            .flex_none()
            .w(px(236.))
            .h_full()
            .gap(px(1.))
            .px_2()
            .pt(px(44.))
            .pb_2()
            .bg(c.panel)
            .overflow_y_scroll()
            .children(rows)
    }

    fn top(&self, c: &Theme) -> Div {
        let view = self.view.as_ref();
        let title = view.and_then(|v| v.progress.as_ref()?.title.clone()).unwrap_or_else(|| "bdvr".to_owned());
        let (done, all) =
            view.map_or((0, 0), |v| (v.queue.iter().filter(|r| r.mark == Mark::Done).count(), v.queue.len()));
        let share = if all == 0 { 0. } else { done as f32 / all as f32 };
        let steps = self.row().map(|row| {
            row.steps
                .iter()
                .map(|s| {
                    let (back, ink) = match s.state {
                        State::Now => (c.agent, gpui::white()),
                        State::You => (c.you, c.you_on),
                        State::Done => (c.program, c.program_on),
                        State::Ahead => (c.raised, c.dim),
                    };
                    div()
                        .flex_1()
                        .min_w_0()
                        .h(px(26.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.))
                        .bg(back)
                        .text_color(ink)
                        .text_size(px(11.5))
                        .child(div().truncate().px_1().child(words::step(Some(s.name))))
                })
                .collect::<Vec<_>>()
        });
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap_2()
            .p_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(div().min_w_0().truncate().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(div().flex_none().text_color(c.dim).child(format!("сделано {done} из {all}")))
                    .child(
                        div()
                            .flex_none()
                            .w(px(120.))
                            .h(px(5.))
                            .rounded_full()
                            .bg(c.track)
                            .child(div().h_full().w(gpui::relative(share)).rounded_full().bg(c.agent)),
                    ),
            )
            .child(div().flex().gap(px(3.)).p(px(3.)).rounded(px(9.)).bg(c.panel).children(steps.into_iter().flatten()))
    }

    fn panel(&self, c: &Theme) -> Option<Stateful<Div>> {
        let row = self.row()?;
        // Пока карточка не прочитана, видно то, что есть в строке; прежняя задача под новым названием не показывается.
        let card = self.cards.get(&row.id);
        let now = Timestamp::now();
        let (back, ink) = c.cube(tone(row));
        let fact = |name: &'static str, value: String| {
            div()
                .flex()
                .justify_between()
                .gap_3()
                .py(px(3.))
                .child(div().flex_none().text_color(c.dim).child(name))
                .child(div().min_w_0().truncate().child(value))
        };
        let steps = row.steps.iter().filter(|s| s.state != State::Ahead).map(|s| {
            let secs = s.time.secs + s.time.since.map_or(0, |t| now.duration_since(t).as_secs());
            fact(words::step(Some(s.name)), if secs > 0 { words::lasted(secs) } else { String::new() })
        });
        let ask = card.and_then(|k| k.ask.as_ref()).map(|ask| {
            div()
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .rounded(px(10.))
                .bg(c.you)
                .text_color(c.you_on)
                .child(div().text_size(px(15.)).font_weight(FontWeight::BOLD).child(ask.title.clone()))
                .when(!ask.details.is_empty(), |d| d.child(ask.details.chars().take(400).collect::<String>()))
                .children(ask.options.iter().map(|o| div().p_2().rounded(px(7.)).bg(gpui::white()).child(o.clone())))
        });
        let facts = card.map(|k| {
            div().children(k.model.clone().map(|m| fact("Модель", m))).children(
                k.tokens.map(|t| fact("Токены", format!("{} из {}", words::tokens(t.spent), words::tokens(t.cap)))),
            )
        });
        let files = card.and_then(|k| k.changes.as_ref()).filter(|x| !x.files.is_empty()).map(|x| {
            div().child(head("Изменения", c)).children(x.files.iter().take(8).map(|f| {
                let name = f.path.rsplit('/').next().unwrap_or(&f.path).to_owned();
                fact("", String::new())
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .child(div().flex_none().text_color(c.dim).child(format!("+{} −{}", f.added, f.removed)))
            }))
        });
        let feed = card.filter(|k| !k.events.is_empty()).map(|k| {
            div().child(head("Лента", c)).children(k.events.iter().map(|e| {
                div()
                    .flex()
                    .gap_2()
                    .py(px(3.))
                    .child(div().flex_none().text_color(c.dim).child(words::clock(e.at.as_second())))
                    .child(div().flex_1().min_w_0().child(e.text.clone()))
            }))
        });
        let body = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_color(c.dim)
                    .child(
                        div()
                            .px(px(7.))
                            .py(px(2.))
                            .rounded(px(5.))
                            .bg(back)
                            .text_color(ink)
                            .font_weight(FontWeight::BOLD)
                            .child(row.number.clone()),
                    )
                    .child(SharedString::from(row.id.clone())),
            )
            .child(
                div()
                    .text_size(px(16.))
                    .line_height(px(21.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(row.title.clone()),
            )
            .child(div().text_color(c.dim).child(row.words.clone()))
            .children(ask)
            .child(head("Путь", c))
            .children(steps)
            .children(facts)
            .children(files)
            .children(feed);
        Some(
            div()
                .id("panel")
                .flex_none()
                .w(px(318.))
                .h_full()
                .p_4()
                .pt(px(44.))
                .bg(c.panel)
                .overflow_y_scroll()
                .child(body),
        )
    }

    fn button(
        &self,
        id: &'static str,
        word: &'static str,
        c: &Theme,
        cx: &mut Context<Self>,
        act: impl Fn(&mut Self) + 'static,
    ) -> Stateful<Div> {
        let hover = c.panel;
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .h(px(28.))
            .min_w(px(28.))
            .px_2()
            .rounded(px(7.))
            .bg(c.raised)
            .hover(move |d| d.bg(hover))
            .occlude()
            .child(word)
            .on_click(cx.listener(move |root, _, _, cx| {
                act(root);
                cx.notify();
            }))
    }
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let started = Instant::now();
        self.animate(window, cx);
        let c = Theme::of(window.appearance());
        let wide = f32::from(window.viewport_size().width);
        let tall = f32::from(window.viewport_size().height);
        let entity = cx.entity();
        let (stage_at, time_at) = (Rc::clone(&self.stage_at), Rc::clone(&self.time_at));
        let (one, two, three) = (entity.clone(), entity.clone(), entity);
        let scheme = canvas(
            move |area, window, _| {
                // Первый кадр ещё не знал размера схемы.
                if stage_at.replace(area) != area {
                    window.request_animation_frame();
                }
            },
            move |area, _, window, cx| {
                let root = one.read(cx);
                let (notes, picked, here) =
                    (Rc::clone(&root.notes), root.picked.clone(), root.row().and_then(scheme::here));
                let stage = root.stage.frame();
                window.with_content_mask(Some(gpui::ContentMask { bounds: area, ..Default::default() }), |window| {
                    stage.paint(extent(area), &c, picked.as_deref(), here, &notes, window, cx)
                });
            },
        );
        let time = canvas(
            move |area, _, _| time_at.set(area),
            move |area, _, window, cx| {
                let root = two.read(cx);
                let (notes, picked, line) = (Rc::clone(&root.notes), root.picked.clone(), root.timeline.frame());
                line.paint(
                    extent(area),
                    &c,
                    picked.as_deref(),
                    &notes.tasks,
                    Timestamp::now().as_second() as f64,
                    window,
                    cx,
                );
            },
        );
        let finish = canvas(
            |_, _, _| {},
            move |_, _, _, cx| {
                let spent = started.elapsed().as_secs_f32() * 1000.;
                three.update(cx, |root, cx| root.measured(spent, cx));
            },
        );
        let dragging = self.grip.as_ref().is_some_and(|g| g.moved);
        let pointing = self.stage.hover.is_some();
        let controls = div()
            .absolute()
            .left_3()
            .bottom_3()
            .flex()
            .gap_1()
            .child(self.button("left", "↺", &c, cx, |r| r.stage.goal = r.stage.goal.turned(-12., 0.)))
            .child(self.button("right", "↻", &c, cx, |r| r.stage.goal = r.stage.goal.turned(12., 0.)))
            .child(self.button("less", "−", &c, cx, |r| r.stage.goal = r.stage.goal.zoomed(0.75, r.middle())))
            .child(self.button("more", "+", &c, cx, |r| r.stage.goal = r.stage.goal.zoomed(1.33, r.middle())))
            .child(self.button("all", "Показать всё", &c, cx, Root::reset));
        let stage = div()
            .id("stage")
            .relative()
            .flex_1()
            .min_h_0()
            .mx_3()
            .rounded(px(12.))
            .bg(c.stage)
            .overflow_hidden()
            .when(dragging, |d| d.cursor_grabbing())
            .when(!dragging && pointing, |d| d.cursor_pointer())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|r, e: &MouseDownEvent, w, cx| r.press(e, Hold::Stage { slide: e.modifiers.shift }, w, cx)),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|r, e, w, cx| r.press(e, Hold::Stage { slide: true }, w, cx)),
            )
            .on_scroll(cx.listener(|r, e, _, cx| r.wheel(e, false, cx)))
            .on_pinch(cx.listener(|r, e, _, cx| r.pinch(e, false, cx)))
            .child(scheme.size_full())
            .child(controls);
        let time = div()
            .id("time")
            .flex_none()
            .h(px(self.timeline.height()))
            .mx_3()
            .mt_4()
            .mb_2()
            .on_mouse_down(MouseButton::Left, cx.listener(|r, e, w, cx| r.press(e, Hold::Time, w, cx)))
            .on_scroll(cx.listener(|r, e, _, cx| r.wheel(e, true, cx)))
            .on_pinch(cx.listener(|r, e, _, cx| r.pinch(e, true, cx)))
            .child(time.size_full());
        div()
            .size_full()
            .flex()
            .bg(c.page)
            .text_color(c.text)
            .text_size(px(13.))
            .font_family(".SystemUIFont")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|r, e, _, cx| r.key(e, cx)))
            .on_mouse_move(cx.listener(|r, e, _, cx| r.travel(e, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|r, e, _, cx| r.release(e, cx)))
            .on_mouse_up(MouseButton::Middle, cx.listener(|r, e, _, cx| r.release(e, cx)))
            .when(wide >= 1000., |d| d.child(self.list(&c, cx)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .when(wide < 1000., |d| d.pt(px(28.)))
                    .child(self.top(&c))
                    .child(stage)
                    .when(tall >= 560., |d| d.child(time)),
            )
            .when(wide >= 760. && !self.hidden, |d| d.children(self.panel(&c)))
            .child(finish.absolute().size_0())
    }
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let number = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)?.parse::<usize>().ok());
    let project =
        args.first().filter(|a| !a.starts_with("--")).map_or_else(std::env::current_dir, |a| Ok(PathBuf::from(a)))?;
    let home = std::env::home_dir().ok_or_else(|| anyhow::anyhow!("не нашлась домашняя папка"))?;
    let frames = number("--bench");
    let copies = number("--copies").unwrap_or(1);
    let extent = (number("--width").unwrap_or(1440) as f32, number("--height").unwrap_or(900) as f32);
    let (send, views) = std::sync::mpsc::channel::<View>();
    let alive = Arc::new(());
    let sources = feed::Sources::default();
    let (wake, _) = feed::follow(
        &sources,
        &home,
        &project,
        &alive,
        || true,
        move |view| {
            let _ = send.send(view);
        },
    )?;
    gpui_platform::application().with_quit_mode(QuitMode::LastWindowClosed).run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(extent.0), px(extent.1)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(720.), px(520.))),
            titlebar: Some(TitlebarOptions {
                title: Some("bdvr — проба GPUI".into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(14.), px(14.))),
            }),
            ..Default::default()
        };
        cx.open_window(options, move |window, cx| {
            let root = cx.new(|cx| Root {
                view: None,
                picked: None,
                cards: HashMap::new(),
                stage: Stage::new(),
                timeline: Timeline::default(),
                notes: Rc::new(Notes { floors: Vec::new(), tasks: HashMap::new() }),
                grip: None,
                hidden: false,
                wake: Some(wake),
                stage_at: Rc::default(),
                time_at: Rc::default(),
                last: None,
                focus: cx.focus_handle(),
                bench: frames.map(|n| Bench { left: n as u32, paint: Vec::new(), gaps: Vec::new() }),
                copies,
                _alive: alive,
            });
            let focus = root.read(cx).focus.clone();
            window.focus(&focus, cx);
            let shown = root.downgrade();
            // Ждёт снимков свой поток: главный просыпается, только когда есть что показать.
            let views = Arc::new(std::sync::Mutex::new(views));
            cx.spawn(async move |cx| {
                loop {
                    let views = Arc::clone(&views);
                    let next = cx.background_executor().spawn(async move { views.lock().ok()?.recv().ok() }).await;
                    let Some(view) = next else { break };
                    if shown.update(cx, |root, cx| root.show(view, cx)).is_err() {
                        break;
                    }
                }
            })
            .detach();
            root
        })
        .detach_and_log_err(cx);
        cx.activate(true);
    });
    Ok(())
}
