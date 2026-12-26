//! Общие части через открытое окно: подсказка, кнопка и прокрутка.
#![cfg(target_os = "macos")]

mod common;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use anyhow::Result;
use bdvr_native::parts::{Button, Scroll, Shared};
use bdvr_native::state::State;
use common::{Desk, Screen};
use gpui::prelude::*;
use gpui::{
    Context, HeadlessAppContext, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput,
    ScrollDelta, ScrollEvent, Window, WindowHandle, div, point, px, size,
};

#[test]
fn a_tip_waits_and_its_neighbour_shows_at_once() -> Result<()> {
    let mut desk = Desk::open(Screen::read("Main")?, false, (1428, 866))?;
    // Кнопки камеры внизу схемы: «влево» и рядом «вправо».
    desk.point_at(281., 654.)?;
    desk.wait(299)?;
    assert_eq!(desk.tip()?, None);
    desk.wait(2)?;
    assert_eq!(desk.tip()?, Some(vec!["Повернуть влево".to_owned()]));
    desk.point_at(312., 654.)?;
    assert_eq!(desk.tip()?, Some(vec!["Повернуть вправо".to_owned()]));
    desk.point_at(700., 40.)?;
    assert_eq!(desk.tip()?, None);
    // Давно ушли — снова с задержкой.
    desk.wait(400)?;
    desk.point_at(281., 654.)?;
    assert_eq!(desk.tip()?, None);
    Ok(())
}

#[test]
fn a_tip_at_the_edge_stays_inside_the_window() -> Result<()> {
    let mut desk = Desk::open(Screen::read("Main")?, false, (1428, 866))?;
    let tip = desk.shared()?.tip;
    let dark = |desk: &mut Desk, x: u32| -> Result<bool> { Ok(desk.picture()?.get_pixel(x, 374).0[0] < 0x60) };
    for (at, inside, outside) in [(0., 9, 3), (1428., 1418, 1425)] {
        desk.update(|cx| {
            tip.update(cx, |tip, cx| {
                tip.dismiss(cx);
                tip.over("edge", point(px(at), px(400.)), ["Подсказка у самого края окна"], cx);
            })
        });
        desk.wait(301)?;
        assert!(dark(&mut desk, inside)?, "подсказка у края {at}");
        assert!(!dark(&mut desk, outside)?, "между подсказкой и краем {at} есть зазор");
    }
    Ok(())
}

/// Три кнопки в ряд и список выше окна прокрутки.
struct Bench {
    shared: Shared,
    scroll: Scroll,
    clicks: Rc<Cell<[u32; 3]>>,
}

impl Render for Bench {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let button = |i: usize, id: &'static str| {
            let clicks = Rc::clone(&self.clicks);
            Button::new(id, &self.shared, "Кнопка").on_click(move |_, _, _| {
                let mut all = clicks.get();
                all[i] += 1;
                clicks.set(all);
            })
        };
        let lines = (0..50).map(|i| div().h(px(20.)).child(format!("строка {i}")));
        let c = bdvr_native::theme::Theme::new(false);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .h(px(40.))
                    .child(div().w(px(100.)).child(button(0, "plain")))
                    .child(div().w(px(100.)).child(button(1, "busy").busy(true)))
                    .child(div().w(px(100.)).child(button(2, "off").disabled(true))),
            )
            .child(div().h(px(200.)).w(px(300.)).child(self.scroll.area(
                "list",
                &c,
                div().flex().flex_col().children(lines),
            )))
    }
}

struct Page {
    cx: HeadlessAppContext,
    window: WindowHandle<Bench>,
    scroll: Scroll,
    clicks: Rc<Cell<[u32; 3]>>,
}

impl Page {
    fn open() -> Result<Self> {
        let mut cx = HeadlessAppContext::with_platform(
            Arc::new(gpui_platform_apple::AppleTextSystem::new()),
            Arc::new(()),
            gpui_platform::current_headless_renderer,
        );
        let (scroll, clicks) = (Scroll::default(), Rc::<Cell<[u32; 3]>>::default());
        let (s, k) = (scroll.clone(), Rc::clone(&clicks));
        let window = cx.open_window(size(px(400.), px(300.)), |_, cx| {
            let shared = Shared::new(State::default(), Some(false), cx);
            cx.new(|_| Bench { shared, scroll: s, clicks: k })
        })?;
        let mut page = Self { cx, window, scroll, clicks };
        page.settle()?;
        Ok(page)
    }

    fn settle(&mut self) -> Result<()> {
        for _ in 0..3 {
            self.cx.run_until_parked();
            self.cx.update_window(self.window.into(), |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            })?;
        }
        Ok(())
    }

    fn send(&mut self, event: PlatformInput) -> Result<()> {
        self.cx.update_window(self.window.into(), |_, window, cx| {
            window.dispatch_event(event, cx);
        })?;
        self.settle()
    }

    fn move_to(&mut self, x: f32, y: f32, held: bool) -> Result<()> {
        let pressed_button = held.then_some(MouseButton::Left);
        let position = point(px(x), px(y));
        self.send(PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button,
            modifiers: Modifiers::default(),
        }))
    }

    fn down(&mut self, x: f32, y: f32) -> Result<()> {
        let (button, position) = (MouseButton::Left, point(px(x), px(y)));
        self.move_to(x, y, false)?;
        self.send(PlatformInput::MouseDown(MouseDownEvent { button, position, click_count: 1, ..Default::default() }))
    }

    fn up(&mut self, x: f32, y: f32) -> Result<()> {
        let (button, position) = (MouseButton::Left, point(px(x), px(y)));
        self.send(PlatformInput::MouseUp(MouseUpEvent { button, position, click_count: 1, ..Default::default() }))
    }

    fn scrolled(&self) -> f32 {
        -f32::from(self.scroll.handle.offset().y)
    }
}

#[test]
fn a_busy_or_disabled_button_does_not_click() -> Result<()> {
    let mut page = Page::open()?;
    for x in [30., 130., 230.] {
        page.down(x, 14.)?;
        page.up(x, 14.)?;
    }
    assert_eq!(page.clicks.get(), [1, 0, 0]);
    Ok(())
}

#[test]
fn the_list_scrolls_by_wheel_and_by_its_own_bar_and_remembers_the_place() -> Result<()> {
    let mut page = Page::open()?;
    // Полоса лежит поверх: содержимое занимает всю ширину.
    assert_eq!(f32::from(page.scroll.handle.bounds().size.width), 300.);
    let delta = ScrollDelta::Pixels(point(px(0.), px(-120.)));
    page.move_to(100., 100., false)?;
    page.send(PlatformInput::Scroll(ScrollEvent { position: point(px(100.), px(100.)), delta, ..Default::default() }))?;
    assert_eq!(page.scrolled(), 120.);
    page.settle()?;
    assert_eq!(page.scrolled(), 120., "перерисовка место не сбивает");
    // Тащим ползунок вниз до конца: 50 строк по 20 в окне 200.
    page.down(295., 40. + 30.)?;
    page.move_to(295., 290., true)?;
    page.up(295., 290.)?;
    assert_eq!(page.scrolled(), 800.);
    page.move_to(295., 50., false)?;
    assert_eq!(page.scrolled(), 800., "отпущенный ползунок за мышью не идёт");
    Ok(())
}
