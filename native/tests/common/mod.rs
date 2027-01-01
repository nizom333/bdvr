//! Окно без экрана: данные макета из native/demo, настоящие шрифты, мышь и клавиши. Общее для тестов и снимков.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context as _, Result, ensure};
use bdvr::board::Board;
use bdvr::check::Fix;
use bdvr::compose::{Alike, Draft, Part, Proposal};
use bdvr::forest::Target;
use bdvr::store::Store;
use bdvr::tasks::{Door, Kind};
use bdvr::view::{Card, Start, View};
use bdvr_desk::act::Refusal;
use bdvr_desk::create::{Check, Form};
use bdvr_desk::diff;
use bdvr_native::app::{Layout, Live, Options, Root};
use bdvr_native::create;
use bdvr_native::list::List;
use bdvr_native::parts::{Shared, reach};
use bdvr_native::popped::{self, Popped};
use bdvr_native::scheme::Scheme;
use bdvr_native::session::{Session, Source};
use bdvr_native::state::{Diffs, Foretell, Pane, Place, Room};
use bdvr_native::tasks::Tasks;
use bdvr_native::timeline::Timeline;
use gpui::prelude::*;
use gpui::{
    HeadlessAppContext, KeyDownEvent, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PlatformInput, Window, WindowHandle, point, px, size,
};
use gpui::{KeyUpEvent, PinchEvent, ScrollDelta, ScrollEvent, TouchPhase};
use image::RgbaImage;
use jiff::Timestamp;

/// Экран макета: `window/ui/demo/shop.ts`, выгруженный в JSON.
#[derive(serde::Deserialize)]
pub struct Screen {
    #[serde(skip)]
    name: String,
    pub view: View,
    pub cards: BTreeMap<String, Card>,
    /// Образец без меню и рабочего стола вокруг.
    #[serde(default)]
    pub bare: bool,
    /// Что на образце выбрано в «Задачах»: такой экран открывают сразу там.
    #[serde(default)]
    pub tasks: Vec<String>,
    /// Чей путь показывают и на каком шаге.
    #[serde(skip)]
    pub tour: Option<(String, usize)>,
    /// Ответ «Начать» о будущей очереди: её считает ядро, а у макета он готовый.
    #[serde(default)]
    pub ahead: Option<serde_json::Value>,
    /// Образец «Начать»: что на нём начинают.
    #[serde(default)]
    pub starts: Option<serde_json::Value>,
    /// Образец тёмный.
    #[serde(default)]
    pub dark: bool,
    /// Выбранное на образце «Начать» время запуска.
    #[serde(default)]
    pub at: Option<jiff::Timestamp>,
    /// Чью карточку образец «Начать» показывает.
    #[serde(default)]
    pub picked: Option<String>,
    /// Изменения, строки файлов и чей это лист: git у макета нет.
    #[serde(default)]
    pub review: Option<serde_json::Value>,
    #[serde(default)]
    pub lines: Option<serde_json::Value>,
    #[serde(default)]
    pub first: Option<String>,
    /// Образец «Сессия»: рядом со списком (`split`) или во весь экран (`full`).
    #[serde(default)]
    pub session: Option<String>,
    /// Чью задачу образец показывает отдельным окном; `task` — окно задачи, а не сессии.
    #[serde(default)]
    pub popped: Option<String>,
    #[serde(default)]
    pub task: bool,
    /// Образец снят с открытым листом.
    #[serde(default)]
    pub reading: bool,
    /// Образец «Итогов».
    #[serde(default)]
    pub digest: Option<digest::Shot>,
    /// Образец «Уборки»: такой экран открывают сразу там.
    #[serde(default)]
    pub clean: Option<clean::Shot>,
    /// Образец «Автоматики»: что выбрано и прогноз готовые.
    #[serde(default)]
    pub auto: Option<auto::Shot>,
    /// «Задачи» на образце открыты досками.
    #[serde(default)]
    pub kanban: bool,
    /// Что проверка нашла в задачах макета.
    #[serde(default)]
    pub fixes: Vec<Fix>,
    /// Образец «Новой задачи»: черновик и то, что о нём отвечает программа.
    #[serde(default)]
    pub create: Option<serde_json::Value>,
}

/// Изменения макета вместо git.
struct Changes {
    review: serde_json::Value,
    lines: serde_json::Value,
}

