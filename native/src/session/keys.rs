//! Нажатие окна — в клавишу, какой её называет `Terminals`: имена браузера.
use bdvr_desk::session::Input;
use gpui::Keystroke;

fn named(key: &str) -> Option<&str> {
    Some(match key {
        "enter" => "Enter",
        "tab" => "Tab",
        "backspace" => "Backspace",
        "escape" => "Escape",
        "up" => "ArrowUp",
        "down" => "ArrowDown",
        "left" => "ArrowLeft",
        "right" => "ArrowRight",
        "home" => "Home",
        "end" => "End",
        "pageup" => "PageUp",
        "pagedown" => "PageDown",
        "insert" => "Insert",
        "delete" => "Delete",
        "space" => " ",
        _ => return None,
    })
}

/// `None` — клавиша не для программы: сочетание системы или сама по себе ничего не печатает.
pub fn input(stroke: &Keystroke) -> Option<Input> {
    let mods = stroke.modifiers;
    if mods.platform {
        return None;
    }
    let typed = stroke.key_char.as_deref().filter(|c| !mods.control && c.chars().count() == 1);
    let function = stroke.key.strip_prefix('f').is_some_and(|n| n.parse::<u8>().is_ok());
    let key = match named(&stroke.key) {
        Some(name) => name.to_owned(),
        None if function => stroke.key.to_uppercase(),
        None => typed.or(Some(stroke.key.as_str()).filter(|k| k.chars().count() == 1))?.to_owned(),
    };
    Some(Input::Key { key, shift: mods.shift, ctrl: mods.control, alt: mods.alt, meta: false })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Clip {
    Copy,
    Paste,
}

/// Копирование и вставка. Ctrl+C без выделенного — программе: так её прерывают.
pub fn clipboard(stroke: &Keystroke, selected: bool) -> Option<Clip> {
    let mods = stroke.modifiers;
    let held = match cfg!(target_os = "macos") {
        true => mods.platform && !mods.control,
        false => mods.control,
    };
    match stroke.key.as_str() {
        "c" if held && (selected || mods.shift) => Some(Clip::Copy),
        "v" if held => Some(Clip::Paste),
        _ => None,
    }
}
