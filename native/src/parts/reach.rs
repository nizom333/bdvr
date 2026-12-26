//! Всё, что нажимают: имя для чтения с экрана и клавиатура.
use gpui::prelude::*;
use gpui::{BoxShadow, Div, Hsla, KeyDownEvent, Role, SharedString, Stateful, px};

/// Имя контекста клавиш у того, что нажимают: по нему окно отличает его от поля.
pub const PRESSABLE: &str = "Pressable";

/// Имя контекста клавиш у поля ввода: отменить в нём — это о тексте.
pub const FIELD: &str = "Field";

/// Строка, до которой доходят стрелками: ей хватает имени.
pub fn named(element: Stateful<Div>, role: Role, name: impl Into<SharedString>) -> Stateful<Div> {
    let name = name.into();
    let found = name.clone();
    // Под тем же именем тест размеров находит, где это нарисовано; в сборке для людей пусто.
    element.role(role).aria_label(name).debug_selector(move || found.to_string())
}

/// То же с остановкой по Tab: Enter и пробел нажимают, обведено то, что под клавиатурой.
pub fn reach(element: Stateful<Div>, role: Role, name: impl Into<SharedString>, ring: Hsla) -> Stateful<Div> {
    named(element, role, name)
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