impl Diffs for Changes {
    fn review(&self, _: &str) -> Result<diff::Review, String> {
        let text = |v: &serde_json::Value| v.as_str().map(str::to_owned);
        let number = |v: &serde_json::Value| u32::try_from(v.as_u64().unwrap_or(0)).unwrap_or(0);
        let files = self.review["files"].as_array().expect("файлы макета");
        let files = files.iter().map(|f| {
            let place = f["place"].as_object().map(|p| diff::Mark {
                rule: match p["rule"].as_str() {
                    Some("risky") => diff::Rule::Risky,
                    Some("high") => diff::Rule::High,
                    _ => diff::Rule::Advised,
                },
                why: text(&p["why"]),
                lines: text(&p["lines"]),
            });
            diff::File {
                path: text(&f["path"]).unwrap_or_default(),
                kind: match f["kind"].as_str() {
                    Some("new") => diff::Kind::New,
                    Some("deleted") => diff::Kind::Deleted,
                    Some("binary") => diff::Kind::Binary,
                    _ => diff::Kind::Changed,
                },
                added: number(&f["added"]),
                removed: number(&f["removed"]),
                place,
                read: f["read"].as_bool().unwrap_or(false),
                key: text(&f["key"]).unwrap_or_default(),
            }
        });
        let tip = text(&self.review["tip"]).unwrap_or_default();
        Ok(diff::Review { files: files.collect(), tip, editor: Some("PhpStorm") })
    }

    fn lines(&self, _: &str, path: &str) -> Result<diff::Lines, String> {
        let rows = self.lines[path].as_array().map(Vec::as_slice).unwrap_or_default();
        let number = |v: &serde_json::Value| v.as_u64().and_then(|n| u32::try_from(n).ok());
        let lines = rows.iter().map(|l| diff::Line {
            old: number(&l["old"]),
            new: number(&l["new"]),
            sign: l["sign"].as_str().and_then(|s| s.chars().next()).unwrap_or(' '),
            text: l["text"].as_str().unwrap_or_default().to_owned(),
        });
        let tip = self.review["tip"].as_str().unwrap_or_default().to_owned();
        Ok(diff::Lines { lines: lines.collect(), cut: false, tip })
    }
}

/// «Начать» на готовых данных макета.
pub struct Ready(pub serde_json::Value, pub Vec<Fix>, pub serde_json::Value);

impl Ready {
    /// Заготовленный ответ из образца; `None` — в образце его нет.
    fn asked<T: serde::de::DeserializeOwned>(&self, key: &str) -> Option<T> {
        let found = self.2.get(key).filter(|v| !v.is_null())?;
        Some(serde_json::from_value(found.clone()).expect(key))
    }
}

impl Foretell for Ready {
    fn start(&self, _: &Target, _: Option<Timestamp>) -> Option<Start> {
        if self.0.is_null() {
            return None;
        }
        let mut ahead = self.0.clone();
        // В выгрузке макета у будущей очереди нет ленты событий.
        if let Some(view) = ahead["view"].as_object_mut() {
            view.entry("events").or_insert_with(|| serde_json::Value::Array(Vec::new()));
        }
        Some(serde_json::from_value(ahead).expect("ahead макета"))
    }

    fn propose(&self, _: &str) -> Result<Vec<String>, Refusal> {
        Ok(vec!["Подсказки после второй буквы, не больше 8".into()])
    }

    fn fixes(&self) -> Result<Vec<Fix>, Refusal> {
        Ok(self.1.clone())
    }

    fn form(&self) -> Form {
        self.asked("form").unwrap_or(Form { log: None, epics: Vec::new() })
    }

    fn check(&self, draft: &Draft) -> Check {
        let alike: Option<Alike> = self.asked("alike");
        Check { alike: alike.filter(|a| a.title == draft.title), soon: self.asked("soon") }
    }

    fn draft(&self, _: &Draft) -> Result<Proposal, Refusal> {
        self.asked("proposal").ok_or(Refusal::EmptyTitle)
    }

    fn slice(&self, _: &Draft) -> Result<Vec<Part>, Refusal> {
        self.asked("parts").ok_or(Refusal::EmptyTitle)
    }
}

impl Screen {
    pub fn read(name: &str) -> Result<Self> {
        // Своих данных у образца окна без очереди нет: это «Main», где очередь кончилась.
        if name == "Empty" {
            return Ok(Self::read("Main")?.idle(name));
        }
        // Под поиском на образце тот же «Список»: своих данных у него нет.
        // Показ пути идёт по той же очереди: задача 6 на шаге «Готов к выпуску».
        if name == "Tour" {
            return Ok(Self { name: name.into(), tour: Some(("shop-pay.6".into(), 6)), ..Self::read("Main")? });
        }
        if name == "Guide" {
            return Ok(Self { name: name.into(), ..Self::read("Main")? });
        }
        if name == "Find" {
            return Ok(Self { name: name.into(), ..Self::read("Line")? });
        }
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("demo").join(format!("{name}.json"));
        let text = std::fs::read_to_string(&file).with_context(|| format!("нет данных экрана {name}"))?;
        let screen: Self = serde_json::from_str(&text).with_context(|| format!("данные экрана {name}"))?;
        Ok(Self { name: name.into(), ..screen })
    }

