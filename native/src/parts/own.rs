//! Настройки `window.*`: одни на все окна программы.
use std::cell::Cell;

use bdvr::settings::{self, Layer};
use gpui::{App, Global};

/// Что выбрано в разделе «Окно».
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Own {
    /// `None` — как в системе.
    pub dark: Option<bool>,
    /// Сессия открывается в отдельном окне, а не справа от списка.
    pub apart: bool,
    /// Значок в строке меню Mac: с ним программа живёт и без окна.
    pub icon: bool,
    /// Открывать при входе в Mac.
    pub login: bool,
}

/// Выбор стал другим: его ждёт и то, что не перерисовывается вместе с окнами.
pub(crate) struct Worn;

impl Global for Worn {}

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
    let on = |key| settings::resolve(settings::find(key).expect("настройка окна"), layers).0.on();
    let chosen = Own {
        dark,
        apart: word("window.session").as_deref() == Some("window"),
        icon: on("window.icon"),
        login: on("window.login"),
    };
    if OWN.replace(chosen) != chosen {
        cx.refresh_windows();
        cx.set_global(Worn);
    }
}
