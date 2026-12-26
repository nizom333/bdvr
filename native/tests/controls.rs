//! Меню, список выбора, всплывающие панели и поле ввода в окне без экрана: мышью и клавишами.
#![cfg(target_os = "macos")]

mod common;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use anyhow::Result;
use bdvr_native::parts::{Button, Choice, Input, Item, Place, Shared, Typed, menu};
use bdvr_native::state::State;
use common::{Desk, Screen};
use gpui::prelude::*;
use gpui::{
    Bounds, Context, Entity, EntityInputHandler, FocusHandle, Focusable, HeadlessAppContext, Keystroke, Modifiers,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, Window, WindowHandle, div, point, px,
    size,
};

type Seen = Rc<RefCell<Vec<String>>>;

/// Кнопка и список выбора сверху, под ними поле в строку и поле в несколько.
struct Bench {
    shared: Shared,
    line: Entity<Input>,
    note: Entity<Input>,
    focus: FocusHandle,
    seen: Seen,
}

impl Render for Bench {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (seen, chosen) = (Rc::clone(&self.seen), Rc::clone(&self.seen));
        div()
            .size_full()
            .track_focus(&self.focus)
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .h(px(40.))
                    .child(
                        div().w(px(100.)).child(
                            Button::new("under", &self.shared, "Под")
                                .on_click(move |_, _, _| seen.borrow_mut().push("кнопка".into())),
                        ),
                    )
                    .child(Choice::new("choice", &self.shared, ["одна", "две", "три"], 1, move |i, _, _| {
                        chosen.borrow_mut().push(format!("выбор {i}"))
                    })),
            )
            .child(div().h(px(40.)).w(px(400.)).child(self.line.clone()))
            .child(div().w(px(200.)).child(self.note.clone()))
            .child(self.shared.popups.clone())
    }
}

struct Page {
    cx: HeadlessAppContext,
    window: WindowHandle<Bench>,
    seen: Seen,
}

impl Page {
    fn open() -> Result<Self> {
        let mut cx = HeadlessAppContext::with_platform(
            Arc::new(gpui_platform_apple::AppleTextSystem::new()),
            Arc::new(()),
            gpui_platform::current_headless_renderer,
        );
        let seen = Seen::default();
        let shown = Rc::clone(&seen);
        let window = cx.open_window(size(px(600.), px(400.)), |window, cx| {
            let shared = Shared::new(State::default(), Some(false), cx);
            let bench = cx.new(|cx| {
                let line = cx.new(|cx| Input::new(&shared, "Название", cx).placeholder("Подсказка"));
                let note = cx.new(|cx| Input::new(&shared, "Описание", cx).lines(2, 4));
                let sent = Rc::clone(&shown);
                cx.subscribe(&line, move |_, _, event: &Typed, _| {
                    if *event == Typed::Submit {
                        sent.borrow_mut().push("отправить".into());
                    }
                })
                .detach();
                Bench { shared, line, note, focus: cx.focus_handle(), seen: shown }
            });
            // Тесту нужно только окно впереди.
            #[expect(clippy::disallowed_methods)]
            window.activate_window();
            window.focus(&bench.read(cx).focus.clone(), cx);
            bench
        })?;
        let mut page = Self { cx, window, seen };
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

    fn wait(&mut self, millis: u64) -> Result<()> {
        self.cx.advance_clock(std::time::Duration::from_millis(millis));
        self.settle()
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Bench, &mut Window, &mut Context<Bench>) -> R) -> Result<R> {
        let window = self.window;
        let got = self.cx.update(|cx| window.update(cx, f))?;
        self.settle()?;
        Ok(got)
    }

    fn send(&mut self, event: PlatformInput) -> Result<()> {
        self.cx.update_window(self.window.into(), |_, window, cx| {
            window.dispatch_event(event, cx);
        })?;
        self.settle()
    }

