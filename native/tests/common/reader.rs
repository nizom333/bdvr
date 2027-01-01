//! Окно глазами программы чтения с экрана: что на нём названо, где это стоит и куда доводит Tab.
//! Свой контекст, не `Desk`: у окна без экрана со снимками чтение с экрана не включить.
use std::sync::Arc;

use anyhow::{Context as _, Result};
use bdvr_native::app::Root;
use bdvr_native::state::{Place, Room};
use gpui::{
    Bounds, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, MouseButton, Pixels, PlatformInput, TestAppContext,
    TestDispatcher, VisualTestContext, WindowHandle, px, size,
};

use super::{Screen, root};

pub struct Reader {
    cx: VisualTestContext,
    window: WindowHandle<Root>,
}

/// Узел дерева доступности: кто это, как назван и где нарисован.
#[derive(Debug)]
pub struct Node {
    pub role: String,
    pub name: String,
    /// Отмечен как выбранный; `None` — выбирать здесь нечего.
    pub selected: Option<bool>,
    pub bounds: Option<Bounds<Pixels>>,
}

impl Reader {
    /// Образец `name` в окне `extent`, на том экране, который он показывает.
    pub fn open(name: &str, extent: (u32, u32)) -> Result<Self> {
        let screen = Screen::read(name)?;
        let tasks = screen.tasks.clone();
        let (kanban, reading, starts) = (screen.kanban, screen.reading, screen.starts.is_some());
        let (create, session) = (screen.create.is_some(), screen.session.clone());
        let picked = screen.first.clone().filter(|_| screen.review.is_some());
        let picked = picked.or_else(|| screen.cards.keys().next().cloned()).filter(|_| !starts);
        let mut cx = TestAppContext::build_with_text_system(
            TestDispatcher::new(0),
            None,
            Arc::new(gpui_platform_apple::AppleTextSystem::new()),
        );
        let extent = size(px(extent.0 as f32), px(extent.1 as f32));
        let window = cx.open_window(extent, |window, cx| {
            let root = root(screen, false, None, None, cx);
            window.focus(root.focus(), cx);
            root
        });
        let cx = VisualTestContext::from_window(window.into(), &cx);
        let mut reader = Self { cx, window };
        reader.cx.simulate_accessibility_activation();
        reader.settle()?;
        let room = [
            (create, Room::Create),
            (starts, Room::Start),
            (session.is_some(), Room::Session),
            (!tasks.is_empty() || kanban, Room::Tasks),
        ];
        let room = room.into_iter().find_map(|(on, room)| on.then_some(room));
        reader.update(|root, _, cx| {
            root.shared().state.clone().update(cx, |state, cx| {
                if let Some(id) = picked {
                    state.pick(id);
                }
                if let Some(room) = room {
                    state.go_to(room);
                }
                cx.notify();
            });
        })?;
        reader.settle()?;
        reader.update(|root, window, cx| {
            if session.as_deref() == Some("full") {
                root.session().update(cx, |session, cx| session.toggle_full(cx));
            }
            if !tasks.is_empty() {
                root.tasks().clone().update(cx, |part, cx| part.choose(&tasks, cx));
            }
            if kanban {
                root.tasks().clone().update(cx, |part, cx| part.lay(true, cx));
            }
            if reading {
                root.read(window, cx);
            }
        })?;
        reader.settle()?;
        Ok(reader)
    }

    fn update<R>(
        &mut self,
        change: impl FnOnce(&mut Root, &mut gpui::Window, &mut gpui::Context<Root>) -> R,
    ) -> Result<R> {
        self.window.update(&mut self.cx.cx, change)
    }

    pub fn guide(&mut self) -> Result<()> {
        self.update(|root, window, cx| root.guide_me(window, cx))?;
        self.settle()
    }

    /// Свои «Итоги» вместо образца: по ним видно, о чём просили.
    pub fn digest_by(&mut self, ready: Arc<dyn bdvr_native::state::Digester>) -> Result<()> {
        for room in [Room::Queue, Room::Digest] {
            let ready = Arc::clone(&ready);
            self.update(|root, _, cx| {
                root.shared().state.clone().update(cx, |state, cx| {
                    state.digest_by(ready);
                    state.go_to(room);
                    cx.notify();
                });
            })?;
            self.settle()?;
        }
        Ok(())
    }

