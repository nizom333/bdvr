//! С чем открывают окно.
use jiff::Timestamp;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::Sender;

use crate::feed;
use crate::state::{Foretell, Place};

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
