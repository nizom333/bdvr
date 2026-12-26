//! Слова окна «Сочетания клавиш»: сами команды и их названия берутся из таблицы команд.
use gpui::Keystroke;

pub const WINDOW: &str = "Сочетания клавиш";

/// Клавиши, что не команды меню: их берут список, вопрос агента и открытый лист.
pub const HAND: (&str, &[(&str, &str)]) = (
    "В списке задач",
    &[("Выбрать", "↑ ↓"), ("Выбрать несколько", "⇧↑ ⇧↓"), ("Ответить на вопрос", "1 … 9"), ("Закрыть просмотр", "Esc")],
);

/// Клавиши так, как их пишут в меню этой системы.
pub fn keys(stroke: &Keystroke, mac: bool) -> String {
    let mods = stroke.modifiers;
    let key = match stroke.key.as_str() {
        "enter" => if mac { "↩" } else { "Enter" }.to_owned(),
        "space" => if mac { "Пробел" } else { "Space" }.to_owned(),
        "backspace" => if mac { "⌫" } else { "Backspace" }.to_owned(),
        "up" => "↑".to_owned(),
        key => key.to_uppercase(),
    };
    // Порядок знаков — как в меню Mac.
    let held = [
        (mods.control, "⌃", "Ctrl+"),
        (mods.alt, "⌥", "Alt+"),
        (mods.shift, "⇧", "Shift+"),
        (mods.platform, "⌘", "Win+"),
    ];
    let held: String = held.iter().filter(|h| h.0).map(|h| if mac { h.1 } else { h.2 }).collect();
    held + &key
}