    /// То же без очереди: задачи и эпики впереди остаются, начинать их некому.
    fn idle(mut self, name: &str) -> Self {
        let view = &mut self.view;
        (view.running, view.progress, view.land, view.forecast, view.card) = (false, None, None, None, None);
        view.queue.clear();
        view.now.clear();
        view.places.clear();
        view.asked.clear();
        view.next.iter_mut().for_each(|next| next.start = None);
        self.cards.clear();
        Self { name: name.into(), ..self }
    }
}

/// Окно с данными макета: общее для снимков и для чтения с экрана.
fn root(screen: Screen, dark: bool, live: Option<Live>, memory: Option<PathBuf>, cx: &mut gpui::Context<Root>) -> Root {
    // Часы макета — 14:21, у «Остановилась» 14:30.
    let clock = if screen.name == "Stopped" { "2026-12-24T14:30:00+05" } else { "2026-12-24T14:21:00+05" };
    let clock: Timestamp = clock.parse().expect("часы макета");
    // Вид в снимке очереди не пишется: образцы доски и списка названы по виду.
    let pane = match screen.name.as_str() {
        "Kanban" => Pane::Kanban,
        "Line" | "Find" => Pane::List,
        _ => Pane::Scheme,
    };
    let options = Options { copies: 1, clock: Some(clock), dark: Some(dark), memory, ..Default::default() };
    let own = live.as_ref().is_some_and(|live| live.source.is_some());
    // У проекта с git изменения настоящие.
    let drawn = live.is_none();
    let mut root = Root::new(live, options, cx);
    if !own && (screen.ahead.is_some() || screen.create.is_some() || !screen.fixes.is_empty()) {
        let ready = Ready(screen.ahead.unwrap_or_default(), screen.fixes, screen.create.unwrap_or_default());
        root.shared().state.clone().update(cx, |state, _| state.foresee_by(Arc::new(ready)));
    }
    if let Some(review) = screen.review.filter(|_| drawn) {
        let changes = Changes { review, lines: screen.lines.unwrap_or_default() };
        root.shared().state.clone().update(cx, |state, _| state.read_by(Arc::new(changes)));
    }
    screen.cards.into_values().for_each(|card| root.know(card, cx));
    root.show(screen.view, cx);
    root.shared().state.clone().update(cx, |state, _| state.open(pane));
    if let Some(shot) = screen.digest {
        root.shared().state.clone().update(cx, |state, cx| {
            state.digest_by(Arc::new(digest::Ready::new(shot)));
            state.go_to(Room::Digest);
            cx.notify();
        });
    }
    if let Some(shot) = screen.clean {
        root.shared().state.clone().update(cx, |state, cx| {
            state.clean_by(Arc::new(clean::Ready::new(shot)));
            state.go_to(Room::Clean);
            cx.notify();
        });
    }
    if let Some(shot) = screen.auto {
        root.shared().state.clone().update(cx, |state, cx| {
            state.show_auto_tab(shot.tab);
            state.automate_by(Arc::new(auto::Ready::new(shot)));
            state.go_to(Room::Auto);
            cx.notify();
        });
    }
    root
}

pub mod auto;
pub mod clean;
pub mod digest;
pub mod reader;
pub mod settings;
pub mod tty;

/// Открытое окно, которого на экране нет.
pub struct Desk {
    cx: HeadlessAppContext,
    window: WindowHandle<Root>,
    /// Что было в каждом нарисованном кадре: сколько он рисовался, как разделено окно и где середина.
    pub frames: Vec<Frame>,
}

#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub took: std::time::Duration,
    pub layout: Layout,
    pub middle: gpui::Bounds<gpui::Pixels>,
}

impl Desk {
    pub fn open(screen: Screen, dark: bool, extent: (u32, u32)) -> Result<Self> {
        Self::open_with(screen, dark, extent, None, None)
    }

