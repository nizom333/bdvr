//! Запуск окна: `bdvr-native [папка проекта]`. Без папки — где запустили, а из Finder — последний проект. Для замеров — `--bench <кадров>`, `--copies <раз>`, `--width`, `--height`, `--settings`.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, mpsc};

use bdvr::view::View;
use bdvr_native::app::{Live, Options, Root, follow, pump};
#[cfg(target_os = "macos")]
use bdvr_native::mac;
use bdvr_native::state::{Place, Switch};
use bdvr_native::{commands, feed, last, popped};
use gpui::prelude::*;
use gpui::{App, Bounds, QuitMode, Task, TitlebarOptions, WindowBounds, WindowHandle, WindowOptions, point, px, size};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let number = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)?.parse::<u32>().ok());
    let home = std::env::home_dir().ok_or_else(|| anyhow::anyhow!("не нашлась домашняя папка"))?;
    let named = args.first().filter(|a| !a.starts_with("--")).map(PathBuf::from);
    let project = named.unwrap_or_else(|| last::project(&home, std::env::current_dir().ok()));
    let memory = home.join(".config/bdvr/native-panel");
    let options = Options {
        bench: number("--bench"),
        copies: number("--copies").unwrap_or(1) as usize,
        memory: Some(memory.clone()),
        ..Default::default()
    };
    let extent = size(px(number("--width").unwrap_or(1440) as f32), px(number("--height").unwrap_or(900) as f32));
    // Память и покой меряются и с открытыми настройками: scripts/window-cost.sh.
    let settings = args.iter().any(|a| a == "--settings");
    // Список проектов называет полные пути: с ними сравнивается открытый.
    let project = std::path::absolute(project)?;
    let sources = Arc::new(feed::Sources::default());
    let layers = bdvr::config::layers(&home, &project).0;
    let (live, views) = follow(&sources, home.clone(), project)?;
    let program = gpui_platform::application().with_quit_mode(QuitMode::LastWindowClosed);
    #[cfg(target_os = "macos")]
    program.on_reopen(mac::reopen);
    program.run(move |cx| {
        bdvr_native::parts::wear(&layers, cx);
        bdvr_native::quick::install(home.clone(), Arc::new(bdvr_desk::fixes::propose), cx);
        #[cfg(target_os = "macos")]
        mac::install(home.clone(), mac::Face::real(), cx);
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
        let opened = open(extent, sources, live, options, views, cx);
        cx.spawn(async move |cx| {
            let window = opened.await?;
            if settings {
                window.update(cx, |root, _, cx| bdvr_native::settings::open(&root.shared().state.clone(), None, cx))?;
            }
            anyhow::Ok(())
        })
        .detach_and_log_err(cx);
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
        chosen(state.read(cx).place().cloned(), cx);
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
                        chosen(root.read(cx).shared().state.read(cx).place().cloned(), cx);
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

/// Показанный проект откроется и в следующий раз; значку в строке меню он нужен для паузы.
fn chosen(place: Option<Place>, cx: &mut App) {
    let Some(Place { home, project }) = place else { return };
    #[cfg(target_os = "macos")]
    {
        let project = project.clone();
        cx.defer(move |cx| mac::showing(project, cx));
    }
    cx.background_spawn(async move { last::remember(&home, &project) }).detach();
}