    /// Своя «Уборка» вместо образца: по ней видно, о чём просили.
    pub fn clean_by(&mut self, ready: Arc<dyn bdvr_native::state::Cleaner>) -> Result<()> {
        for room in [Room::Queue, Room::Clean] {
            let ready = Arc::clone(&ready);
            self.update(|root, _, cx| {
                root.shared().state.clone().update(cx, |state, cx| {
                    state.clean_by(ready);
                    state.go_to(room);
                    cx.notify();
                });
            })?;
            self.settle()?;
        }
        Ok(())
    }

    /// «Автоматика» проекта на настоящем диске вместо образца.
    pub fn automate_by(&mut self, source: Arc<dyn bdvr_native::state::Automation>, place: Place) -> Result<()> {
        self.update(|root, _, cx| {
            root.shared().state.clone().update(cx, |state, cx| {
                state.moved(std::sync::mpsc::channel().0, place);
                state.automate_by(source);
                state.go_to(Room::Auto);
                cx.notify();
            });
        })?;
        self.settle()
    }

    fn settle(&mut self) -> Result<()> {
        for _ in 0..4 {
            self.cx.run_until_parked();
            self.cx.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            });
            // Лист изменений растёт по часам.
            self.cx.executor().advance_clock(std::time::Duration::from_millis(200));
        }
        Ok(())
    }

    fn tree(&mut self) -> Result<serde_json::Value> {
        let json = self.cx.update(|window, _| window.debug_a11y_tree_json()).context("чтение с экрана не включено")?;
        Ok(serde_json::from_str(&json)?)
    }

    /// Всё названное на экране.
    pub fn nodes(&mut self) -> Result<Vec<Node>> {
        let tree = self.tree()?;
        let nodes = tree["nodes"].as_object().context("нет узлов")?.values().filter_map(|node| {
            let name = node["aria"]["label"].as_str()?.to_owned();
            Some((node["aria"]["role"].as_str()?.to_owned(), name, node["aria"]["selected"].as_bool()))
        });
        let nodes: Vec<_> = nodes.collect();
        let at = |(role, name, selected): (String, String, Option<bool>)| {
            let bounds = self.cx.debug_bounds(name.clone().leak());
            Node { role, name, selected, bounds }
        };
        Ok(nodes.into_iter().map(at).collect())
    }

    /// Нажимает клавишу и отпускает: кнопка под клавиатурой срабатывает на отпускании.
    pub fn press(&mut self, stroke: &'static str) -> Result<()> {
        let stroke = Keystroke::parse(stroke)?;
        self.cx.update(|window, cx| {
            let down = KeyDownEvent { keystroke: stroke.clone(), is_held: false, prefer_character_input: false };
            window.dispatch_event(PlatformInput::KeyDown(down), cx);
            window.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke: stroke }), cx);
        });
        self.settle()
    }

    /// Ведёт мышь с нажатой левой кнопкой по названным местам и отпускает на последнем.
    pub fn drag(&mut self, path: &[&str]) -> Result<()> {
        let nodes = self.nodes()?;
        let at = |name: &&str| {
            let node = nodes.iter().find(|n| n.name == *name).and_then(|n| n.bounds);
            node.map(|b| b.center()).with_context(|| format!("не видно «{name}»"))
        };
        let path = path.iter().map(at).collect::<Result<Vec<_>>>()?;
        let (first, last) = (*path.first().context("пустой путь")?, *path.last().context("пустой путь")?);
        let none = Modifiers::default();
        self.cx.simulate_mouse_down(first, MouseButton::Left, none);
        self.settle()?;
        for to in path {
            self.cx.simulate_mouse_move(to, MouseButton::Left, none);
            self.settle()?;
        }
        self.cx.simulate_mouse_up(last, MouseButton::Left, none);
        self.settle()
    }

    /// Набирает в поле с фокусом.
    pub fn type_text(&mut self, text: &str) -> Result<()> {
        self.cx.simulate_input(text);
        self.settle()
    }

    /// Жмёт Tab и называет то, куда он привёл.
    pub fn tab(&mut self) -> Result<Option<String>> {
        self.keys("tab")
    }

    /// То же с другим нажатием.
    pub fn keys(&mut self, stroke: &str) -> Result<Option<String>> {
        self.cx.simulate_keystrokes(stroke);
        self.settle()?;
        self.focused()
    }

    /// Как названо то, что под клавиатурой.
    pub fn focused(&mut self) -> Result<Option<String>> {
        let tree = self.tree()?;
        let focused = tree["gpui_focus"].as_str().map(str::to_owned);
        Ok(focused.and_then(|id| tree["nodes"][&id]["aria"]["label"].as_str().map(str::to_owned)))
    }
}