    /// Нажатия вроде `cmd-a` и `shift-left`.
    fn keys(&mut self, names: &str) -> Result<()> {
        for name in names.split(' ') {
            let key = Keystroke::parse(Box::leak(name.to_owned().into_boxed_str()))?;
            self.cx.update_window(self.window.into(), |_, window, cx| window.dispatch_keystroke(key, cx))?;
            self.settle()?;
        }
        Ok(())
    }

    /// Набор по букве, как с любой раскладки.
    fn type_in(&mut self, text: &str) -> Result<()> {
        for ch in text.chars() {
            let key = Keystroke { key: ch.to_string(), key_char: Some(ch.to_string()), ..Default::default() };
            self.cx.update_window(self.window.into(), |_, window, cx| window.dispatch_keystroke(key, cx))?;
        }
        self.settle()
    }

    fn down(&mut self, x: f32, y: f32, click_count: usize) -> Result<()> {
        let (button, position) = (MouseButton::Left, point(px(x), px(y)));
        self.send(PlatformInput::MouseMove(MouseMoveEvent { position, ..Default::default() }))?;
        self.send(PlatformInput::MouseDown(MouseDownEvent { button, position, click_count, ..Default::default() }))
    }

    fn up(&mut self, x: f32, y: f32) -> Result<()> {
        let (button, position) = (MouseButton::Left, point(px(x), px(y)));
        self.send(PlatformInput::MouseUp(MouseUpEvent { button, position, click_count: 1, ..Default::default() }))
    }

    fn click(&mut self, x: f32, y: f32) -> Result<()> {
        self.down(x, y, 1)?;
        self.up(x, y)
    }

    fn drag(&mut self, from: (f32, f32), to: (f32, f32)) -> Result<()> {
        self.down(from.0, from.1, 1)?;
        let position = point(px(to.0), px(to.1));
        let pressed_button = Some(MouseButton::Left);
        self.send(PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button,
            modifiers: Modifiers::default(),
        }))?;
        self.up(to.0, to.1)
    }

    /// Открывает меню из четырёх строк, вторая недоступна.
    fn menu(&mut self, place: Place) -> Result<()> {
        let seen = Rc::clone(&self.seen);
        self.with(move |bench, window, cx| {
            let items = vec![
                Item::new("Открыть"),
                Item::new("Убрать").disabled(true),
                Item::new("Передать").line(),
                Item::new("Пауза"),
            ];
            let pick = move |i, _: &mut Window, _: &mut gpui::App| seen.borrow_mut().push(format!("меню {i}"));
            menu(&bench.shared, place, items, pick, window, cx);
        })
    }

    fn at(&mut self, x: f32, y: f32) -> Result<()> {
        self.menu(Place::At(point(px(x), px(y))))
    }

    fn opened(&mut self) -> Result<bool> {
        self.with(|bench, _, cx| bench.shared.popups.read(cx).is_open())
    }

    fn plate(&mut self) -> Result<Option<Bounds<gpui::Pixels>>> {
        self.with(|bench, _, cx| bench.shared.popups.read(cx).plate())
    }

    /// Клавиши снова у того, кто открывал.
    fn back(&mut self) -> Result<bool> {
        self.with(|bench, window, _| bench.focus.is_focused(window))
    }

    fn took(&mut self) -> Vec<String> {
        self.seen.take()
    }

    fn line(&mut self) -> Result<String> {
        self.with(|bench, _, cx| bench.line.read(cx).text().to_owned())
    }

    fn selected(&mut self) -> Result<String> {
        self.with(|bench, _, cx| bench.line.read(cx).selected().to_owned())
    }

    fn note(&mut self) -> Result<String> {
        self.with(|bench, _, cx| bench.note.read(cx).text().to_owned())
    }

    fn set(&mut self, line: &str, note: &str) -> Result<()> {
        let (line, note) = (line.to_owned(), note.to_owned());
        self.with(move |bench, _, cx| {
            bench.line.update(cx, |input, cx| input.set_text(line, cx));
            bench.note.update(cx, |input, cx| input.set_text(note, cx));
        })
    }
}