    /// То же с очередью проекта и с файлом, где помнится ширина панели.
    pub fn open_with(
        screen: Screen,
        dark: bool,
        extent: (u32, u32),
        live: Option<Live>,
        memory: Option<std::path::PathBuf>,
    ) -> Result<Self> {
        let mut cx = HeadlessAppContext::with_platform(
            Arc::new(gpui_platform_apple::AppleTextSystem::new()),
            Arc::new(()),
            gpui_platform::current_headless_renderer,
        );
        let window = cx.open_window(size(px(extent.0 as f32), px(extent.1 as f32)), |window, cx| {
            let root = cx.new(|cx| root(screen, dark, live, memory, cx));
            let focus = root.read(cx).focus().clone();
            window.focus(&focus, cx);
            root
        })?;
        cx.simulate_window_scale_factor_change(window.into(), 1.);
        let mut desk = Self { cx, window, frames: Vec::new() };
        desk.settle()?;
        Ok(desk)
    }

    /// Рисует, пока всё не встанет: первый кадр узнаёт размеры, второй по ним рисует.
    pub fn settle(&mut self) -> Result<()> {
        for _ in 0..3 {
            self.cx.run_until_parked();
            self.draw_popped()?;
            // Главное окно могли закрыть: отдельные живут без него.
            let window = self.window;
            if !self.cx.update(|cx| cx.windows().contains(&window.into())) {
                continue;
            }
            let took = self.cx.update_window(window.into(), |_, window, cx| {
                window.refresh();
                let started = std::time::Instant::now();
                window.draw(cx).clear(cx);
                started.elapsed()
            })?;
            let (layout, middle) =
                self.cx.update(|cx| window.update(cx, |root, _, _| (root.layout(), root.middle())))?;
            self.frames.push(Frame { took, layout, middle });
        }
        Ok(())
    }

