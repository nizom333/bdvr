//! Запуск окна: `bdvr-native [папка проекта]`. Для замеров — `--bench <кадров>`, `--copies <раз>`, `--width`, `--height`.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, mpsc};

use bdvr::view::View;
use bdvr_native::app::{Live, Options, Root, follow, pump};
use bdvr_native::state::Switch;
use bdvr_native::{commands, feed, popped};
use gpui::prelude::*;
use gpui::{App, Bounds, QuitMode, Task, TitlebarOptions, WindowBounds, WindowHandle, WindowOptions, point, px, size};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let number = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)?.parse::<u32>().ok());
    let project =
        args.first().filter(|a| !a.starts_with("--")).map_or_else(std::env::current_dir, |a| Ok(PathBuf::from(a)))?;
    let home = std::env::home_dir().ok_or_else(|| anyhow::anyhow!("не нашлась домашняя папка"))?;
    let memory = home.join(".config/bdvr/native-panel");
    let options = Options {
        bench: number("--bench"),
        copies: number("--copies").unwrap_or(1) as usize,
        memory: Some(memory.clone()),
        ..Default::default()
    };
    let extent = size(px(number("--width").unwrap_or(1440) as f32), px(number("--height").unwrap_or(900) as f32));
    // Список проектов называет полные пути: с ними сравнивается открытый.
    let project = std::path::absolute(project)?;
    let sources = Arc::new(feed::Sources::default());
    let layers = bdvr::config::layers(&home, &project).0;
    let (live, views) = follow(&sources, home.clone(), project)?;
    gpui_platform::application().with_quit_mode(QuitMode::LastWindowClosed).run(move |cx| {
        bdvr_native::parts::wear(&layers, cx);
        // «Вернуть к списку» из отдельного окна, когда главное уже закрыто.
        let shared = Arc::clone(&sources);
        let reopen: popped::Reopen = Rc::new(move |project, cx| match follow(&shared, home.clone(), project.into()) {
            Ok((live, views)) => {
                let options = Options { memory: Some(memory.clone()), ..Default::default() };
                open(extent, Arc::clone(&shared), live, options, views, cx)
            }
            Err(e) => Task::ready(Err(e)),
        });
        popped::share(Arc::clone(&sources), reopen, cx);
        commands::install(cx);
        open(extent, sources, live, options, views, cx).detach_and_log_err(cx);
    });
    Ok(())
}

fn open(
    extent: gpui::Size<gpui::Pixels>,
    sources: Arc<feed::Sources>,
    live: Live,
    options: Options,
    views: mpsc::Receiver<View>,
    cx: &mut App,
) -> Task<anyhow::Result<WindowHandle<Root>>> {
    let window = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, extent, cx))),
        window_min_size: Some(size(px(720.), px(520.))),
        titlebar: Some(TitlebarOptions {
            title: Some("bdvr".into()),
            appears_transparent: true,
            // Внутри левой панели, как в макете.
            traffic_light_position: Some(point(px(21.), px(23.))),
        }),
        ..Default::default()
    };
    let opened = cx.open_window(window, move |window, cx| {
        let root = cx.new(|cx| Root::new(Some(live), options, cx));
        let focus = root.read(cx).focus().clone();
        window.focus(&focus, cx);
        let shown = root.downgrade();
        let mut showing = root.update(cx, |_, cx| pump(shown.clone(), views, cx, Root::show));
        let state = root.read(cx).shared().state.clone();
        cx.subscribe(&state, move |state, Switch(project): &Switch, cx| {
            let Some(home) = state.read(cx).place().map(|p| p.home.clone()) else { return };
            match follow(&sources, home, project.clone()) {
                // Прежняя задача кончается вместе с заменой: чужой снимок в окно не попадёт.
                Ok((live, views)) => {
                    // Окно закрылось — показывать негде.
                    if shown.update(cx, |root, cx| root.follow(live, cx)).is_ok() {
                        let Some(root) = shown.upgrade() else { return };
                        let next = root.update(cx, |_, cx| pump(shown.clone(), views, cx, Root::show));
                        drop(std::mem::replace(&mut showing, next));
                        let shared = root.read(cx).shared();
                        bdvr_native::first::greet(&shared.state.clone(), shared.dark, cx);
                    }
                }
                Err(e) => eprintln!("проект не открылся: {e:#}"),
            }
        })
        .detach();
        let shared = root.read(cx).shared();
        bdvr_native::first::greet(&shared.state.clone(), shared.dark, cx);
        root
    });
    cx.activate(true);
    opened
}
