//! Запуск окна: `bdvr-native [папка проекта]`. Для замеров — `--bench <кадров>`, `--copies <раз>`, `--width`, `--height`.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};

use bdvr::view::View;
use bdvr_native::app::{Live, Options, Root};
use bdvr_native::feed;
use bdvr_native::state::{Foretell, Place, Switch, Watched};
use gpui::prelude::*;
use gpui::{
    App, Bounds, QuitMode, Task, TaskExt, TitlebarOptions, WeakEntity, WindowBounds, WindowOptions, point, px, size,
};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let number = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)?.parse::<u32>().ok());
    let project =
        args.first().filter(|a| !a.starts_with("--")).map_or_else(std::env::current_dir, |a| Ok(PathBuf::from(a)))?;
    let home = std::env::home_dir().ok_or_else(|| anyhow::anyhow!("не нашлась домашняя папка"))?;
    let options = Options {
        bench: number("--bench"),
        copies: number("--copies").unwrap_or(1) as usize,
        memory: Some(home.join(".config/bdvr/native-panel")),
        ..Default::default()
    };
    let extent = size(px(number("--width").unwrap_or(1440) as f32), px(number("--height").unwrap_or(900) as f32));
    // Список проектов называет полные пути: с ними сравнивается открытый.
    let project = std::path::absolute(project)?;
    let sources = feed::Sources::default();
    let (live, views) = follow(&sources, home, project)?;
    gpui_platform::application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx| open(extent, sources, live, options, views, cx));
    Ok(())
}

/// Начинает читать проект в фоне; снимки приходят в канал.
fn follow(sources: &feed::Sources, home: PathBuf, project: PathBuf) -> anyhow::Result<(Live, mpsc::Receiver<View>)> {
    let (send, views) = mpsc::channel::<View>();
    let alive = Arc::new(());
    let (wake, shot) = feed::follow(
        sources,
        &home,
        &project,
        &alive,
        || true,
        move |view| {
            let _ = send.send(view);
        },
    )?;
    let place = Place { home, project };
    let source: Arc<dyn Foretell> = Arc::new(Watched { shot, place: place.clone() });
    Ok((Live { wake, alive, place, source: Some(source) }, views))
}

/// Отдаёт окну снимки, пока задача жива.
fn show(shown: WeakEntity<Root>, views: mpsc::Receiver<View>, cx: &mut App) -> Task<()> {
    // Ждёт снимков свой поток: главный просыпается, только когда есть что показать.
    let views = Arc::new(Mutex::new(views));
    cx.spawn(async move |cx| {
        loop {
            let views = Arc::clone(&views);
            let next = cx.background_executor().spawn(async move { views.lock().ok()?.recv().ok() }).await;
            let Some(view) = next else { break };
            if shown.update(cx, |root, cx| root.show(view, cx)).is_err() {
                break;
            }
        }
    })
}

fn open(
    extent: gpui::Size<gpui::Pixels>,
    sources: feed::Sources,
    live: Live,
    options: Options,
    views: mpsc::Receiver<View>,
    cx: &mut App,
) {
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
    cx.open_window(window, move |window, cx| {
        let root = cx.new(|cx| Root::new(Some(live), options, cx));
        let focus = root.read(cx).focus().clone();
        window.focus(&focus, cx);
        let shown = root.downgrade();
        let mut showing = show(shown.clone(), views, cx);
        let state = root.read(cx).shared().state.clone();
        cx.subscribe(&state, move |state, Switch(project): &Switch, cx| {
            let Some(home) = state.read(cx).place().map(|p| p.home.clone()) else { return };
            match follow(&sources, home, project.clone()) {
                // Прежняя задача кончается вместе с заменой: чужой снимок в окно не попадёт.
                Ok((live, views)) => {
                    // Окно закрылось — показывать негде.
                    if shown.update(cx, |root, cx| root.follow(live, cx)).is_ok() {
                        drop(std::mem::replace(&mut showing, show(shown.clone(), views, cx)));
                    }
                }
                Err(e) => eprintln!("проект не открылся: {e:#}"),
            }
        })
        .detach();
        root
    })
    .detach_and_log_err(cx);
    cx.activate(true);
}