#[test]
fn a_menu_is_walked_by_arrows_and_first_letters() -> Result<()> {
    let mut page = Page::open()?;
    page.at(100., 100.)?;
    assert!(!page.back()?);
    // Недоступную стрелки проходят мимо.
    page.keys("down down enter")?;
    assert_eq!(page.took(), ["меню 2"]);
    assert!(!page.opened()? && page.back()?);
    page.at(100., 100.)?;
    page.keys("end up enter")?;
    assert_eq!(page.took(), ["меню 2"]);
    // Одна буква подряд перебирает строки на неё.
    page.at(100., 100.)?;
    page.type_in("пп")?;
    page.keys("enter")?;
    assert_eq!(page.took(), ["меню 3"]);
    page.at(100., 100.)?;
    page.type_in("у")?;
    page.keys("enter")?;
    assert_eq!(page.took(), Vec::<String>::new(), "на «у» только недоступная");
    page.keys("escape")?;
    assert!(!page.opened()? && page.back()?);
    Ok(())
}

#[test]
fn a_disabled_row_does_not_click_and_a_click_outside_only_closes() -> Result<()> {
    let mut page = Page::open()?;
    page.at(100., 100.)?;
    page.wait(200)?;
    page.click(130., 140.)?;
    assert!(page.opened()?);
    assert_eq!(page.took(), Vec::<String>::new());
    page.click(130., 117.)?;
    assert_eq!(page.took(), ["меню 0"]);
    assert!(!page.opened()? && page.back()?);
    page.wait(200)?;
    page.at(100., 100.)?;
    // Щелчок мимо по кнопке её не нажимает.
    page.click(30., 14.)?;
    assert!(!page.opened()? && page.back()?);
    assert_eq!(page.took(), Vec::<String>::new());
    page.wait(200)?;
    page.click(30., 14.)?;
    assert_eq!(page.took(), ["кнопка"]);
    Ok(())
}

#[test]
fn a_menu_grows_from_the_press_and_stays_inside_the_window() -> Result<()> {
    let mut page = Page::open()?;
    page.at(100., 100.)?;
    let start = page.plate()?.unwrap_or_default();
    page.wait(141)?;
    let full = page.plate()?.unwrap_or_default();
    assert_eq!(full.origin, point(px(100.), px(100.)));
    assert!(start.size.width < full.size.width && start.origin.x == full.origin.x, "растёт из нажатого угла");
    page.keys("escape")?;
    assert_eq!(page.plate()?, None, "после клавиши — сразу");
    page.wait(500)?;
    page.at(595., 395.)?;
    page.wait(141)?;
    let corner = page.plate()?.unwrap_or_default();
    assert!(corner.right() <= px(592.) && corner.bottom() <= px(392.), "{corner:?}");
    // Закрытое щелчком гаснет 150 мс.
    page.click(5., 395.)?;
    assert!(page.plate()?.is_some());
    page.wait(151)?;
    assert_eq!(page.plate()?, None);
    Ok(())
}

#[test]
fn a_long_list_fits_the_window_and_scrolls_to_the_keys() -> Result<()> {
    let mut page = Page::open()?;
    let seen = Rc::clone(&page.seen);
    page.with(move |bench, window, cx| {
        let items = (0..60).map(|i| Item::new(format!("Строка {i}"))).collect();
        let pick = move |i, _: &mut Window, _: &mut gpui::App| seen.borrow_mut().push(format!("меню {i}"));
        menu(&bench.shared, Place::At(point(px(10.), px(10.))), items, pick, window, cx);
    })?;
    page.wait(200)?;
    assert!(page.plate()?.unwrap_or_default().size.height <= px(384.));
    page.keys("end")?;
    // Последняя строка видна внизу и нажимается.
    let bottom = f32::from(page.plate()?.unwrap_or_default().bottom());
    page.click(40., bottom - 16.)?;
    assert_eq!(page.took(), ["меню 59"]);
    Ok(())
}