    fn draw_popped(&mut self) -> Result<()> {
        for window in self.cx.update(|cx| popped::windows(cx)) {
            // Масштаб главного: иначе терминал узнает один размер, а на снимке будет другой.
            self.cx.simulate_window_scale_factor_change(window.into(), 1.);
            self.cx.update_window(window.into(), |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            })?;
        }
        Ok(())
    }

    /// Снимок отдельного окна.
    pub fn picture_of(&mut self, window: WindowHandle<Popped>) -> Result<RgbaImage> {
        self.settle()?;
        self.cx.capture_screenshot(window.into())
    }

    /// Закрывает главное окно, как красная кнопка.
    pub fn close(&mut self) -> Result<()> {
        self.cx.update_window(self.window.into(), |_, window, _| window.remove_window())?;
        self.settle()
    }

    /// Человек потянул окно за угол.
    pub fn resize(&mut self, extent: (u32, u32)) -> Result<()> {
        let window = self.window.into();
        self.cx.update_window(window, |_, window, _| window.resize(size(px(extent.0 as f32), px(extent.1 as f32))))?;
        self.cx.simulate_window_scale_factor_change(window, 1.);
        self.settle()
    }

    pub fn layout(&self) -> Layout {
        self.frames.last().map(|f| f.layout).unwrap_or_default()
    }

    /// Центр задачи там, где открытый вид её нарисовал.
    pub fn spot(&mut self, id: &str) -> Result<Option<(f32, f32)>> {
        let flow = self.shared()?.flow;
        Ok(flow.spot(id).map(|at| (at.center().x.into(), at.center().y.into())))
    }

    /// Открывает вид так, как щелчок по переключателю: без клавиш, значит с движением.
    pub fn open_pane(&mut self, pane: Pane) -> Result<()> {
        let state = self.shared()?.state;
        self.cx.update(|cx| {
            state.update(cx, |state, cx| {
                state.open(pane);
                cx.notify();
            })
        });
        self.settle()
    }

    pub fn window(&self) -> WindowHandle<Root> {
        self.window
    }

    pub fn picture(&mut self) -> Result<RgbaImage> {
        self.cx.capture_screenshot(self.window.into())
    }

    pub fn update<R>(&mut self, change: impl FnOnce(&mut gpui::App) -> R) -> R {
        self.cx.update(change)
    }

    pub fn shared(&mut self) -> Result<Shared> {
        let window = self.window;
        self.cx.update(|cx| window.update(cx, |root, _, _| root.shared().clone()))
    }

    pub fn picked(&mut self) -> Result<Option<String>> {
        let state = self.shared()?.state;
        Ok(self.cx.update(|cx| state.read(cx).picked().map(str::to_owned)))
    }

    /// Строки подсказки, что сейчас на экране.
    pub fn tip(&mut self) -> Result<Option<Vec<String>>> {
        let tip = self.shared()?.tip;
        Ok(self.cx.update(|cx| tip.read(cx).shown().map(|l| l.iter().map(ToString::to_string).collect())))
    }

    /// Проходит время часов окна.
    pub fn wait(&mut self, millis: u64) -> Result<()> {
        self.cx.advance_clock(std::time::Duration::from_millis(millis));
        self.settle()
    }

    fn send(&mut self, event: PlatformInput) -> Result<()> {
        self.cx.update_window(self.window.into(), |_, window, cx| {
            window.dispatch_event(event, cx);
        })?;
        self.settle()
    }

    /// Нажатие одной кнопки без отпускания — так открывают меню.
    pub fn press(&mut self, button: MouseButton, at: (f32, f32)) -> Result<()> {
        let position = point(px(at.0), px(at.1));
        self.send(PlatformInput::MouseDown(MouseDownEvent { button, position, click_count: 1, ..Default::default() }))?;
        self.send(PlatformInput::MouseUp(MouseUpEvent { button, position, click_count: 1, ..Default::default() }))
    }

    pub fn point_at(&mut self, x: f32, y: f32) -> Result<()> {
        self.send(PlatformInput::MouseMove(MouseMoveEvent { position: point(px(x), px(y)), ..Default::default() }))
    }

    /// Щелчок с клавишами.
    pub fn click_with(&mut self, modifiers: Modifiers, x: f32, y: f32) -> Result<()> {
        let (button, position) = (MouseButton::Left, point(px(x), px(y)));
        self.point_at(x, y)?;
        self.send(PlatformInput::MouseDown(MouseDownEvent {
            button,
            position,
            modifiers,
            click_count: 1,
            ..Default::default()
        }))?;
        self.send(PlatformInput::MouseUp(MouseUpEvent { button, position, modifiers, click_count: 1 }))
    }

    /// Щелчок, после которого фоновой работе ещё не дали идти: видно, что поручение в пути.
    pub fn click_held(&mut self, x: f32, y: f32) -> Result<()> {
        self.point_at(x, y)?;
        let (button, position) = (MouseButton::Left, point(px(x), px(y)));
        let down = PlatformInput::MouseDown(MouseDownEvent { button, position, click_count: 1, ..Default::default() });
        let up = PlatformInput::MouseUp(MouseUpEvent { button, position, click_count: 1, ..Default::default() });
        self.cx.update_window(self.window.into(), |_, window, cx| {
            window.dispatch_event(down, cx);
            window.dispatch_event(up, cx);
        })?;
        Ok(())
    }

    /// Откуда брать терминалы: на «Сессию» окно не переходит.
    pub fn serve(&mut self, source: impl Source + 'static) -> Result<()> {
        // Кадры идут из настоящего потока псевдотерминала: часы теста его не ждут.
        self.cx.allow_parking();
        let state = self.shared()?.state;
        self.cx.update(|cx| state.update(cx, |state, _| state.terminals_by(Arc::new(source))));
        Ok(())
    }

    /// Открывает «Сессию» выбранной задачи, где вместо `claude attach` — `source`.
    pub fn sit(&mut self, source: impl Source + 'static, full: bool) -> Result<()> {
        // Кадры идут из настоящего потока псевдотерминала: часы теста его не ждут.
        self.cx.allow_parking();
        let window = self.window;
        self.cx.update(|cx| {
            window.update(cx, |root, _, cx| {
                root.shared().state.clone().update(cx, |state, cx| {
                    state.terminals_by(Arc::new(source));
                    state.go_to(Room::Session);
                    cx.notify();
                });
                // Сразу, пока терминал не открыт: скрипт под новую ширину не перерисуется.
                if full {
                    root.session().update(cx, |session, cx| session.toggle_full(cx));
                }
            })
        })?;
        self.settle()
    }

    pub fn session<R>(&mut self, read: impl FnOnce(&Session, &gpui::App) -> R) -> Result<R> {
        let window = self.window;
        self.cx.update(|cx| window.update(cx, |root, _, cx| read(root.session().read(cx), cx)))
    }

    /// Строки открытого терминала; пусто — терминала нет.
    pub fn screen(&mut self) -> Result<String> {
        self.session(|s, cx| s.terminal().map_or_else(String::new, |t| t.read(cx).text().join("\n")))
    }

    /// Ждёт настоящую программу: рисует, пока не сбудется.
    pub fn until(&mut self, what: &str, mut done: impl FnMut(&mut Self) -> Result<bool>) -> Result<()> {
        for _ in 0..500 {
            self.settle()?;
            if done(self)? {
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        anyhow::bail!("не дождались: {what}; на экране:\n{}", self.screen()?)
    }

    pub fn shows(&mut self, text: &str) -> Result<()> {
        self.until(text, |desk| Ok(desk.screen()?.contains(text)))
    }

    /// Открывает «Задачи» и выбирает в них.
    pub fn choose(&mut self, ids: &[String]) -> Result<()> {
        let window = self.window;
        self.cx.update(|cx| {
            window.update(cx, |root, _, cx| {
                root.shared().state.clone().update(cx, |state, cx| {
                    state.go_to(Room::Tasks);
                    cx.notify();
                });
                root.tasks().clone().update(cx, |tasks, cx| tasks.choose(ids, cx));
            })
        })?;
        self.settle()
    }

    /// «Задачи» досками.
    pub fn boards(&mut self) -> Result<()> {
        let window = self.window;
        self.cx.update(|cx| {
            window.update(cx, |root, _, cx| {
                root.shared().state.clone().update(cx, |state, cx| {
                    state.go_to(Room::Tasks);
                    cx.notify();
                });
                root.tasks().clone().update(cx, |tasks, cx| tasks.lay(true, cx));
            })
        })?;
        self.settle()
    }

    pub fn tasks<R>(&mut self, read: impl FnOnce(&Tasks, &gpui::App) -> R) -> Result<R> {
        let window = self.window;
        self.cx.update(|cx| window.update(cx, |root, _, cx| read(root.tasks().read(cx), cx)))
    }

    pub fn click(&mut self, x: f32, y: f32) -> Result<()> {
        let position = point(px(x), px(y));
        self.point_at(x, y)?;
        let button = MouseButton::Left;
        self.send(PlatformInput::MouseDown(MouseDownEvent { button, position, click_count: 1, ..Default::default() }))?;
        self.send(PlatformInput::MouseUp(MouseUpEvent { button, position, click_count: 1, ..Default::default() }))
    }

    /// Ширина, что панель слева заняла у окна, с полем.
    pub fn panel(&mut self, wide: f32) -> Result<f32> {
        let window = self.window;
        self.cx.update(|cx| window.update(cx, |root, _, cx| root.panel(wide, cx)))
    }

    /// Набирает в поле с фокусом.
    pub fn type_text(&mut self, text: &str) -> Result<()> {
        for letter in text.chars() {
            let keystroke = Keystroke { key: letter.into(), key_char: Some(letter.into()), ..Default::default() };
            self.cx.update_window(self.window.into(), |_, window, cx| {
                window.dispatch_keystroke(keystroke, cx);
            })?;
            self.settle()?;
        }
        Ok(())
    }

    /// Клавиша в другом окне программы.
    pub fn key_in(&mut self, window: gpui::AnyWindowHandle, name: &str) -> Result<()> {
        let keystroke = Keystroke::parse(name.to_owned().leak())?;
        let down = KeyDownEvent { keystroke, is_held: false, prefer_character_input: false };
        self.cx.update_window(window, |_, window, cx| window.dispatch_event(PlatformInput::KeyDown(down), cx))?;
        self.cx.run_until_parked();
        Ok(())
    }

    /// `name` — как в настройках клавиш: `cmd-n`, `escape`.
    pub fn key(&mut self, name: &str) -> Result<()> {
        let keystroke = Keystroke::parse(name.to_owned().leak())?;
        self.send(PlatformInput::KeyDown(KeyDownEvent { keystroke, is_held: false, prefer_character_input: false }))
    }
}

impl Desk {
    /// Окно впереди остальных: без этого в нём ничего не движется.
    pub fn activate(&mut self) -> Result<()> {
        // Тесту нужно только окно впереди.
        #[expect(clippy::disallowed_methods)]
        self.cx.update_window(self.window.into(), |_, window, _| window.activate_window())?;
        self.settle()
    }

    /// Открывает «Новую задачу» с тем, что уже набрано на образце.
    pub fn new_task(&mut self, typed: &serde_json::Value) -> Result<()> {
        let window = self.window;
        let text = |key: &str| typed[key].as_str().unwrap_or_default().to_owned();
        let (title, details) = (text("title"), text("details"));
        let kind = match typed["kind"].as_str() {
            Some("bug") => create::Kind::Bug,
            Some("big") => create::Kind::Big,
            _ => create::Kind::Task,
        };
        let state = self.shared()?.state;
        self.cx.update(|cx| {
            state.update(cx, |state, cx| {
                state.new_task();
                cx.notify();
            })
        });
        self.settle()?;
        self.cx.update(|cx| {
            window.update(cx, |root, _, cx| {
                root.create().clone().update(cx, |form, cx| {
                    form.kind(kind, cx);
                    let (name, about) = (form.draft().title.clone(), form.draft().details.clone());
                    name.update(cx, |field, cx| field.set_text(title, cx));
                    about.update(cx, |field, cx| field.set_text(details, cx));
                })
            })
        })?;
        // Прогноз спрашивают, когда набор затих.
        self.wait(400)?;
        if typed["urgent"].as_bool() == Some(true) {
            let (x, y) = self.spot("urgent")?.context("у бага нет «Срочно»")?;
            self.click(x, y)?;
            self.wait(400)?;
        }
        Ok(())
    }

    /// Черновик «Новой задачи».
    pub fn draft<R>(&mut self, read: impl FnOnce(&create::Draft, &gpui::App) -> R) -> Result<R> {
        let window = self.window;
        self.cx.update(|cx| {
            let root = window.read(cx)?;
            let form = root.create().clone();
            Ok(read(form.read(cx).draft(), cx))
        })
    }

    pub fn scheme<R>(&mut self, read: impl FnOnce(&Scheme) -> R) -> Result<R> {
        let window = self.window;
        self.cx.update(|cx| window.update(cx, |root, _, cx| read(root.scheme().read(cx))))
    }

    pub fn timeline<R>(&mut self, read: impl FnOnce(&Timeline, &gpui::App) -> R) -> Result<R> {
        let window = self.window;
        self.cx.update(|cx| window.update(cx, |root, _, cx| read(root.timeline().read(cx), cx)))
    }

    /// Сколько шкала берёт у окна такой высоты и сколько в ней дорожек.
    pub fn fit(&mut self, tall: f32) -> Result<(f32, usize)> {
        let window = self.window;
        self.cx.update(|cx| {
            window
                .update(cx, |root, _, cx| root.timeline().clone().update(cx, |line, _| (line.fit(tall), line.lanes())))
        })
    }

    pub fn list<R>(&mut self, read: impl FnOnce(&List, &gpui::App) -> R) -> Result<R> {
        let window = self.window;
        self.cx.update(|cx| window.update(cx, |root, _, cx| read(root.list().read(cx), cx)))
    }

    /// Открывает «Где что находится» так, как пункт меню «Справка».
    pub fn guide(&mut self) -> Result<()> {
        let window = self.window;
        self.cx.update(|cx| window.update(cx, |root, window, cx| root.guide_me(window, cx)))?;
        self.settle()
    }

    pub fn guided(&mut self) -> Result<Option<(bdvr_native::parts::Spot, Vec<bdvr_native::parts::Spot>)>> {
        let window = self.window;
        self.cx.update(|cx| window.update(cx, |root, _, cx| root.guided(cx)))
    }

    /// Открывает лист изменений выбранного так, как кнопка «Изменения».
    pub fn read(&mut self) -> Result<()> {
        let window = self.window;
        self.cx.update(|cx| window.update(cx, |root, window, cx| root.read(window, cx)))?;
        // Лист растёт, а строки читаются в фоне.
        self.settle()?;
        self.wait(400)
    }

    /// Пришла свежая карточка задачи.
    pub fn know(&mut self, card: Card) -> Result<()> {
        let window = self.window;
        self.cx.update(|cx| window.update(cx, |root, _, cx| root.know(card, cx)))?;
        self.settle()
    }

    pub fn show(&mut self, view: View) -> Result<()> {
        let window = self.window;
        self.cx.update(|cx| window.update(cx, |root, _, cx| root.show(view, cx)))?;
        self.settle()
    }

    /// Перетаскивание от точки на `by`.
    pub fn drag(&mut self, button: MouseButton, from: (f32, f32), by: (f32, f32)) -> Result<()> {
        let start = point(px(from.0), px(from.1));
        let end = point(px(from.0 + by.0), px(from.1 + by.1));
        self.point_at(from.0, from.1)?;
        self.send(PlatformInput::MouseDown(MouseDownEvent {
            button,
            position: start,
            click_count: 1,
            ..Default::default()
        }))?;
        let moved = MouseMoveEvent { position: end, pressed_button: Some(button), ..Default::default() };
        self.send(PlatformInput::MouseMove(moved))?;
        self.send(PlatformInput::MouseUp(MouseUpEvent { button, position: end, click_count: 1, ..Default::default() }))
    }

    pub fn double_click(&mut self, x: f32, y: f32) -> Result<()> {
        let (button, position) = (MouseButton::Left, point(px(x), px(y)));
        self.point_at(x, y)?;
        self.send(PlatformInput::MouseDown(MouseDownEvent { button, position, click_count: 2, ..Default::default() }))?;
        self.send(PlatformInput::MouseUp(MouseUpEvent { button, position, click_count: 2, ..Default::default() }))
    }

    /// Колесо на `by` точек у точки; `command` — с ⌘.
    pub fn scroll(&mut self, at: (f32, f32), by: (f32, f32), command: bool) -> Result<()> {
        let modifiers = Modifiers { platform: command, ..Default::default() };
        let delta = ScrollDelta::Pixels(point(px(by.0), px(by.1)));
        let position = point(px(at.0), px(at.1));
        self.send(PlatformInput::Scroll(ScrollEvent { position, delta, modifiers, ..Default::default() }))
    }

    pub fn pinch(&mut self, at: (f32, f32), by: f32) -> Result<()> {
        let position = point(px(at.0), px(at.1));
        self.send(PlatformInput::Pinch(PinchEvent {
            position,
            delta: by,
            modifiers: Modifiers::default(),
            phase: TouchPhase::Moved,
        }))
    }

    pub fn key_up(&mut self, name: &str) -> Result<()> {
        let keystroke = Keystroke { key: name.into(), modifiers: Modifiers::default(), ..Default::default() };
        self.send(PlatformInput::KeyUp(KeyUpEvent { keystroke }))
    }
}

/// Настоящее хранилище задач во временной папке и тот же экран поверх него.
pub struct Real {
    pub home: PathBuf,
    pub door: Door,
    pub ids: Vec<String>,
}

impl Drop for Real {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

/// Две задачи хранилища стоят в «Нужны вы» вместо `pay.3` и `find.4`.
pub fn real(desk: &mut Desk, name: &str) -> Result<(Real, View)> {
    let home = std::env::temp_dir().join(format!("bdvr-native-tasks-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let project = home.join("shop");
    std::fs::create_dir_all(project.join(".bdvr"))?;
    std::fs::write(project.join(".bdvr/config.json"), r#"{"tasks": {"store": "own"}}"#)?;
    // Свои задачи узнают проект по папке git.
    let git = std::process::Command::new("git").args(["init", "-q"]).current_dir(&project).status()?;
    ensure!(git.success(), "git init");
    Store::create(&home.join(".config/bdvr"), &project, "shop", "Анна")?;
    // Без доски очереди поручения отказывают.
    Board::open(&home.join(".config/bdvr"), &project)?;
    let door = Door::of(&home, &project)?;
    // Хранилище beads берётся по `BEADS_DIR` из окружения: тест писал бы в чужие задачи.
    ensure!(door.kind() == Kind::Own, "хранилище не своё");
    let ids = ["Первая", "Вторая"].map(|title| door.add(&Target::Project, title, "")).into_iter();
    let ids = ids.collect::<Result<Vec<_>>>()?;
    let place = Place { home: home.clone(), project };
    let state = desk.shared()?.state;
    desk.update(|cx| {
        state.update(cx, |state, cx| {
            state.moved(std::sync::mpsc::channel().0, place);
            state.go_to(Room::Tasks);
            cx.notify();
        })
    });
    let mut view = Screen::read("Tasks")?.view;
    for (row, id) in view.sections[0].rows.iter_mut().zip(&ids) {
        row.id.clone_from(id);
        // В образце очередь идёт по строке без действий; настоящая свободная задача откладывается.
        row.defer = true;
    }
    desk.show(view.clone())?;
    Ok((Real { home, door, ids }, view))
}

/// Что угодно поверх окна: свои клавиши и внутри одна кнопка, которую можно убрать.
pub struct Over {
    pub keys: gpui::FocusHandle,
    pub button: gpui::FocusHandle,
    pub second: gpui::FocusHandle,
    pub shown: bool,
}

impl Render for Over {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        let button = |name: &'static str, focus: &gpui::FocusHandle| {
            let button = gpui::div().id(name).size(px(20.));
            reach(button, gpui::Role::Button, name, gpui::black()).track_focus(focus)
        };
        let first = self.shown.then(|| button("Первая в слое", &self.button));
        let second = self.shown.then(|| button("Вторая в слое", &self.second));
        gpui::div().size(px(100.)).track_focus(&self.keys).children(first).children(second)
    }
}

/// Открывает такое поверх чего угодно: меню и лист для стопки отличаются только местом.
pub fn over(
    shared: &Shared,
    place: bdvr_native::parts::Place,
    window: &mut Window,
    cx: &mut gpui::App,
) -> gpui::Entity<Over> {
    let over = cx.new(|cx| {
        let stop = |cx: &mut gpui::Context<Over>| cx.focus_handle().tab_stop(true);
        let (keys, button, second) = (cx.focus_handle(), stop(cx), stop(cx));
        Over { keys, button, second, shown: true }
    });
    let (view, keys) = (over.clone(), over.read(cx).keys.clone());
    shared.popups.update(cx, |popups, cx| popups.open(place, view, Some(keys), window, cx));
    over
}
