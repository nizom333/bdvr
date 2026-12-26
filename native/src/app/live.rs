//! С чем открывают окно.
use jiff::Timestamp;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::mpsc::{self, Sender};

use bdvr::view::View;
use gpui::{Context, Task, WeakEntity};

use crate::feed;
use crate::state::{Foretell, Place, Watched};

/// Откуда окно берёт живые данные.
pub struct Live {
    pub wake: Sender<feed::Wake>,
    pub alive: Arc<()>,
    pub place: Place,
    /// Откуда «Начать» берёт будущее.
    pub source: Option<Arc<dyn Foretell>>,
}

/// Чем окно отличается от обычного.
#[derive(Default)]
pub struct Options {
    /// Сколько кадров измерить и выйти.
    pub bench: Option<u32>,
    /// Во сколько раз размножить задачи очереди.
    pub copies: usize,
    pub clock: Option<Timestamp>,
    pub dark: Option<bool>,
    /// Где помнить ширину панели.
    pub memory: Option<PathBuf>,
}

/// Начинает читать проект в фоне; снимки приходят в канал.
pub fn follow(
    sources: &feed::Sources,
    home: PathBuf,
    project: PathBuf,
) -> anyhow::Result<(Live, mpsc::Receiver<View>)> {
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
pub fn pump<V: 'static>(
    shown: WeakEntity<V>,
    views: mpsc::Receiver<View>,
    cx: &mut Context<V>,
    show: fn(&mut V, View, &mut Context<V>),
) -> Task<()> {
    // Ждёт снимков свой поток: главный просыпается, только когда есть что показать.
    let views = Arc::new(Mutex::new(views));
    cx.spawn(async move |_, cx| {
        loop {
            let views = Arc::clone(&views);
            let next = cx.background_executor().spawn(async move { views.lock().ok()?.recv().ok() }).await;
            let Some(view) = next else { break };
            if shown.update(cx, |this, cx| show(this, view, cx)).is_err() {
                break;
            }
        }
    })
}