#[test]
fn a_choice_opens_on_the_chosen_row() -> Result<()> {
    let mut page = Page::open()?;
    page.click(120., 14.)?;
    assert!(page.opened()?);
    page.keys("enter")?;
    assert_eq!(page.took(), ["выбор 1"]);
    page.click(120., 14.)?;
    page.keys("up enter")?;
    assert_eq!(page.took(), ["выбор 0"]);
    Ok(())
}

/// Панель с любым содержимым: здесь поле ввода.
struct Panel(Entity<Input>);

impl Render for Panel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(px(240.)).h(px(100.)).p_2().child(self.0.clone())
    }
}

#[test]
fn a_panel_takes_keys_and_gives_them_back() -> Result<()> {
    let mut page = Page::open()?;
    let sheet = Bounds::new(point(px(100.), px(0.)), size(px(400.), px(400.)));
    for (place, origin) in [(Place::Center, (180., 150.)), (Place::Bottom(sheet), (180., 288.))] {
        let input = page.with(|bench, window, cx| {
            let input = cx.new(|cx| Input::new(&bench.shared, "Ответ", cx));
            let panel = cx.new(|_| Panel(input.clone()));
            let focus = input.read(cx).focus_handle(cx);
            bench.shared.popups.update(cx, |p, cx| p.open(place, panel, Some(focus), window, cx));
            input
        })?;
        page.wait(400)?;
        assert_eq!(page.plate()?.map(|p| p.origin), Some(point(px(origin.0), px(origin.1))));
        page.type_in("да")?;
        assert_eq!(page.cx.update(|cx| input.read(cx).text().to_owned()), "да");
        // Щелчок по самой панели её не закрывает.
        page.click(origin.0 + 100., origin.1 + 80.)?;
        assert!(page.opened()?);
        page.keys("escape")?;
        assert!(!page.opened()? && page.back()?);
        page.wait(500)?;
    }
    Ok(())
}

#[test]
fn keys_of_a_menu_do_not_move_the_queue() -> Result<()> {
    let mut desk = Desk::open(Screen::read("Main")?, false, (1428, 866))?;
    desk.key("down")?;
    let was = desk.picked()?;
    let shared = desk.shared()?;
    let window = desk.window();
    desk.update(|cx| {
        window.update(cx, |_, window, cx| {
            menu(&shared, Place::Center, vec![Item::new("Одна"), Item::new("Две")], |_, _, _| {}, window, cx)
        })
    })?;
    desk.settle()?;
    desk.key("down")?;
    assert_eq!(desk.picked()?, was);
    desk.key("escape")?;
    desk.key("down")?;
    assert_ne!(desk.picked()?, was, "после закрытия клавиши снова у окна");
    Ok(())
}

#[test]
fn a_line_is_typed_selected_copied_and_undone() -> Result<()> {
    let mut page = Page::open()?;
    page.click(200., 55.)?;
    page.type_in("Салом, o‘zbek 👨‍👩‍👧")?;
    assert_eq!(page.line()?, "Салом, o‘zbek 👨‍👩‍👧");
    // Семья стирается целиком.
    page.keys("backspace")?;
    assert_eq!(page.line()?, "Салом, o‘zbek ");
    page.keys("alt-backspace")?;
    assert_eq!(page.line()?, "Салом, ");
    page.keys("cmd-z")?;
    assert_eq!(page.line()?, "Салом, o‘zbek ");
    page.keys("shift-cmd-z")?;
    assert_eq!(page.line()?, "Салом, ");
    page.keys("cmd-left shift-alt-right")?;
    assert_eq!(page.selected()?, "Салом");
    page.keys("cmd-c right right right cmd-v")?;
    assert_eq!(page.line()?, "Салом, Салом");
    page.keys("shift-left shift-left cmd-x")?;
    assert_eq!(page.line()?, "Салом, Сал");
    page.keys("cmd-v cmd-v")?;
    assert_eq!(page.line()?, "Салом, Саломом");
    page.keys("cmd-a")?;
    page.type_in("я")?;
    assert_eq!(page.line()?, "я");
    // Пустое поле: ничего не ломается.
    page.keys("backspace backspace left delete cmd-c cmd-x alt-left up down")?;
    assert_eq!(page.line()?, "");
    assert_eq!(page.took(), Vec::<String>::new());
    page.keys("enter")?;
    assert_eq!((page.line()?, page.took()), (String::new(), vec!["отправить".to_owned()]));
    Ok(())
}

