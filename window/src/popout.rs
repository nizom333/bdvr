//! Сессия отдельным окном: та же страница, но при запуске ей сказано, чью сессию показать.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::act::{Refusal, Result};

/// Что показывает отдельное окно.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Popped {
    path: PathBuf,
    issue: String,
}

/// Скрипт до кода страницы: CSP на него не действует, а строка JSON — готовое значение JavaScript.
fn told(what: &Popped) -> serde_json::Result<String> {
    Ok(format!("window.__BDVR_SESSION__ = {}", serde_json::to_string(what)?))
}

/// Имя окна задачи: в нём годятся только латиница, цифры, `-`, `/`, `:` и `_`.
fn label(issue: &str) -> String {
    let plain = issue.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' });
    format!("session-{}", plain.collect::<String>())
}

/// Открывает окно сессии задачи; уже открытое выходит вперёд.
#[tauri::command(async)]
pub fn popout(app: AppHandle, what: Popped, title: String) -> Result<()> {
    let name = label(&what.issue);
    if let Some(open) = app.get_webview_window(&name) {
        return open.set_focus().map_err(failed);
    }
    let script = told(&what).map_err(failed)?;
    let window = WebviewWindowBuilder::new(&app, name, WebviewUrl::default())
        .title(title)
        .inner_size(820.0, 560.0)
        .min_inner_size(560.0, 360.0)
        .initialization_script(script);
    // Заголовок страница рисует сама, как в макете; кнопки системы стоят в нём.
    #[cfg(target_os = "macos")]
    let window = window
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .traffic_light_position(tauri::LogicalPosition::new(15.0, 22.0));
    window.build().map(drop).map_err(failed)
}

/// «Вернуть к списку»: главное окно открывает сессию у себя, это — закрывается.
#[tauri::command(async)]
pub fn popin(app: AppHandle, window: WebviewWindow, what: Popped) -> Result<()> {
    app.emit_to("main", "session-return", what).map_err(failed)?;
    if let Some(main) = app.get_webview_window("main") {
        main.set_focus().map_err(failed)?;
    }
    window.close().map_err(failed)
}

fn failed(e: impl std::fmt::Display) -> Refusal {
    Refusal::Other { text: e.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_is_told_whose_session_to_show_and_is_named_by_the_task() {
        let what = Popped { path: "/work/a\"b".into(), issue: "shop-pay.3".into() };
        assert_eq!(told(&what).unwrap(), r#"window.__BDVR_SESSION__ = {"path":"/work/a\"b","issue":"shop-pay.3"}"#);
        assert_eq!(label("shop-pay.3"), "session-shop-pay_3");
    }
}
