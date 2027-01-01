//! Всё, что нажимают: имя для чтения с экрана и клавиатура.
use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    App, Bounds, BoxShadow, Div, Global, Hsla, KeyDownEvent, KeyUpEvent, Pixels, Role, SharedString, Stateful, canvas,
    px,
};

/// Имя контекста клавиш у того, что нажимают: по нему окно отличает его от поля.
pub const PRESSABLE: &str = "Pressable";

/// Имя контекста клавиш у поля ввода: отменить в нём — это о тексте.
pub const FIELD: &str = "Field";

/// Где то, на что только что перешли по Tab: прокрутка вокруг него подвинется так, чтобы его было видно.
#[derive(Default)]
struct Reached(Option<Bounds<Pixels>>);

impl Global for Reached {}

/// Забрать место пришедшего по Tab.
pub(super) fn reached(cx: &mut App) -> Option<Bounds<Pixels>> {
    cx.has_global::<Reached>().then(|| cx.global_mut::<Reached>().0.take()).flatten()
}

/// Перешедшему по Tab на `element` он будет виден: прокрутка вокруг подвинется. Свой `absolute` элемент
/// называет после, иначе `relative` отсюда его отменит.
pub(super) fn follow(element: Stateful<Div>) -> Stateful<Div> {
    // Своего места элемент не отдаёт: его узнаёт `canvas` во всю его ширину и высоту.
    let at = Rc::new(Cell::new(Bounds::default()));
    let seen = Rc::clone(&at);
    let place = canvas(move |bounds, _, _| seen.set(bounds), |_, _, _, _| {}).absolute().top_0().left_0().size_full();
    // Отпущенный Tab приходит уже тому, на кого перешли.
    element.relative().child(place).on_key_up(move |e: &KeyUpEvent, _, cx| {
        if e.keystroke.key == "tab" {
            // Поверх прежнего: вне прокрутки его никто не забирает.
            cx.default_global::<Reached>().0 = Some(at.get());
        }
    })
}

/// Строка, до которой доходят стрелками: ей хватает имени.
pub fn named(element: Stateful<Div>, role: Role, name: impl Into<SharedString>) -> Stateful<Div> {
    let name = name.into();
    let found = name.clone();
    // Под тем же именем тест размеров находит, где это нарисовано; в сборке для людей пусто.
    element.role(role).aria_label(name).debug_selector(move || found.to_string())
}

/// То же с остановкой по Tab: Enter и пробел нажимают, обведено то, что под клавиатурой.
pub fn reach(element: Stateful<Div>, role: Role, name: impl Into<SharedString>, ring: Hsla) -> Stateful<Div> {
    follow(named(element, role, name))
        .tab_index(0)
        .key_context(PRESSABLE)
        // Щелчок фокус не уносит: иначе следующий пробел нажал бы ту же кнопку, а не дошёл до экрана.
        .on_any_mouse_down(|_, window, _| window.prevent_default())
        // Нажатие делает сам элемент; окно эти клавиши брать не должно.
        .on_key_down(|e: &KeyDownEvent, _, cx| {
            if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                cx.stop_propagation();
            }
        })
        // Тень, а не рамка: рамка сдвинула бы содержимое.
        .focus_visible(move |s| s.shadow(vec![BoxShadow::new(px(0.), px(0.), ring).spread_radius(px(2.))]))
}