#[test]
fn pasting_into_one_line_keeps_it_one() -> Result<()> {
    let mut page = Page::open()?;
    page.click(200., 55.)?;
    page.cx.update(|cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string("раз\r\nдва".into())));
    page.keys("cmd-v")?;
    assert_eq!(page.line()?, "раз два");
    Ok(())
}

#[test]
fn the_mouse_selects_by_drag_and_by_double_click() -> Result<()> {
    let mut page = Page::open()?;
    page.set("одно другое", "")?;
    page.drag((13., 55.), (390., 55.))?;
    assert_eq!(page.selected()?, "одно другое");
    // Тянуть можно и за краем поля.
    page.drag((390., 55.), (13., 300.))?;
    assert_eq!(page.selected()?, "одно другое");
    page.down(20., 55., 2)?;
    page.up(20., 55.)?;
    assert_eq!(page.selected()?, "одно");
    Ok(())
}

#[test]
fn several_lines_wrap_and_arrows_walk_them() -> Result<()> {
    let mut page = Page::open()?;
    page.click(50., 95.)?;
    page.type_in("первая")?;
    page.keys("enter")?;
    page.type_in("вторая")?;
    assert_eq!(page.note()?, "первая\nвторая");
    page.keys("up cmd-left")?;
    page.type_in(">")?;
    assert_eq!(page.note()?, ">первая\nвторая");
    // Длинный абзац переносится: «вверх» остаётся внутри него.
    let long = "слово ".repeat(12);
    page.set("", &long)?;
    page.keys("cmd-down up")?;
    page.type_in("Ы")?;
    let at = page.note()?.find('Ы').unwrap_or(0);
    assert!(at > 0 && at < long.len() - 1, "{at}");
    page.keys("cmd-left")?;
    page.type_in("Ю")?;
    let start = page.note()?.find('Ю').unwrap_or(0);
    assert!(start > 0 && long[..start].ends_with(' '), "начало строки на экране, а не абзаца: {start}");
    Ok(())
}

#[test]
fn composed_letters_come_in_and_undo_as_one() -> Result<()> {
    let mut page = Page::open()?;
    page.click(200., 55.)?;
    page.type_in("a")?;
    let line = page.with(|bench, _, _| bench.line.clone())?;
    page.with(|_, window, cx| {
        line.update(cx, |input, cx| {
            input.replace_and_mark_text_in_range(None, "に", None, window, cx);
            input.replace_and_mark_text_in_range(None, "にほ", Some(2..2), window, cx);
            assert_eq!(input.marked_text_range(window, cx), Some(1..3));
        })
    })?;
    // Пока буквы составляются, клавиши поля молчат.
    page.keys("backspace")?;
    assert_eq!(page.line()?, "aにほ");
    page.with(|_, window, cx| line.update(cx, |input, cx| input.replace_text_in_range(None, "日本", window, cx)))?;
    assert_eq!(page.line()?, "a日本");
    page.keys("cmd-z")?;
    assert_eq!(page.line()?, "a");
    // Замена посреди эмодзи из системы ввода не рвёт букву.
    page.with(|_, window, cx| {
        line.update(cx, |input, cx| {
            input.replace_text_in_range(None, "👍", window, cx);
            input.replace_text_in_range(Some(2..99), "!", window, cx);
        })
    })?;
    assert_eq!(page.line()?, "a👍!");
    Ok(())
}
