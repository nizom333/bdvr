//! Задача и её сессия отдельными окнами: та же страница, но при запуске ей сказано, что показать.

use std::path::PathBuf;

use bdvr_desk::act::{Refusal, Result};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

/// Что показывает отдельное окно.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Popped {
    path: PathBuf,
    issue: String,
    /// Окно самой задачи, а не её сессии.
    #[serde(default)]
    task: bool,
    /// Откуда на экране окно задачи растёт: левый верхний угол и размеры. `None` — открыли не мышью.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    from: Option<[f64; 4]>,
}

/// Скрипт до кода страницы: CSP на него не действует, а строка JSON — готовое значение JavaScript.
fn told(what: &Popped) -> serde_json::Result<String> {
    Ok(format!("window.__BDVR_SESSION__ = {}", serde_json::to_string(what)?))
}

/// Имя окна: у задачи и у сессии каждой задачи каждого проекта своё. В имени окна годятся не все знаки, а замена их одним склеила бы `a.1` и `a-1`.
fn label(what: &Popped) -> String {
    let whole = [what.path.as_os_str().as_encoded_bytes(), b"\0", what.issue.as_bytes()].concat();
    format!(
        "{}-{}",
        if what.task { "task" } else { "session" },
        whole.iter().map(|b| format!("{b:02x}")).collect::<String>()
    )
}

/// Открывает окно задачи или её сессии; уже открытое выходит вперёд.
#[tauri::command(async)]
pub fn popout(app: AppHandle, what: Popped, title: String) -> Result<()> {
    let name = label(&what);
    if let Some(open) = app.get_webview_window(&name) {
        return open.set_focus().map_err(failed);
    }
    let script = told(&what).map_err(failed)?;
    let window = WebviewWindowBuilder::new(&app, name, WebviewUrl::default())
        .title(title)
        .inner_size(820.0, if what.task { 620.0 } else { 560.0 })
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
    fn a_window_is_told_whose_session_to_show() {
        let what = Popped { path: "/work/a\"b".into(), issue: "shop-pay.3".into(), task: false, from: None };
        let said = r#"window.__BDVR_SESSION__ = {"path":"/work/a\"b","issue":"shop-pay.3","task":false}"#;
        assert_eq!(told(&what).unwrap(), said);
    }

    #[test]
    fn every_task_of_every_project_gets_its_own_window() {
        let named =
            |path: &str, issue: &str, task, from| label(&Popped { path: path.into(), issue: issue.into(), task, from });
        let name = |path: &str, issue: &str| named(path, issue, false, None);
        // Второе нажатие по другому месту той же задачи не заводит второго окна.
        assert_eq!(named("/work/shop", "a.1", true, None), named("/work/shop", "a.1", true, Some([1.0; 4])));
        assert_ne!(named("/work/shop", "a.1", true, None), name("/work/shop", "a.1"));
        assert_eq!(name("/work/shop", "a.1"), name("/work/shop", "a.1"));
        assert_ne!(name("/work/shop", "a.1"), name("/work/shop", "a-1"));
        assert_ne!(name("/work/shop", "a.1"), name("/work/bank", "a.1"));
        assert_ne!(name("/work/a.1", "b"), name("/work/a", "1b"));
        assert!(name("/work/a b", "ё.1").chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    }
}
