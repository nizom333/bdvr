//! Окно без экрана: данные макета из native/demo, настоящие шрифты, мышь и клавиши. Общее для тестов и снимков.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context as _, Result};
use bdvr::view::{Card, View};
use bdvr_native::app::{Options, Root};
use bdvr_native::parts::Shared;
use gpui::prelude::*;
use gpui::{
    HeadlessAppContext, KeyDownEvent, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PlatformInput, WindowHandle, point, px, size,
};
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
}

impl Screen {
    pub fn read(name: &str) -> Result<Self> {
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("demo").join(format!("{name}.json"));
        let text = std::fs::read_to_string(&file).with_context(|| format!("нет данных экрана {name}"))?;
        let screen: Self = serde_json::from_str(&text).with_context(|| format!("данные экрана {name}"))?;
        Ok(Self { name: name.into(), ..screen })
    }
}

/// Открытое окно, которого на экране нет.
pub struct Desk {
    cx: HeadlessAppContext,
    window: WindowHandle<Root>,
}

impl Desk {
    pub fn open(screen: Screen, dark: bool, extent: (u32, u32)) -> Result<Self> {
        let mut cx = HeadlessAppContext::with_platform(
            Arc::new(gpui_platform_apple::AppleTextSystem::new()),
            Arc::new(()),
            gpui_platform::current_headless_renderer,
        );
        // Часы макета — 14:21, у «Остановилась» 14:30.
        let clock = if screen.name == "Stopped" { "2026-12-24T14:30:00+05" } else { "2026-12-24T14:21:00+05" };
        let clock: Timestamp = clock.parse()?;
        let window = cx.open_window(size(px(extent.0 as f32), px(extent.1 as f32)), |window, cx| {
            let root = cx.new(|cx| {
                let options = Options { copies: 1, clock: Some(clock), dark: Some(dark), ..Default::default() };
                let mut root = Root::new(None, options, cx);
                screen.cards.into_values().for_each(|card| root.know(card, cx));
                root.show(screen.view, cx);
                root
            });
            let focus = root.read(cx).focus().clone();
            window.focus(&focus, cx);
            root
        })?;
        cx.simulate_window_scale_factor_change(window.into(), 1.);
        let mut desk = Self { cx, window };
        desk.settle()?;
        Ok(desk)
    }

    /// Рисует, пока всё не встанет: первый кадр узнаёт размеры, второй по ним рисует.
    pub fn settle(&mut self) -> Result<()> {
        for _ in 0..3 {
            self.cx.run_until_parked();
            self.cx.update_window(self.window.into(), |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            })?;
        }
        Ok(())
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

    pub fn point_at(&mut self, x: f32, y: f32) -> Result<()> {
        self.send(PlatformInput::MouseMove(MouseMoveEvent { position: point(px(x), px(y)), ..Default::default() }))
    }

    pub fn click(&mut self, x: f32, y: f32) -> Result<()> {
        let position = point(px(x), px(y));
        self.point_at(x, y)?;
        let button = MouseButton::Left;
        self.send(PlatformInput::MouseDown(MouseDownEvent { button, position, click_count: 1, ..Default::default() }))?;
        self.send(PlatformInput::MouseUp(MouseUpEvent { button, position, click_count: 1, ..Default::default() }))
    }

    pub fn key(&mut self, name: &str) -> Result<()> {
        let keystroke = Keystroke { key: name.into(), modifiers: Modifiers::default(), ..Default::default() };
        self.send(PlatformInput::KeyDown(KeyDownEvent { keystroke, is_held: false, prefer_character_input: false }))
    }
}
