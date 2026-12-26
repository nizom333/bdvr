//! Настройки `window.*`: одни на все окна программы.
use std::cell::Cell;

use bdvr::settings::{self, Layer};
use gpui::App;

/// Что выбрано в разделе «Окно».
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Own {
    /// `None` — как в системе.
    pub dark: Option<bool>,
    /// Сессия открывается в отдельном окне, а не справа от списка.
    pub apart: bool,
}

thread_local! {
    // Окна живут на одном потоке, а теме нужен выбор там, где нет `App`.
    static OWN: Cell<Own> = Cell::default();
}

pub fn own() -> Own {
    OWN.get()
}

/// Берёт выбор из файлов настроек и перерисовывает все окна, если он другой.
pub fn wear(layers: &[Layer], cx: &mut App) {
    let word = |key| {
        let entry = settings::find(key).expect("настройка окна");
        settings::resolve(entry, layers).0.text().map(str::to_owned)
    };
    let dark = match word("window.theme").as_deref() {
        Some("light") => Some(false),
        Some("dark") => Some(true),
        _ => None,
    };
    let chosen = Own { dark, apart: word("window.session").as_deref() == Some("window") };
    if OWN.replace(chosen) != chosen {
        cx.refresh_windows();
    }
}
